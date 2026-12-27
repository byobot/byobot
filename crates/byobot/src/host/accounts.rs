//! The server's own database, `host.db` in the byobot home: accounts, the apps people approved and the codes and
//! tokens those apps hold, as `spec/access.qnt` models them. Sign-in keys, codes and tokens are kept only as hashes,
//! each with a copy of its logbook's key that only it opens. Email addresses are kept only sealed.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use byobot_core::error::Error;
use byobot_core::table::Key;
use data_encoding::{BASE64URL_NOPAD, HEXLOWER};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::email::{self, Address, NoticeKey, NoticeLock, Own, Sealed};
use super::locks::{lock, typed, unlock};

const VERSION: i64 = 2;
/// `locked` holds the account's logbook key: under the sign-in key in `accounts`, under the row's own secret elsewhere.
/// An invite's `username` is held for it until it expires, and `fixed` if it came with the invite.
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS settings (name TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS accounts (name TEXT PRIMARY KEY, file TEXT NOT NULL, key BLOB NOT NULL, locked BLOB NOT NULL,
  key_made_at INTEGER NOT NULL, old_key BLOB, old_locked BLOB) STRICT;
CREATE TABLE IF NOT EXISTS emails (account TEXT PRIMARY KEY REFERENCES accounts ON DELETE CASCADE,
  notice_lock BLOB NOT NULL, notice BLOB NOT NULL, own BLOB NOT NULL, confirmed INTEGER NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS apps (id TEXT PRIMARY KEY, name TEXT NOT NULL, redirect_uris TEXT NOT NULL, secret BLOB,
  created_at INTEGER NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS grants (id TEXT PRIMARY KEY, account TEXT NOT NULL REFERENCES accounts ON DELETE CASCADE,
  app TEXT NOT NULL REFERENCES apps ON DELETE CASCADE, access TEXT NOT NULL, created_at INTEGER NOT NULL,
  used_at INTEGER) STRICT;
CREATE TABLE IF NOT EXISTS invites (hash BLOB PRIMARY KEY, username TEXT UNIQUE, fixed INTEGER NOT NULL,
  made_at INTEGER NOT NULL, expires_at INTEGER NOT NULL, joined_at INTEGER) STRICT;
CREATE TABLE IF NOT EXISTS links (hash BLOB PRIMARY KEY, account TEXT NOT NULL, gives TEXT NOT NULL,
  made_by TEXT REFERENCES grants ON DELETE CASCADE, locked BLOB, expires_at INTEGER NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS codes (hash BLOB PRIMARY KEY, grant_id TEXT NOT NULL REFERENCES grants ON DELETE CASCADE,
  challenge TEXT NOT NULL, redirect_uri TEXT NOT NULL, spent INTEGER NOT NULL, locked BLOB NOT NULL,
  expires_at INTEGER NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS tokens (hash BLOB PRIMARY KEY, grant_id TEXT NOT NULL REFERENCES grants ON DELETE CASCADE,
  refresh INTEGER NOT NULL, parent BLOB, used_at INTEGER, locked BLOB, expires_at INTEGER NOT NULL) STRICT;
CREATE INDEX IF NOT EXISTS tokens_by_parent ON tokens (parent);
CREATE INDEX IF NOT EXISTS grants_by_account ON grants (account);
";

const INVITE_SECONDS: i64 = 7 * 24 * 3600;
/// The most invites that may wait to be used at once.
const OPEN_INVITES: i64 = 100;
/// How long a phone's link to a new sign-in key works.
const KEY_LINK_SECONDS: i64 = 3600;
/// How long a sign-in key that was replaced still opens its account, and can cancel the new one.
const OLD_KEY_SECONDS: i64 = 7 * 24 * 3600;
const CODE_SECONDS: i64 = 300;
pub const ACCESS_SECONDS: i64 = 3600;
const REFRESH_SECONDS: i64 = 90 * 24 * 3600;
/// How long a spent refresh token may get a new pair again, for an app whose answer was lost.
const LOST_SECONDS: i64 = 24 * 3600;
/// Apps that registered but were never approved are forgotten after this long.
const UNAPPROVED_SECONDS: i64 = 3600;
/// At most this many apps wait unapproved at once, so registering can't fill the disk; a new one pushes out the
/// oldest.
const UNAPPROVED: i64 = 500;

/// Take what still signs someone in out of the copy of `host.db` at `path`, so whoever reads a backup can't use it with
/// a token they caught. Answers each account and its file.
pub fn for_backup(path: &Path) -> Result<Vec<(String, String)>, Error> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "DELETE FROM tokens; DELETE FROM codes; DELETE FROM links; DELETE FROM grants; \
         DELETE FROM invites WHERE joined_at IS NULL; VACUUM;",
    )?;
    Accounts { conn }.files()
}

pub struct Accounts {
    conn: Connection,
}

/// An app as it registered.
pub struct App {
    pub name: String,
    pub redirect_uris: Vec<String>,
    pub confidential: bool,
}

impl App {
    /// Whether it returns only to its own scheme, as an app on a phone does, never to a web address.
    pub fn native(&self) -> bool {
        self.redirect_uris.iter().all(|u| !u.starts_with("https:") && !u.starts_with("http:"))
    }
}

/// How far an approval reaches: reading, making changes too, or keeping a whole copy of the logbook and adding
/// to it as its person, as the byobot app does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Access {
    Read,
    Write,
    Sync,
}

impl Access {
    pub fn name(self) -> &'static str {
        match self {
            Access::Read => "read",
            Access::Write => "write",
            Access::Sync => "sync",
        }
    }

    fn named(name: &str) -> rusqlite::Result<Access> {
        [Access::Read, Access::Write, Access::Sync]
            .into_iter()
            .find(|a| a.name() == name)
            .ok_or_else(|| rusqlite::Error::InvalidColumnType(0, name.into(), rusqlite::types::Type::Text))
    }

    /// The OAuth scope it answers to: every scope it covers.
    pub fn scope(self) -> &'static str {
        match self {
            Access::Read => "read",
            Access::Write => "read write",
            Access::Sync => "read write sync",
        }
    }
}

/// What a link gives whoever opens it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gives {
    /// A new account's first sign-in key.
    First,
    /// A new sign-in key to the same logbook.
    Again,
    /// A new sign-in key and a logbook locked anew, with every app signed out.
    Fresh,
}

impl Gives {
    pub fn name(self) -> &'static str {
        match self {
            Gives::First => "first",
            Gives::Again => "again",
            Gives::Fresh => "fresh",
        }
    }

    fn named(name: &str) -> rusqlite::Result<Gives> {
        [Gives::Again, Gives::Fresh]
            .into_iter()
            .find(|g| g.name() == name)
            .ok_or_else(|| rusqlite::Error::InvalidColumnType(0, name.into(), rusqlite::types::Type::Text))
    }
}

/// An open link: whose sign-in key it gives, and the logbook it opens if there is one yet.
#[derive(Clone, Debug)]
pub struct Link {
    /// None on an invite until its person picks a username.
    pub username: Option<String>,
    /// Whether the username came with the link, so nobody picks another.
    pub fixed: bool,
    pub gives: Gives,
    pub opens: Option<Opens>,
}

impl Link {
    pub fn account(&self) -> Result<&str, Error> {
        self.username.as_deref().ok_or_else(|| Error::Invalid("pick a username first".into()))
    }
}

/// What opens an account's logbook: its file in the account's folder, and that file's key.
#[derive(Clone, Debug)]
pub struct Opens {
    pub file: String,
    pub key: Key,
}

/// Who an access token speaks for.
#[derive(Clone, Debug)]
pub struct Caller {
    pub account: String,
    pub app: String,
    pub access: Access,
    /// The approval behind the token.
    pub grant: String,
    pub opens: Opens,
}

impl Accounts {
    pub fn open(path: &Path) -> Result<Accounts, Error> {
        private(path).map_err(|e| Error::Store(format!("{}: {e}", path.display())))?;
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "wal")?;
        conn.pragma_update(None, "secure_delete", true)?;
        conn.execute_batch("BEGIN IMMEDIATE")?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > VERSION {
            return Err(Error::Store(format!("host.db is from a newer byobot (version {version})")));
        }
        if version != 0 && version < VERSION {
            return Err(Error::Store(format!(
                "host.db is from an older byobot (version {version}); move it out of the byobot home and invite every \
                 account again, their logbooks stay"
            )));
        }
        conn.execute_batch(SCHEMA)?;
        conn.pragma_update(None, "user_version", VERSION)?;
        conn.execute_batch("COMMIT")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        Ok(Accounts { conn })
    }

    pub fn setting(&self, name: &str) -> Result<Option<String>, Error> {
        let sql = "SELECT value FROM settings WHERE name = ?";
        Ok(self.conn.query_row(sql, [name], |r| r.get(0)).optional()?)
    }

    pub fn set_setting(&self, name: &str, value: &str) -> Result<(), Error> {
        let sql = "INSERT INTO settings VALUES (?1, ?2) ON CONFLICT DO UPDATE SET value = ?2";
        self.conn.execute(sql, [name, value])?;
        Ok(())
    }

    /// Whether the account has a sign-in key, and so a locked logbook.
    pub fn joined(&self, account: &str) -> Result<bool, Error> {
        let sql = "SELECT EXISTS (SELECT 1 FROM accounts WHERE name = ?)";
        Ok(self.conn.query_row(sql, [account], |r| r.get(0))?)
    }

    /// Every account with a sign-in key.
    pub fn names(&self) -> Result<Vec<String>, Error> {
        let mut stmt = self.conn.prepare("SELECT name FROM accounts ORDER BY name")?;
        Ok(stmt.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?)
    }

    /// Every account with a sign-in key and the file its logbook is in.
    pub fn files(&self) -> Result<Vec<(String, String)>, Error> {
        let mut stmt = self.conn.prepare("SELECT name, file FROM accounts ORDER BY name")?;
        Ok(stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_, _>>()?)
    }

    /// The invites that wait to be used, newest first, and who joined from one.
    pub fn invites(&self) -> Result<Value, Error> {
        let sql = "SELECT hash, username, fixed, made_at, expires_at, joined_at FROM invites \
                   WHERE joined_at IS NOT NULL OR expires_at > ? ORDER BY made_at DESC, rowid DESC";
        let mut stmt = self.conn.prepare(sql)?;
        let (mut open, mut joined) = (vec![], vec![]);
        let mut rows = stmt.query([now()])?;
        while let Some(r) = rows.next()? {
            let username: Option<String> = r.get(1)?;
            if let Some(at) = r.get::<_, Option<i64>>(5)? {
                joined.push(json!({"username": username, "joined_at": when(at)}));
                continue;
            }
            open.push(json!({"id": HEXLOWER.encode(&r.get::<_, Vec<u8>>(0)?), "made_at": when(r.get(3)?),
                "expires_at": when(r.get(4)?), "username": username.filter(|_| r.get(2).unwrap_or(false))}));
        }
        Ok(json!({"open": open, "joined": joined}))
    }

    /// The account that may invite people from its phone.
    pub fn admin(&self) -> Result<Option<String>, Error> {
        self.setting("admin")
    }

    /// What the server is called, if it was given a name.
    pub fn server_name(&self) -> Result<Option<String>, Error> {
        Ok(self.setting("name")?.filter(|name| !name.is_empty()))
    }

    /// Forget `account`: its sign-in key, links and approvals, and that it was the admin.
    pub fn remove(&mut self, account: &str) -> Result<(), Error> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM links WHERE account = ?", [account])?;
        tx.execute("DELETE FROM invites WHERE username = ?", [account])?;
        tx.execute("DELETE FROM accounts WHERE name = ?", [account])?;
        tx.execute("DELETE FROM settings WHERE name = 'admin' AND value = ?", [account])?;
        tx.commit()?;
        Ok(())
    }

    /// A link's code that lets someone new join, once, within a week. They pick a username, unless it comes with one.
    pub fn invite(&mut self, username: Option<&str>) -> Result<(String, i64), Error> {
        let (code, made_at) = (secret()?, now());
        let tx = self.conn.transaction()?;
        let old = "DELETE FROM invites WHERE joined_at IS NULL AND (expires_at <= ? OR fixed AND username = ?)";
        tx.execute(old, params![made_at, username])?;
        let open: i64 = tx.query_row("SELECT count(*) FROM invites WHERE joined_at IS NULL", [], |r| r.get(0))?;
        if open >= OPEN_INVITES {
            return Err(Error::Conflict(format!("{OPEN_INVITES} invites wait to be used; cancel one first")));
        }
        let sql = "INSERT OR IGNORE INTO invites VALUES (?, ?, ?, ?, ?, NULL)";
        let new = params![hash(&code), username, username.is_some(), made_at, made_at + INVITE_SECONDS];
        if tx.execute(sql, new)? == 0 {
            return Err(Error::Conflict("someone who was just invited picked that username".into()));
        }
        tx.commit()?;
        Ok((code, made_at + INVITE_SECONDS))
    }

    /// Hold `username` for the invite `code` in place of any before it; false if someone has it.
    pub fn hold(&mut self, code: &str, username: &str) -> Result<bool, Error> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM invites WHERE joined_at IS NULL AND expires_at <= ?", [now()])?;
        let sql = "UPDATE OR IGNORE invites SET username = ?1 WHERE hash = ?2 AND joined_at IS NULL AND NOT fixed \
                   AND NOT EXISTS (SELECT 1 FROM accounts WHERE name = ?1)";
        let held = tx.execute(sql, params![username, hash(code)])? == 1;
        tx.commit()?;
        Ok(held)
    }

    /// Whether someone has `username`, or picked it on an invite they still can use.
    pub fn taken(&self, username: &str) -> Result<bool, Error> {
        let sql = "SELECT EXISTS (SELECT 1 FROM accounts WHERE name = ?1) OR EXISTS (SELECT 1 FROM invites \
                   WHERE username = ?1 AND (joined_at IS NOT NULL OR expires_at > ?2))";
        Ok(self.conn.query_row(sql, params![username, now()], |r| r.get(0))?)
    }

    /// End an invite nobody used, by the `id` that `invites` shows; false if there's none.
    pub fn cancel_invite(&self, id: &str) -> Result<bool, Error> {
        let Ok(hash) = HEXLOWER.decode(id.as_bytes()) else { return Ok(false) };
        Ok(self.conn.execute("DELETE FROM invites WHERE hash = ? AND joined_at IS NULL", [hash])? == 1)
    }

    /// A link's code that gives the caller's own account a new sign-in key, once, within the hour, unless the phone
    /// that asked is signed out first. A replaced key keeps its week, so a second new key waits for it.
    pub fn key_link(&mut self, caller: &Caller, gives: Gives) -> Result<(String, i64), Error> {
        if let (Gives::Again, Some(at)) = (gives, self.key_replaced(&caller.account)?) {
            return Err(Error::Conflict(format!(
                "a new sign-in key was made on {}, and another can be made 7 days after that",
                when(at)
            )));
        }
        let account = &caller.account;
        let (code, expires_at) = (secret()?, now() + KEY_LINK_SECONDS);
        let locked = lock(&caller.opens.key, &code, &link_about(account, gives))?;
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM links WHERE account = ?", [account])?;
        tx.execute(
            "INSERT INTO links VALUES (?, ?, ?, ?, ?, ?)",
            params![hash(&code), account, gives.name(), caller.grant, locked, expires_at],
        )?;
        tx.commit()?;
        Ok((code, expires_at))
    }

    /// The unexpired link `code` belongs to.
    pub fn linked(&self, code: &str) -> Result<Option<Link>, Error> {
        let sql = "SELECT username, fixed FROM invites WHERE hash = ? AND joined_at IS NULL AND expires_at > ?";
        let invite = self.conn.query_row(sql, params![hash(code), now()], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
        if let Some((username, fixed)) = invite {
            return Ok(Some(Link { username, fixed, gives: Gives::First, opens: None }));
        }
        let sql = "SELECT account, gives, locked FROM links WHERE hash = ? AND expires_at > ? AND locked IS NOT NULL";
        let row: Option<(String, String, Vec<u8>)> = self
            .conn
            .query_row(sql, params![hash(code), now()], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        let Some((account, gives, locked)) = row else { return Ok(None) };
        let sql = "SELECT file FROM accounts WHERE name = ?";
        let file: Option<String> = self.conn.query_row(sql, [&account], |r| r.get(0)).optional()?;
        let gives = Gives::named(&gives)?;
        let opens =
            unlock(&locked, code, &link_about(&account, gives)).zip(file).map(|(key, file)| Opens { file, key });
        Ok(opens.map(|opens| Link { username: Some(account), fixed: true, gives, opens: Some(opens) }))
    }

    /// Spend a link: from now on `sign_in_key` opens its account, whose logbook is what `opens` says. A new key leaves
    /// the one before it working for a week. A fresh start ends that one at once, and every app. A new account's `email`
    /// is kept with it.
    pub fn accept(
        &mut self,
        code: &str,
        link: &Link,
        sign_in_key: &str,
        opens: &Opens,
        email: Option<&Sealed>,
    ) -> Result<(), Error> {
        let (typed, account) = (typed(sign_in_key), link.account()?);
        let locked = lock(&opens.key, &typed, &account_about(account))?;
        let tx = self.conn.transaction()?;
        let sql = match link.gives {
            Gives::First => {
                "UPDATE invites SET joined_at = ?3 WHERE hash = ?1 AND username = ?2 AND joined_at IS NULL \
                 AND expires_at > ?3"
            }
            _ => "DELETE FROM links WHERE hash = ?1 AND account = ?2 AND expires_at > ?3",
        };
        let spent = tx.execute(sql, params![hash(code), account, now()])?;
        if spent == 0 {
            return Err(Error::NotFound("this link was used or has expired".into()));
        }
        let new = params![account, opens.file, hash(&typed), locked, now()];
        let changed = match link.gives {
            Gives::First => {
                tx.execute("INSERT INTO accounts VALUES (?, ?, ?, ?, ?, NULL, NULL) ON CONFLICT DO NOTHING", new)?
            }
            Gives::Again => tx.execute(
                "UPDATE accounts SET old_key = key, old_locked = locked, key = ?3, locked = ?4, key_made_at = ?5 \
                 WHERE name = ?1 AND file = ?2 AND (old_key IS NULL OR key_made_at <= ?5 - ?6)",
                params![account, opens.file, hash(&typed), locked, now(), OLD_KEY_SECONDS],
            )?,
            Gives::Fresh => {
                tx.execute("DELETE FROM grants WHERE account = ?", [account])?;
                tx.execute(
                    "UPDATE accounts SET file = ?2, key = ?3, locked = ?4, key_made_at = ?5, old_key = NULL, \
                     old_locked = NULL WHERE name = ?1",
                    new,
                )?
            }
        };
        if changed == 0 {
            return Err(Error::NotFound("this link was used or has expired".into()));
        }
        match &link.opens {
            Some(old) if old.key != opens.key => relock_email(&tx, account, &old.key, &opens.key)?,
            _ => {}
        }
        if let Some(email) = email {
            keep_email(&tx, account, email)?;
        }
        tx.execute("DELETE FROM links WHERE account = ?", [account])?;
        tx.commit()?;
        Ok(())
    }

    /// Keep `email` as `account`'s address, in place of any before it.
    pub fn set_email(&self, account: &str, email: &Sealed) -> Result<(), Error> {
        keep_email(&self.conn, account, email)
    }

    /// The address `account` gave, which its logbook's `key` opens.
    pub fn own_email(&self, account: &str, key: &Key) -> Result<Option<Own>, Error> {
        let sql = "SELECT own, notice_lock, confirmed FROM emails WHERE account = ?";
        let row: Option<(Vec<u8>, Vec<u8>, bool)> =
            self.conn.query_row(sql, [account], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?;
        Ok(row.and_then(|(own, lock, confirmed)| {
            Some(Own { address: email::open_own(&own, account, key)?, confirmed, lock: NoticeLock::from_bytes(&lock) })
        }))
    }

    /// Every account, and if it gave an address that `key` opens, that and whether it's confirmed.
    pub fn emails(&self, key: &NoticeKey) -> Result<Vec<(String, Option<Address>, bool)>, Error> {
        let sql = "SELECT name, notice, confirmed FROM accounts LEFT JOIN emails ON account = name ORDER BY name";
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<Vec<u8>>>(1)?, r.get::<_, Option<bool>>(2)?))
        })?;
        rows.map(|row| {
            let (name, sealed, confirmed) = row?;
            let address = sealed.and_then(|s| key.open(&s, &name));
            Ok((name, address, confirmed.unwrap_or(false)))
        })
        .collect()
    }

    /// The logbook `account`'s sign-in key opens, and when the key was replaced if it was; None for any other key.
    pub fn sign_in(&self, account: &str, sign_in_key: &str) -> Result<Option<(Opens, Option<i64>)>, Error> {
        let typed = typed(sign_in_key);
        let sql = "SELECT file, locked, NULL FROM accounts WHERE name = ?1 AND key = ?2 UNION ALL \
                   SELECT file, old_locked, key_made_at FROM accounts \
                   WHERE name = ?1 AND old_key = ?2 AND key_made_at > ?3";
        let row: Option<(String, Vec<u8>, Option<i64>)> = self
            .conn
            .query_row(sql, params![account, hash(&typed), now() - OLD_KEY_SECONDS], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?;
        Ok(row.and_then(|(file, locked, replaced)| {
            let key = unlock(&locked, &typed, &account_about(account))?;
            Some((Opens { file, key }, replaced))
        }))
    }

    /// The sign-in key that was replaced is `account`'s again and the new one opens nothing, which signs out every app.
    pub fn cancel_new_key(&mut self, account: &str, old: &str) -> Result<(), Error> {
        let Some((_, Some(_))) = self.sign_in(account, old)? else {
            return Err(Error::Forbidden("that isn't the sign-in key that was replaced".into()));
        };
        let tx = self.conn.transaction()?;
        tx.execute(
            "UPDATE accounts SET key = old_key, locked = old_locked, old_key = NULL, old_locked = NULL WHERE name = ?",
            [account],
        )?;
        tx.execute("DELETE FROM grants WHERE account = ?", [account])?;
        tx.execute("DELETE FROM links WHERE account = ?", [account])?;
        tx.commit()?;
        Ok(())
    }

    /// Whether `sign_in_key` may lock everyone out: the account's own, or while a new one can still be canceled, the one
    /// it replaced. So a phone in the wrong hands can't make a new key and lock its person out with it.
    pub fn may_start_fresh(&self, account: &str, sign_in_key: &str) -> Result<bool, Error> {
        let pending = self.key_replaced(account)?.is_some();
        Ok(self.sign_in(account, sign_in_key)?.is_some_and(|(_, replaced)| replaced.is_some() == pending))
    }

    /// Whether an approval still stands.
    pub fn holds(&self, grant: &str) -> Result<bool, Error> {
        Ok(self.conn.query_row("SELECT EXISTS (SELECT 1 FROM grants WHERE id = ?)", [grant], |r| r.get(0))?)
    }

    /// When the account's sign-in key was replaced, while the one before it still works.
    pub fn key_replaced(&self, account: &str) -> Result<Option<i64>, Error> {
        let sql = "SELECT key_made_at FROM accounts WHERE name = ? AND old_key IS NOT NULL AND key_made_at > ?";
        Ok(self.conn.query_row(sql, params![account, now() - OLD_KEY_SECONDS], |r| r.get(0)).optional()?)
    }

    /// The account's logbook is now in `file`, under the same key, if it was in `before`.
    pub fn refile(&self, account: &str, before: &str, file: &str) -> Result<bool, Error> {
        let sql = "UPDATE accounts SET file = ? WHERE name = ? AND file = ?";
        Ok(self.conn.execute(sql, [file, account, before])? == 1)
    }

    /// Register an app (RFC 7591); its id, and a secret if it asked to be confidential.
    pub fn register(&self, app: &App) -> Result<(String, Option<String>), Error> {
        self.prune()?;
        self.conn.execute(
            "DELETE FROM apps WHERE rowid IN (SELECT rowid FROM apps \
             WHERE NOT EXISTS (SELECT 1 FROM grants WHERE app = apps.id) ORDER BY created_at DESC, rowid DESC \
             LIMIT -1 OFFSET ?)",
            [UNAPPROVED - 1],
        )?;
        let id = secret()?;
        let secret = if app.confidential { Some(secret()?) } else { None };
        let uris = serde_json::to_string(&app.redirect_uris)
            .map_err(|e| Error::Store(format!("can't write the redirect URIs: {e}")))?;
        self.conn.execute(
            "INSERT INTO apps VALUES (?, ?, ?, ?, ?)",
            params![id, app.name, uris, secret.as_deref().map(hash), now()],
        )?;
        Ok((id, secret))
    }

    pub fn app(&self, id: &str) -> Result<Option<App>, Error> {
        let sql = "SELECT name, redirect_uris, secret IS NOT NULL FROM apps WHERE id = ?";
        let row: Option<(String, String, bool)> =
            self.conn.query_row(sql, [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?;
        Ok(row.map(|(name, uris, confidential)| App {
            name,
            redirect_uris: serde_json::from_str(&uris).unwrap_or_default(),
            confidential,
        }))
    }

    /// Whether `secret` is the confidential app's own.
    pub fn app_secret_is(&self, id: &str, secret: &str) -> Result<bool, Error> {
        let sql = "SELECT secret FROM apps WHERE id = ?";
        let kept: Option<Option<Vec<u8>>> = self.conn.query_row(sql, [id], |r| r.get(0)).optional()?;
        Ok(kept.flatten().is_some_and(|k| k == hash(secret)))
    }

    /// The holder of `account`'s sign-in key approved the app: a grant, and the one-time code the app trades for its
    /// tokens.
    pub fn approve(
        &mut self,
        account: &str,
        sign_in_key: &str,
        app: &str,
        access: Access,
        challenge: &str,
        redirect_uri: &str,
    ) -> Result<String, Error> {
        let Some((opens, _)) = self.sign_in(account, sign_in_key)? else {
            return Err(Error::Forbidden("that username or sign-in key isn't right".into()));
        };
        let (grant, code) = (grant_id()?, secret()?);
        let locked = lock(&opens.key, &code, &code_about(&grant))?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO grants VALUES (?, ?, ?, ?, ?, NULL)",
            params![grant, account, app, access.name(), now()],
        )?;
        tx.execute(
            "INSERT INTO codes VALUES (?, ?, ?, ?, 0, ?, ?)",
            params![hash(&code), grant, challenge, redirect_uri, locked, now() + CODE_SECONDS],
        )?;
        tx.commit()?;
        Ok(code)
    }

    /// Trade a code for tokens. The code is spent whatever happens; it works once, for the app it was made for, with
    /// the verifier whose hash the app sent when it asked, at the same redirect, within five minutes. A spent code
    /// presented again ends its grant: only a copy of it could be.
    pub fn exchange(
        &mut self,
        code: &str,
        app: &str,
        verifier: &str,
        redirect_uri: Option<&str>,
    ) -> Result<Value, Error> {
        let tx = self.conn.transaction()?;
        let sql = "SELECT grant_id, challenge, redirect_uri, spent, expires_at, locked FROM codes WHERE hash = ?";
        let row: Option<(String, String, String, bool, i64, Vec<u8>)> = tx
            .query_row(sql, [hash(code)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))
            .optional()?;
        tx.execute("UPDATE codes SET spent = 1, locked = x'' WHERE hash = ?", [hash(code)])?;
        let refused = |why: &str| Error::Forbidden(format!("invalid_grant: {why}"));
        let result = match row {
            None => Err(refused("the code isn't known")),
            Some((grant, _, _, true, ..)) => {
                tx.execute("DELETE FROM grants WHERE id = ?", [&grant])?;
                Err(refused("the code was already used, so this app was signed out"))
            }
            Some((_, _, _, _, expires, _)) if expires <= now() => Err(refused("the code has expired")),
            Some((grant, challenge, uri, _, _, locked)) => {
                let owner: Option<String> =
                    tx.query_row("SELECT app FROM grants WHERE id = ?", [&grant], |r| r.get(0)).optional()?;
                if owner.as_deref() != Some(app) {
                    Err(refused("the code was given to another app"))
                } else if BASE64URL_NOPAD.encode(&Sha256::digest(verifier.as_bytes())) != challenge {
                    Err(refused("the code verifier doesn't match"))
                } else if redirect_uri.is_some_and(|r| r != uri) {
                    Err(refused("the redirect URI doesn't match"))
                } else {
                    let key = unlock(&locked, code, &code_about(&grant)).ok_or_else(|| refused("the code was changed"));
                    key.and_then(|key| issue(&tx, &grant, None, &key))
                }
            }
        };
        tx.commit()?;
        result
    }

    /// Spend a refresh token for a new pair. One presented again after it was spent ends its grant, since only a
    /// copy of it could be, unless its answer was lost: within a day, while the pair it got is untouched, it gets
    /// a new pair once more and that pair ends.
    pub fn refresh(&mut self, token: &str, app: &str) -> Result<Value, Error> {
        let tx = self.conn.transaction()?;
        let presented = hash(token);
        let sql = "SELECT t.grant_id, t.used_at, t.expires_at, g.app, g.account, a.name, g.access, t.locked FROM tokens t \
                   JOIN grants g ON g.id = t.grant_id JOIN apps a ON a.id = g.app WHERE t.hash = ? AND t.refresh";
        type Held = (String, Option<i64>, i64, String, String, String);
        let row: Option<(Held, String, Option<Vec<u8>>)> = tx
            .query_row(sql, [&presented], |r| {
                Ok(((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?), r.get(6)?, r.get(7)?))
            })
            .optional()?;
        let refused = |why: &str| Error::Forbidden(format!("invalid_grant: {why}"));
        let key = row.as_ref().and_then(|((grant, _, expires, _, account, _), access, locked)| {
            unlock(locked.as_ref()?, token, &token_about(grant, account, access, true, *expires))
        });
        let key = key.ok_or_else(|| refused("the refresh token opens nothing any more"));
        let row = row.map(|(held, ..)| held);
        let lost = "SELECT EXISTS (SELECT 1 FROM tokens WHERE parent = ?1) \
                    AND NOT EXISTS (SELECT 1 FROM tokens WHERE parent = ?1 AND used_at IS NOT NULL)";
        let result = match row {
            None => Err(refused("the refresh token isn't known")),
            Some((_, _, _, owner, ..)) if owner != app => Err(refused("the refresh token was given to another app")),
            Some((grant, Some(at), ..))
                if at > now() - LOST_SECONDS && tx.query_row(lost, [&presented], |r| r.get(0))? =>
            {
                tx.execute("DELETE FROM tokens WHERE parent = ? AND NOT refresh", [&presented])?;
                tx.execute("UPDATE tokens SET used_at = ? WHERE parent = ?", params![now(), presented])?;
                key.and_then(|key| issue(&tx, &grant, Some(&presented), &key))
            }
            Some((grant, Some(_), _, _, account, name)) => {
                tracing::warn!(%account, app = name, "a spent refresh token came back, so the app was signed out");
                tx.execute("DELETE FROM grants WHERE id = ?", [&grant])?;
                Err(refused("the refresh token was already used, so this app was signed out"))
            }
            Some((_, _, expires, ..)) if expires <= now() => Err(refused("the refresh token has expired")),
            Some((grant, None, ..)) => {
                tx.execute("UPDATE tokens SET used_at = ? WHERE hash = ?", params![now(), presented])?;
                settle(&tx, &presented)?;
                key.and_then(|key| issue(&tx, &grant, Some(&presented), &key))
            }
        };
        tx.commit()?;
        result
    }

    /// An app signs out with a token it holds: the approval behind it ends. Another app's token changes nothing.
    pub fn sign_out(&self, token: &str, app: &str) -> Result<(), Error> {
        let sql = "DELETE FROM grants WHERE app = ? AND id IN (SELECT grant_id FROM tokens WHERE hash = ?)";
        self.conn.execute(sql, params![app, hash(token)])?;
        Ok(())
    }

    /// Who an unexpired access token speaks for, and the logbook it opens.
    pub fn caller(&self, token: &str) -> Result<Option<Caller>, Error> {
        let sql = "SELECT g.id, t.used_at IS NULL, g.account, a.name, g.access, t.locked, t.expires_at, o.file \
                   FROM tokens t JOIN grants g ON g.id = t.grant_id JOIN apps a ON a.id = g.app \
                   JOIN accounts o ON o.name = g.account WHERE t.hash = ? AND NOT t.refresh AND t.expires_at > ?";
        let mut stmt = self.conn.prepare_cached(sql)?;
        let mut rows = stmt.query(params![hash(token), now()])?;
        let Some(row) = rows.next()? else { return Ok(None) };
        let (grant, account, access): (String, String, String) = (row.get(0)?, row.get(2)?, row.get(4)?);
        let about = token_about(&grant, &account, &access, false, row.get(6)?);
        let locked: Option<Vec<u8>> = row.get(5)?;
        let Some(key) = locked.and_then(|l| unlock(&l, token, &about)) else { return Ok(None) };
        let first: bool = row.get(1)?;
        let (app, file) = (row.get(3)?, row.get(7)?);
        let caller = Caller { account, app, access: Access::named(&access)?, grant, opens: Opens { file, key } };
        drop(rows);
        // A used pair is never given again, so a first use is refused unless it's recorded.
        if first {
            self.conn.execute("UPDATE tokens SET used_at = ? WHERE hash = ?", params![now(), hash(token)])?;
            settle(&self.conn, &hash(token))?;
        }
        // Best effort: a full disk mustn't turn away an app already in.
        let _ = self.conn.execute("UPDATE grants SET used_at = ? WHERE id = ?", params![now(), caller.grant]);
        Ok(Some(caller))
    }

    /// The apps an account approved, newest first.
    pub fn grants(&self, account: &str) -> Result<Vec<Value>, Error> {
        let sql = "SELECT g.id, a.name, g.access, g.created_at, g.used_at FROM grants g JOIN apps a ON a.id = g.app \
                   WHERE g.account = ? ORDER BY g.created_at DESC, g.id";
        let mut stmt = self.conn.prepare(sql)?;
        let rows = stmt.query_map([account], |r| {
            Ok(json!({
                "id": short(&r.get::<_, String>(0)?),
                "name": r.get::<_, String>(1)?,
                "access": r.get::<_, String>(2)?,
                "approved_at": when(r.get(3)?),
                "used_at": r.get::<_, Option<i64>>(4)?.map(when),
            }))
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Remove an approval by the id `grants` shows; its codes and tokens go with it.
    pub fn revoke(&self, account: &str, id: &str) -> Result<bool, Error> {
        let sql = "DELETE FROM grants WHERE account = ? AND substr(id, 1, 8) = ?";
        let n = self.conn.execute(sql, [account, id])?;
        if n > 1 {
            return Err(Error::Store("two approvals share that id".into()));
        }
        Ok(n == 1)
    }

    /// Forget what has expired, locks nothing can open any more, approvals nothing can use and apps nobody approved.
    pub fn prune(&self) -> Result<(), Error> {
        let t = now();
        self.conn.execute("DELETE FROM codes WHERE expires_at <= ?", [t])?;
        self.conn.execute("DELETE FROM tokens WHERE expires_at <= ?", [t])?;
        self.conn.execute("DELETE FROM links WHERE expires_at <= ?", [t])?;
        self.conn.execute("DELETE FROM invites WHERE joined_at IS NULL AND expires_at <= ?", [t])?;
        self.conn.execute("UPDATE tokens SET locked = NULL WHERE refresh AND used_at <= ?", [t - LOST_SECONDS])?;
        self.conn.execute(
            "UPDATE accounts SET old_key = NULL, old_locked = NULL WHERE key_made_at <= ?",
            [t - OLD_KEY_SECONDS],
        )?;
        self.conn.execute(
            "DELETE FROM grants WHERE NOT EXISTS (SELECT 1 FROM codes WHERE grant_id = grants.id) \
             AND NOT EXISTS (SELECT 1 FROM tokens WHERE grant_id = grants.id)",
            [],
        )?;
        self.conn.execute(
            "DELETE FROM apps WHERE created_at <= ? AND NOT EXISTS (SELECT 1 FROM grants WHERE app = apps.id)",
            [t - UNAPPROVED_SECONDS],
        )?;
        Ok(())
    }

    /// Forget all that, and overwrite what the database's log still shows of it.
    pub fn tidy(&self) -> Result<(), Error> {
        self.prune()?;
        self.conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(())
    }
}

/// `path` made, if it isn't, where only this user can read it. SQLite gives its other files the same mode.
pub fn private(path: &Path) -> std::io::Result<std::fs::File> {
    let mut dir = std::fs::DirBuilder::new();
    dir.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut dir, 0o700);
    dir.create(path.parent().unwrap_or(Path::new(".")))?;
    let mut file = std::fs::OpenOptions::new();
    file.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut file, 0o600);
    file.open(path)
}

/// The token a pair was got for can't get another once the pair is used, so what it opened is forgotten.
fn settle(conn: &Connection, token: &[u8]) -> Result<(), Error> {
    let sql = "UPDATE tokens SET locked = NULL WHERE hash = (SELECT parent FROM tokens WHERE hash = ?)";
    conn.execute(sql, [token])?;
    Ok(())
}

fn keep_email(conn: &Connection, account: &str, email: &Sealed) -> Result<(), Error> {
    let sql = "INSERT INTO emails VALUES (?1, ?2, ?3, ?4, ?5) \
               ON CONFLICT DO UPDATE SET notice_lock = ?2, notice = ?3, own = ?4, confirmed = ?5";
    conn.execute(sql, params![account, email.lock.bytes(), email.notice, email.own, email.confirmed])?;
    Ok(())
}

/// The account's own copy of its address follows its logbook to a new key.
fn relock_email(tx: &Transaction, account: &str, old: &Key, new: &Key) -> Result<(), Error> {
    let own: Option<Vec<u8>> =
        tx.query_row("SELECT own FROM emails WHERE account = ?", [account], |r| r.get(0)).optional()?;
    if let Some(address) = own.and_then(|own| email::open_own(&own, account, old)) {
        let sql = "UPDATE emails SET own = ? WHERE account = ?";
        tx.execute(sql, params![email::own(&address, account, new)?, account])?;
    }
    Ok(())
}

/// What names an invite without its code.
pub fn invite_id(code: &str) -> String {
    HEXLOWER.encode(&hash(code))
}

/// What each lock is for, so one moved to another row opens nothing.
fn account_about(account: &str) -> String {
    format!("sign in {account}")
}

fn link_about(account: &str, gives: Gives) -> String {
    format!("link {} {account}", gives.name())
}

fn code_about(grant: &str) -> String {
    format!("code {grant}")
}

fn token_about(grant: &str, account: &str, access: &str, refresh: bool, expires_at: i64) -> String {
    format!("token {grant} {account} {access} {refresh} {expires_at}")
}

/// A fresh access and refresh token for `grant`, as the token endpoint answers them, each opening the logbook `key` does.
/// They were got for the refresh token whose hash is `parent`, if any.
fn issue(tx: &Transaction, grant: &str, parent: Option<&[u8]>, key: &Key) -> Result<Value, Error> {
    let sql = "SELECT account, access FROM grants WHERE id = ?";
    let (account, reach): (String, String) = tx.query_row(sql, [grant], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let make = |refresh: bool, lasts: i64| -> Result<String, Error> {
        let (token, expires_at) = (secret()?, now() + lasts);
        let locked = lock(key, &token, &token_about(grant, &account, &reach, refresh, expires_at))?;
        let sql = "INSERT INTO tokens VALUES (?, ?, ?, ?, NULL, ?, ?)";
        tx.execute(sql, params![hash(&token), grant, refresh, parent, locked, expires_at])?;
        Ok(token)
    };
    let (access, refresh) = (make(false, ACCESS_SECONDS)?, make(true, REFRESH_SECONDS)?);
    Ok(json!({
        "access_token": access,
        "token_type": "Bearer",
        "expires_in": ACCESS_SECONDS,
        "refresh_token": refresh,
        "scope": Access::named(&reach)?.scope(),
    }))
}

/// 256 random bits, URL-safe.
pub fn secret() -> Result<String, Error> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| Error::Store(format!("no randomness: {e}")))?;
    Ok(BASE64URL_NOPAD.encode(&bytes))
}

/// 128 random bits in lowercase hex, so the part people type never reads as a command-line flag.
fn grant_id() -> Result<String, Error> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| Error::Store(format!("no randomness: {e}")))?;
    Ok(HEXLOWER.encode(&bytes))
}

fn hash(secret: &str) -> Vec<u8> {
    Sha256::digest(secret.as_bytes()).to_vec()
}

/// The part of a grant's id people see and type.
pub fn short(id: &str) -> String {
    id.chars().take(8).collect()
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

pub fn when(seconds: i64) -> String {
    byobot_core::table::Moment { micros: seconds * 1_000_000, offset_minutes: 0 }
        .stamp()
        .unwrap_or_else(|_| "out of range".into())
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const KEY: &str = "guest-key-01";

    /// An invite whose person picked `username`, opened.
    pub fn invited(db: &mut Accounts, username: &str) -> (String, Link) {
        let code = db.invite(None).unwrap().0;
        assert!(db.hold(&code, username).unwrap());
        let link = db.linked(&code).unwrap().unwrap();
        (code, link)
    }

    /// `account` with the sign-in key `key`, to a logbook of its own.
    pub fn join(db: &mut Accounts, account: &str, key: &str) -> Opens {
        let (code, link) = invited(db, account);
        let opens = Opens { file: format!("locked-{account}.db"), key: Key::random().unwrap() };
        db.accept(&code, &link, key, &opens, None).unwrap();
        opens
    }

    #[test]
    fn an_approval_nothing_can_use_any_more_is_forgotten() {
        let dir = std::env::temp_dir().join(format!("byobot-accounts-{}", secret().unwrap()));
        let mut db = Accounts::open(&dir.join("host.db")).unwrap();
        join(&mut db, "guest", KEY);
        let app = App {
            name: "Example coach".into(),
            redirect_uris: vec!["http://127.0.0.1:9/cb".into()],
            confidential: false,
        };
        let (id, _) = db.register(&app).unwrap();
        db.approve("guest", KEY, &id, Access::Read, "challenge", "http://127.0.0.1:9/cb").unwrap();
        db.prune().unwrap();
        assert_eq!(db.grants("guest").unwrap().len(), 1, "its code still works");
        db.conn.execute("UPDATE codes SET expires_at = 0", []).unwrap();
        db.prune().unwrap();
        assert_eq!(db.grants("guest").unwrap(), Vec::<Value>::new());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_app_already_in_stays_in_when_host_db_cant_be_written() {
        let path = std::env::temp_dir().join(format!("byobot-host-{}.db", secret().unwrap()));
        let mut accounts = Accounts::open(&path).unwrap();
        join(&mut accounts, "guest", KEY);
        let app = App { name: "Example agent".into(), redirect_uris: vec![], confidential: false };
        let (app, _) = accounts.register(&app).unwrap();
        let verifier = "v".repeat(43);
        let challenge = BASE64URL_NOPAD.encode(&Sha256::digest(verifier.as_bytes()));
        let code = accounts.approve("guest", KEY, &app, Access::Read, &challenge, "http://127.0.0.1/cb").unwrap();
        let tokens = accounts.exchange(&code, &app, &verifier, None).unwrap();
        let access = tokens["access_token"].as_str().unwrap();
        accounts.caller(access).unwrap();
        accounts.conn.pragma_update(None, "query_only", true).unwrap();
        let caller = accounts.caller(access).unwrap();
        assert_eq!(caller.map(|c| c.account).as_deref(), Some("guest"));
        drop(accounts);
        for end in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{end}", path.display()));
        }
    }

    const VERIFIER: &str = "a-verifier-of-at-least-forty-three-characters-long";
    const BACK: &str = "http://127.0.0.1:9/cb";

    /// A fresh host.db, removed when dropped.
    struct Db(Accounts, std::path::PathBuf);

    impl Drop for Db {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.1);
        }
    }

    fn db() -> Db {
        let dir = std::env::temp_dir().join(format!("byobot-accounts-{}", grant_id().unwrap()));
        let mut db = Accounts::open(&dir.join("host.db")).unwrap();
        join(&mut db, "guest", KEY);
        Db(db, dir)
    }

    fn app(db: &Accounts, confidential: bool) -> (String, Option<String>) {
        db.register(&App { name: "Example coach".into(), redirect_uris: vec![BACK.into()], confidential }).unwrap()
    }

    fn challenge() -> String {
        BASE64URL_NOPAD.encode(&Sha256::digest(VERIFIER.as_bytes()))
    }

    /// An approved app's tokens.
    fn signed_in(db: &mut Accounts, access: Access) -> (String, Value) {
        let (id, _) = app(db, false);
        let code = db.approve("guest", KEY, &id, access, &challenge(), BACK).unwrap();
        (id.clone(), db.exchange(&code, &id, VERIFIER, Some(BACK)).unwrap())
    }

    fn refused(result: Result<Value, Error>) -> String {
        match result {
            Err(Error::Forbidden(m)) => m,
            other => panic!("not refused: {other:?}"),
        }
    }

    #[test]
    fn a_code_works_once_for_its_app_verifier_and_redirect() {
        let mut kept = db();
        let db = &mut kept.0;
        let (id, _) = app(db, false);
        let (other, _) = app(db, false);
        let approve = |db: &mut Accounts| db.approve("guest", KEY, &id, Access::Read, &challenge(), BACK).unwrap();

        let code = approve(db);
        assert!(refused(db.exchange(&code, &other, VERIFIER, None)).contains("another app"));
        assert!(refused(db.exchange(&code, &id, VERIFIER, None)).contains("used"), "a refused try spends it");
        let code = approve(db);
        assert!(refused(db.exchange(&code, &id, "another-verifier", None)).contains("verifier"));
        let code = approve(db);
        assert!(refused(db.exchange(&code, &id, VERIFIER, Some("http://127.0.0.1:9/elsewhere"))).contains("redirect"));
        let code = approve(db);
        db.conn.execute("UPDATE codes SET expires_at = ?", [now()]).unwrap();
        assert!(refused(db.exchange(&code, &id, VERIFIER, None)).contains("expired"));

        let code = approve(db);
        let tokens = db.exchange(&code, &id, VERIFIER, None).unwrap();
        assert_eq!((tokens["scope"].as_str(), tokens["expires_in"].as_i64()), (Some("read"), Some(ACCESS_SECONDS)));
        assert!(refused(db.exchange(&code, &id, VERIFIER, None)).contains("used"));
    }

    #[test]
    fn a_code_presented_again_ends_what_it_got() {
        let mut kept = db();
        let db = &mut kept.0;
        let (id, _) = app(db, false);
        let code = db.approve("guest", KEY, &id, Access::Read, &challenge(), BACK).unwrap();
        let tokens = db.exchange(&code, &id, VERIFIER, None).unwrap();
        assert!(refused(db.exchange(&code, &id, VERIFIER, None)).contains("signed out"));
        assert!(db.caller(tokens["access_token"].as_str().unwrap()).unwrap().is_none());
        assert_eq!(db.grants("guest").unwrap(), Vec::<Value>::new());
    }

    #[test]
    fn only_a_live_access_token_speaks_for_its_account() {
        let mut kept = db();
        let db = &mut kept.0;
        let (_, tokens) = signed_in(db, Access::Write);
        let access = tokens["access_token"].as_str().unwrap();
        let caller = db.caller(access).unwrap().unwrap();
        assert_eq!(
            (caller.account.as_str(), caller.app.as_str(), caller.access),
            ("guest", "Example coach", Access::Write)
        );
        assert!(db.grants("guest").unwrap()[0]["used_at"].is_string());
        assert!(db.caller(tokens["refresh_token"].as_str().unwrap()).unwrap().is_none(), "a refresh token isn't one");
        assert!(db.caller("not a token").unwrap().is_none());
        db.conn.execute("UPDATE tokens SET expires_at = ? WHERE NOT refresh", [now()]).unwrap();
        assert!(db.caller(access).unwrap().is_none());
    }

    #[test]
    fn times_are_seconds_since_1970_shown_in_utc() {
        assert_eq!(when(1_772_463_600), "2026-03-02T15:00:00.000Z");
        assert!(now() > 1_772_463_600);
    }

    #[test]
    fn a_setting_reads_back_what_was_set() {
        let kept = db();
        assert_eq!(kept.0.setting("url").unwrap(), None);
        kept.0.set_setting("url", "https://byobot.example.com").unwrap();
        assert_eq!(kept.0.setting("url").unwrap().as_deref(), Some("https://byobot.example.com"));
    }

    #[test]
    fn a_host_db_from_another_version_is_left_alone() {
        let kept = db();
        let path = kept.1.join("host.db");
        assert!(Accounts::open(&path).is_ok(), "its own version opens again");
        for (version, from) in [(VERSION + 1, "a newer"), (VERSION - 1, "an older")] {
            kept.0.conn.pragma_update(None, "user_version", version).unwrap();
            let Err(e) = Accounts::open(&path) else { panic!("opened {from} host.db") };
            assert!(e.to_string().starts_with(&format!("host.db is from {from} byobot (version {version})")), "{e}");
        }
    }

    #[test]
    fn a_refresh_token_is_spent_once_by_its_own_app_before_it_expires() {
        let mut kept = db();
        let db = &mut kept.0;
        let (id, first) = signed_in(db, Access::Sync);
        assert_eq!(first["scope"], "read write sync");
        let token = first["refresh_token"].as_str().unwrap();
        let (other, _) = app(db, false);
        assert!(refused(db.refresh(token, &other)).contains("another app"));
        let second = db.refresh(token, &id).unwrap();
        assert_ne!(second["access_token"], first["access_token"]);
        assert!(db.caller(first["access_token"].as_str().unwrap()).unwrap().is_some(), "until it expires");
        let sql = "SELECT expires_at FROM tokens WHERE refresh AND used_at IS NULL";
        let expires: i64 = db.conn.query_row(sql, [], |r| r.get(0)).unwrap();
        assert!((now() + 90 * 86400 - 60..=now() + 90 * 86400).contains(&expires), "a refresh token lasts 90 days");

        let next = second["refresh_token"].as_str().unwrap();
        db.conn.execute("UPDATE tokens SET expires_at = ? WHERE refresh AND used_at IS NULL", [now()]).unwrap();
        assert!(refused(db.refresh(next, &id)).contains("expired"));
        assert!(refused(db.refresh("not a token", &id)).contains("isn't known"));
        assert!(db.caller(second["access_token"].as_str().unwrap()).unwrap().is_some());
        assert!(refused(db.refresh(token, &id)).contains("signed out"));
        assert!(db.caller(second["access_token"].as_str().unwrap()).unwrap().is_none());
        assert_eq!(db.grants("guest").unwrap(), Vec::<Value>::new());
    }

    #[test]
    fn a_lost_refresh_answer_is_given_again_once_within_a_day() {
        let mut kept = db();
        let db = &mut kept.0;
        let tokens = |answer: &Value| {
            (
                answer["access_token"].as_str().unwrap().to_string(),
                answer["refresh_token"].as_str().unwrap().to_string(),
            )
        };
        let ended = |db: &mut Accounts, id: &str, spent: &str| {
            assert!(refused(db.refresh(spent, id)).contains("signed out"));
            assert_eq!(db.grants("guest").unwrap(), Vec::<Value>::new());
        };

        let (id, first) = signed_in(db, Access::Sync);
        let (_, spent) = tokens(&first);
        let (lost_access, lost_refresh) = tokens(&db.refresh(&spent, &id).unwrap());
        let (access, refresh) = tokens(&db.refresh(&spent, &id).unwrap());
        assert!(db.caller(&lost_access).unwrap().is_none(), "the lost pair ends");
        assert!(db.caller(&access).unwrap().is_some());
        db.refresh(&refresh, &id).unwrap();
        ended(db, &id, &lost_refresh);

        let (id, first) = signed_in(db, Access::Sync);
        let (_, spent) = tokens(&first);
        db.refresh(&spent, &id).unwrap();
        db.refresh(&spent, &id).unwrap();
        ended(db, &id, &spent);

        let (id, first) = signed_in(db, Access::Sync);
        let (_, spent) = tokens(&first);
        db.refresh(&spent, &id).unwrap();
        db.conn.execute("UPDATE tokens SET used_at = ? WHERE used_at IS NOT NULL", [now() - 86400]).unwrap();
        ended(db, &id, &spent);

        let (id, first) = signed_in(db, Access::Sync);
        let (_, spent) = tokens(&first);
        let (access, _) = tokens(&db.refresh(&spent, &id).unwrap());
        db.caller(&access).unwrap();
        ended(db, &id, &spent);

        let (id, first) = signed_in(db, Access::Sync);
        let (_, spent) = tokens(&first);
        let (_, refresh) = tokens(&db.refresh(&spent, &id).unwrap());
        db.refresh(&refresh, &id).unwrap();
        ended(db, &id, &spent);
    }

    #[test]
    fn a_use_that_cant_be_recorded_is_refused() {
        let mut kept = db();
        let db = &mut kept.0;
        let (id, first) = signed_in(db, Access::Sync);
        let spent = first["refresh_token"].as_str().unwrap().to_string();
        let next = db.refresh(&spent, &id).unwrap();
        let access = next["access_token"].as_str().unwrap();
        db.conn.pragma_update(None, "query_only", true).unwrap();
        assert!(db.caller(access).is_err());
        db.conn.pragma_update(None, "query_only", false).unwrap();
        db.caller(access).unwrap().unwrap();
        assert!(refused(db.refresh(&spent, &id)).contains("signed out"));
    }

    #[test]
    fn a_confidential_app_has_a_secret_and_a_public_one_none() {
        let kept = db();
        let db = &kept.0;
        let (id, secret) = app(db, true);
        let secret = secret.unwrap();
        assert!(db.app(&id).unwrap().unwrap().confidential);
        assert!(db.app_secret_is(&id, &secret).unwrap());
        assert!(!db.app_secret_is(&id, "wrong").unwrap());
        let (public, none) = app(db, false);
        assert_eq!(none, None);
        assert!(!db.app(&public).unwrap().unwrap().confidential);
        assert!(!db.app_secret_is(&public, "").unwrap());
        assert!(db.app("no such app").unwrap().is_none());
    }

    #[test]
    fn apps_nobody_approves_are_capped_and_forgotten() {
        let mut kept = db();
        let db = &mut kept.0;
        let (approved, _) = signed_in(db, Access::Read);
        let (oldest, _) = app(db, false);
        for _ in 1..UNAPPROVED {
            app(db, false);
        }
        let (newest, _) = app(db, false);
        assert!(db.app(&oldest).unwrap().is_none(), "the oldest waiting app makes room");
        assert!(db.app(&newest).unwrap().is_some());
        let left = |db: &Accounts, age: i64| {
            db.conn.execute("UPDATE apps SET created_at = ?", [now() - age]).unwrap();
            db.prune().unwrap();
            db.conn.query_row("SELECT count(*) FROM apps", [], |r| r.get::<_, i64>(0)).unwrap()
        };
        assert_eq!(left(db, 3600 - 60), UNAPPROVED + 1, "kept for an hour");
        assert_eq!(left(db, 3600), 1);
        assert!(db.app(&approved).unwrap().is_some());
    }

    /// A link the caller's phone makes, opened.
    fn linked(db: &mut Accounts, caller: &Caller, gives: Gives) -> (String, Link) {
        let code = db.key_link(caller, gives).unwrap().0;
        let link = db.linked(&code).unwrap().unwrap();
        (code, link)
    }

    fn phone(db: &mut Accounts, account: &str, key: &str) -> Caller {
        let (id, _) = app(db, false);
        let code = db.approve(account, key, &id, Access::Sync, &challenge(), BACK).unwrap();
        let tokens = db.exchange(&code, &id, VERIFIER, None).unwrap();
        db.caller(tokens["access_token"].as_str().unwrap()).unwrap().unwrap()
    }

    fn other() -> Opens {
        Opens { file: "locked-other.db".into(), key: Key::random().unwrap() }
    }

    #[test]
    fn an_invite_gives_a_sign_in_key_once_within_its_week_to_the_username_it_holds() {
        let mut kept = db();
        let db = &mut kept.0;
        let (code, expires) = db.invite(None).unwrap();
        assert!((now() + 7 * 86400 - 60..=now() + 7 * 86400).contains(&expires), "a week");
        let link = db.linked(&code).unwrap().unwrap();
        assert!(link.username.is_none() && !link.fixed && link.gives == Gives::First && link.opens.is_none());
        let opens = other();
        assert!(matches!(db.accept(&code, &link, "a-key", &opens, None), Err(Error::Invalid(_))), "no username yet");
        assert!(!db.hold(&code, "guest").unwrap(), "only guest replaces guest's");
        assert!(db.hold(&code, "guest_2").unwrap() && db.taken("guest_2").unwrap());
        let link = db.linked(&code).unwrap().unwrap();
        db.accept(&code, &link, "a-key", &opens, None).unwrap();
        let (opened, replaced) = db.sign_in("guest_2", "A KEY").unwrap().unwrap();
        assert!(opened.key == opens.key && opened.file == opens.file && replaced.is_none());
        assert!(matches!(db.accept(&code, &link, "again", &opens, None), Err(Error::NotFound(_))));
        assert!(db.linked(&code).unwrap().is_none() && !db.hold(&code, "guest_9").unwrap(), "it's used");
        assert!(db.sign_in("guest", "a-key").unwrap().is_none() && db.sign_in("guest_2", KEY).unwrap().is_none());

        let (late, link) = invited(db, "guest_3");
        db.conn.execute("UPDATE invites SET expires_at = ? WHERE joined_at IS NULL", [now()]).unwrap();
        assert!(db.linked(&late).unwrap().is_none() && db.accept(&late, &link, "late", &opens, None).is_err());
        assert!(!db.joined("guest_3").unwrap() && !db.taken("guest_3").unwrap(), "its username is free again");
        let new = db.invite(None).unwrap().0;
        assert!(db.hold(&new, "guest_3").unwrap());
    }

    #[test]
    fn a_username_is_held_for_one_invite_until_it_picks_another_or_is_canceled() {
        let mut kept = db();
        let db = &mut kept.0;
        let (first, second) = (db.invite(None).unwrap().0, db.invite(None).unwrap().0);
        assert!(db.hold(&first, "sam").unwrap() && db.hold(&first, "sam").unwrap());
        assert!(!db.hold(&second, "sam").unwrap() && db.linked(&second).unwrap().unwrap().username.is_none());
        assert!(db.hold(&first, "robin").unwrap() && db.hold(&second, "sam").unwrap(), "robin let sam go");
        assert!(db.cancel_invite(&invite_id(&first)).unwrap() && !db.cancel_invite(&invite_id(&first)).unwrap());
        assert!(db.linked(&first).unwrap().is_none() && !db.taken("robin").unwrap());
        assert!(!db.cancel_invite("not an id").unwrap());

        let fixed = db.invite(Some("alex")).unwrap().0;
        assert!(!db.hold(&fixed, "robin").unwrap() && !db.hold(&second, "alex").unwrap());
        let again = db.invite(Some("alex")).unwrap().0;
        assert!(db.linked(&fixed).unwrap().is_none(), "a newer one for the same logbook replaces it");
        assert_eq!(db.linked(&again).unwrap().unwrap().username.as_deref(), Some("alex"));
        assert!(matches!(db.invite(Some("sam")), Err(Error::Conflict(_))), "someone just picked it");
    }

    #[test]
    fn invites_are_shown_until_theyre_used_and_then_by_who_joined() {
        let mut kept = db();
        let db = &mut kept.0;
        let code = invited(db, "sam").0;
        let shown = db.invites().unwrap();
        assert_eq!(
            (shown["open"].as_array().unwrap().len(), shown["open"][0]["id"].clone()),
            (1, invite_id(&code).into())
        );
        assert!(shown["open"][0]["username"].is_null() && !shown.to_string().contains(&code), "nor its link");
        assert_eq!(shown["joined"].as_array().unwrap().iter().map(|j| &j["username"]).collect::<Vec<_>>(), ["guest"]);
        let link = db.linked(&code).unwrap().unwrap();
        db.accept(&code, &link, "a-key", &other(), None).unwrap();
        assert!(!db.cancel_invite(&invite_id(&code)).unwrap(), "who joined stays");
        let shown = db.invites().unwrap();
        assert_eq!((shown["open"].clone(), shown["joined"].as_array().unwrap().len()), (json!([]), 2));
        db.remove("sam").unwrap();
        assert_eq!(db.invites().unwrap()["joined"].as_array().unwrap().len(), 1);
        for _ in 0..OPEN_INVITES {
            db.invite(None).unwrap();
        }
        assert!(matches!(db.invite(None), Err(Error::Conflict(_))));
    }

    #[test]
    fn a_host_db_from_before_invites_had_their_own_table_opens_and_its_old_ones_open_nothing() {
        let kept = db();
        let path = kept.1.join("host.db");
        kept.0.conn.execute_batch("DROP TABLE invites").unwrap();
        let old = "INSERT INTO links VALUES (?, 'sam', 'first', NULL, NULL, ?)";
        kept.0.conn.execute(old, params![hash("an-old-code"), now() + 60]).unwrap();
        let mut now = Accounts::open(&path).unwrap();
        assert!(now.linked("an-old-code").unwrap().is_none() && !now.taken("sam").unwrap());
        assert!(now.sign_in("guest", KEY).unwrap().is_some());
        join(&mut now, "sam", "a-key");
    }

    #[test]
    fn a_wrong_or_old_sign_in_key_approves_nothing() {
        let mut kept = db();
        let db = &mut kept.0;
        let (id, _) = app(db, false);
        for (account, key) in [("guest", "wrong"), ("nobody", KEY), ("guest", "")] {
            let approved = db.approve(account, key, &id, Access::Read, &challenge(), BACK);
            assert!(matches!(approved, Err(Error::Forbidden(_))));
        }
        assert_eq!(db.grants("guest").unwrap(), Vec::<Value>::new());
    }

    #[test]
    fn a_new_sign_in_key_opens_the_same_logbook_and_the_old_one_does_for_a_week() {
        let mut kept = db();
        let db = &mut kept.0;
        let caller = phone(db, "guest", KEY);
        let (code, link) = linked(db, &caller, Gives::Again);
        let opens = link.opens.clone().unwrap();
        assert!(opens.key == caller.opens.key);
        db.accept(&code, &link, "new", &opens, None).unwrap();
        assert!(db.sign_in("guest", "new").unwrap().is_some_and(|(o, at)| o.key == opens.key && at.is_none()));
        assert!(db.sign_in("guest", KEY).unwrap().is_some_and(|(o, at)| o.key == opens.key && at.is_some()));
        assert_eq!(db.grants("guest").unwrap().len(), 1, "nobody is signed out");
        assert!(db.key_replaced("guest").unwrap().is_some());

        assert!(matches!(db.key_link(&caller, Gives::Again), Err(Error::Conflict(_))), "the old key keeps its week");
        assert!(db.key_link(&caller, Gives::Fresh).is_ok());
        db.conn.execute("UPDATE accounts SET key_made_at = ?", [now() - 7 * 86400]).unwrap();
        assert!(db.sign_in("guest", KEY).unwrap().is_none() && db.key_replaced("guest").unwrap().is_none());
        db.prune().unwrap();
        let sql = "SELECT count(*) FROM accounts WHERE old_locked IS NULL";
        assert_eq!(db.conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap(), 1);
        assert!(db.key_link(&caller, Gives::Again).is_ok());
    }

    #[test]
    fn a_replaced_key_cancels_the_new_one_and_everything_signed_in() {
        let mut kept = db();
        let db = &mut kept.0;
        let caller = phone(db, "guest", KEY);
        assert!(db.cancel_new_key("guest", KEY).is_err(), "nothing to cancel");
        let (code, link) = linked(db, &caller, Gives::Again);
        db.accept(&code, &link, "new", &caller.opens, None).unwrap();
        assert!(db.cancel_new_key("guest", "new").is_err(), "the new one can't");
        db.cancel_new_key("guest", KEY).unwrap();
        assert!(db.sign_in("guest", "new").unwrap().is_none());
        assert!(db.sign_in("guest", KEY).unwrap().is_some_and(|(_, at)| at.is_none()));
        assert_eq!(db.grants("guest").unwrap(), Vec::<Value>::new());
    }

    #[test]
    fn a_fresh_start_ends_the_old_key_and_only_its_account_s_apps() {
        let mut kept = db();
        let db = &mut kept.0;
        join(db, "guest_2", "key-2");
        phone(db, "guest_2", "key-2");
        let caller = phone(db, "guest", KEY);
        let (code, link) = linked(db, &caller, Gives::Fresh);
        let opens = other();
        db.accept(&code, &link, "new", &opens, None).unwrap();
        assert!(db.sign_in("guest", KEY).unwrap().is_none());
        assert!(db.sign_in("guest", "new").unwrap().is_some_and(|(o, _)| o.file == opens.file && o.key == opens.key));
        assert_eq!((db.grants("guest").unwrap().len(), db.grants("guest_2").unwrap().len()), (0, 1));
    }

    #[test]
    fn a_removed_phone_s_link_gives_nothing() {
        let mut kept = db();
        let db = &mut kept.0;
        let caller = phone(db, "guest", KEY);
        let (code, link) = linked(db, &caller, Gives::Again);
        assert!(db.revoke("guest", &short(&caller.grant)).unwrap());
        assert!(db.linked(&code).unwrap().is_none());
        assert!(db.accept(&code, &link, "new", &caller.opens, None).is_err());
        assert!(db.sign_in("guest", KEY).unwrap().is_some_and(|(_, at)| at.is_none()));
    }

    #[test]
    fn a_logbook_moves_to_another_file_only_from_where_it_is() {
        let mut kept = db();
        let db = &mut kept.0;
        assert!(!db.refile("guest", "locked-elsewhere.db", "locked-new.db").unwrap());
        assert!(db.refile("guest", "locked-guest.db", "locked-new.db").unwrap());
        assert_eq!(db.sign_in("guest", KEY).unwrap().unwrap().0.file, "locked-new.db");
    }

    #[test]
    fn what_the_server_keeps_opens_no_logbook() {
        let mut kept = db();
        let db = &mut kept.0;
        let caller = phone(db, "guest", KEY);
        db.key_link(&caller, Gives::Again).unwrap();
        let forged = "a token of the server owner's";
        for sql in [
            "INSERT INTO tokens SELECT ?1, id, 0, NULL, NULL, NULL, ?2 FROM grants",
            "INSERT OR REPLACE INTO tokens SELECT ?1, id, 0, NULL, NULL, (SELECT locked FROM accounts), ?2 FROM grants",
            "INSERT OR REPLACE INTO tokens SELECT ?1, id, 0, NULL, NULL, (SELECT locked FROM links), ?2 FROM grants",
        ] {
            db.conn.execute(sql, params![hash(forged), now() + 60]).unwrap();
            assert!(db.caller(forged).unwrap().is_none(), "{sql}");
        }
        db.conn.execute("UPDATE accounts SET key = ?", [hash("chosen")]).unwrap();
        assert!(db.sign_in("guest", "chosen").unwrap().is_none(), "a key put in its place opens nothing");
        let raw = |name: &str| std::fs::read(kept.1.join(name)).unwrap_or_default();
        let found = [raw("host.db"), raw("host.db-wal")].concat();
        assert!(!found.windows(32).any(|w| w == caller.opens.key.bytes()));
    }

    #[test]
    fn a_spent_refresh_token_opens_nothing_after_a_day_or_once_its_pair_is_used() {
        let mut kept = db();
        let db = &mut kept.0;
        let locks = |db: &Accounts| -> i64 {
            let sql = "SELECT count(*) FROM tokens WHERE refresh AND used_at IS NOT NULL AND locked IS NOT NULL";
            db.conn.query_row(sql, [], |r| r.get(0)).unwrap()
        };
        let (id, first) = signed_in(db, Access::Sync);
        let next = db.refresh(first["refresh_token"].as_str().unwrap(), &id).unwrap();
        assert_eq!(locks(db), 1);
        db.caller(next["access_token"].as_str().unwrap()).unwrap().unwrap();
        assert_eq!(locks(db), 0, "the pair arrived");
        db.refresh(next["refresh_token"].as_str().unwrap(), &id).unwrap();
        db.prune().unwrap();
        assert_eq!(locks(db), 1);
        db.conn
            .execute("UPDATE tokens SET used_at = ? WHERE refresh AND used_at IS NOT NULL", [now() - 86400])
            .unwrap();
        db.prune().unwrap();
        assert_eq!(locks(db), 0);
    }

    #[test]
    fn a_backup_signs_nobody_in() {
        let mut kept = db();
        let (_, tokens) = signed_in(&mut kept.0, Access::Sync);
        let copy = kept.1.join("copy.db");
        let waiting = kept.0.invite(None).unwrap().0;
        kept.0.conn.execute("VACUUM INTO ?", [copy.to_string_lossy()]).unwrap();
        assert_eq!(for_backup(&copy).unwrap(), [("guest".to_string(), "locked-guest.db".to_string())]);
        let restored = Accounts::open(&copy).unwrap();
        assert!(restored.caller(tokens["access_token"].as_str().unwrap()).unwrap().is_none());
        assert!(restored.sign_in("guest", KEY).unwrap().is_some(), "its person still signs in");
        assert!(restored.linked(&waiting).unwrap().is_none(), "an invite isn't in it");
    }

    #[test]
    fn a_lock_moved_or_changed_in_host_db_opens_nothing() {
        for change in [
            "UPDATE grants SET access = 'write'",
            "UPDATE grants SET account = 'guest_2'",
            "UPDATE tokens SET expires_at = expires_at + 1",
        ] {
            let mut kept = db();
            let db = &mut kept.0;
            join(db, "guest_2", "guest_2-key-01");
            let (_, tokens) = signed_in(db, Access::Read);
            let token = tokens["access_token"].as_str().unwrap();
            assert!(db.caller(token).unwrap().is_some());
            db.conn.execute(change, []).unwrap();
            assert!(!matches!(db.caller(token), Ok(Some(_))), "{change}");
        }
        let mut kept = db();
        let db = &mut kept.0;
        join(db, "guest_2", "guest_2-key-01");
        let theirs = "UPDATE accounts SET (key, locked) = (SELECT key, locked FROM accounts WHERE name = 'guest')";
        db.conn.execute(theirs, []).unwrap();
        assert!(db.sign_in("guest", KEY).unwrap().is_some());
        assert!(!matches!(db.sign_in("guest_2", KEY), Ok(Some(_))));
    }

    #[test]
    fn what_was_removed_leaves_host_db_and_its_log() {
        let mut kept = db();
        signed_in(&mut kept.0, Access::Sync);
        kept.0.conn.execute("UPDATE tokens SET expires_at = 0", []).unwrap();
        kept.0.conn.execute("UPDATE codes SET expires_at = 0", []).unwrap();
        kept.0.tidy().unwrap();
        let left: i64 = kept.0.conn.query_row("SELECT count(*) FROM tokens", [], |r| r.get(0)).unwrap();
        let log = std::fs::read_dir(&kept.1)
            .unwrap()
            .map(|f| f.unwrap())
            .find(|f| f.file_name().to_string_lossy().ends_with("-wal"));
        assert_eq!((left, log.map_or(0, |f| f.metadata().unwrap().len())), (0, 0));
    }

    #[test]
    fn a_removed_admin_is_no_longer_the_admin() {
        let mut kept = db();
        let db = &mut kept.0;
        db.set_setting("admin", "guest").unwrap();
        db.remove("guest_2").unwrap();
        assert_eq!(db.admin().unwrap().as_deref(), Some("guest"));
        db.remove("guest").unwrap();
        assert_eq!(db.admin().unwrap(), None);
    }

    #[test]
    fn an_account_removes_only_its_own_approvals() {
        let mut kept = db();
        let db = &mut kept.0;
        signed_in(db, Access::Read);
        let (_, tokens) = signed_in(db, Access::Write);
        let listed = db.grants("guest").unwrap();
        assert_eq!(listed.len(), 2);
        let id = listed.iter().find(|g| g["access"] == "write").unwrap()["id"].as_str().unwrap().to_string();
        assert_eq!(id.len(), 8);
        assert!(!db.revoke("guest_2", &id).unwrap());
        assert!(db.revoke("guest", &id).unwrap());
        assert!(db.caller(tokens["access_token"].as_str().unwrap()).unwrap().is_none());
        assert_eq!(db.grants("guest").unwrap().len(), 1);
    }

    fn sealed(address: &str, account: &str, key: &Key, notice: &str) -> Sealed {
        let lock = NoticeKey::read(notice).unwrap().lock();
        Sealed::new(&Address::parse(address).unwrap(), false, account, &lock, key).unwrap()
    }

    #[test]
    fn an_address_is_read_by_its_person_and_the_notice_key_and_goes_with_its_account() {
        let mut kept = db();
        let db = &mut kept.0;
        let ((code, link), opens) = (invited(db, "guest_2"), other());
        db.accept(&code, &link, "a-key", &opens, Some(&sealed("sam@example.com", "guest_2", &opens.key, "n"))).unwrap();
        let own = |db: &Accounts, key: &Key| {
            db.own_email("guest_2", key).unwrap().map(|own| own.address.as_str().to_string())
        };
        assert_eq!(own(db, &opens.key).as_deref(), Some("sam@example.com"));
        assert_eq!(own(db, &other().key), None);
        let read = |db: &Accounts, notice: &str| {
            let all = db.emails(&NoticeKey::read(notice).unwrap()).unwrap();
            all.into_iter().map(|(n, a, _)| (n, a.map(|a| a.as_str().to_string()))).collect::<Vec<_>>()
        };
        let sam = Some("sam@example.com".to_string());
        assert_eq!(read(db, "n"), [("guest".into(), None), ("guest_2".into(), sam)]);
        assert_eq!(read(db, "another"), [("guest".into(), None), ("guest_2".into(), None)]);
        db.set_email("guest_2", &sealed("new@example.com", "guest_2", &opens.key, "n")).unwrap();
        assert_eq!(own(db, &opens.key).as_deref(), Some("new@example.com"));
        assert!(db.set_email("nobody", &sealed("sam@example.com", "nobody", &opens.key, "n")).is_err());

        let raw = |name: &str| std::fs::read(kept.1.join(name)).unwrap_or_default();
        let found = [raw("host.db"), raw("host.db-wal")].concat();
        assert!(!found.windows(11).any(|w| w == b"example.com"));
        kept.0.remove("guest_2").unwrap();
        let left: i64 = kept.0.conn.query_row("SELECT count(*) FROM emails", [], |r| r.get(0)).unwrap();
        assert_eq!(left, 0);
    }

    #[test]
    fn an_address_stays_its_person_s_through_a_new_key_and_a_fresh_start() {
        let mut kept = db();
        let db = &mut kept.0;
        let caller = phone(db, "guest", KEY);
        db.set_email("guest", &sealed("sam@example.com", "guest", &caller.opens.key, "n")).unwrap();
        let (code, link) = linked(db, &caller, Gives::Again);
        db.accept(&code, &link, "new", &caller.opens, None).unwrap();
        assert!(db.own_email("guest", &caller.opens.key).unwrap().is_some());
        let (code, link) = linked(db, &caller, Gives::Fresh);
        let opens = other();
        db.accept(&code, &link, "newer", &opens, None).unwrap();
        assert!(db.own_email("guest", &caller.opens.key).unwrap().is_none(), "the old key opens nothing");
        assert_eq!(db.own_email("guest", &opens.key).unwrap().unwrap().address.as_str(), "sam@example.com");
        assert!(db.emails(&NoticeKey::read("n").unwrap()).unwrap()[0].1.is_some());
    }

    #[test]
    fn a_host_db_from_before_addresses_opens_and_so_does_this_one_there() {
        let kept = db();
        let path = kept.1.join("host.db");
        kept.0.conn.execute_batch("DROP TABLE emails").unwrap();
        let opens = kept.0.sign_in("guest", KEY).unwrap().unwrap().0;
        let now = Accounts::open(&path).unwrap();
        now.set_email("guest", &sealed("sam@example.com", "guest", &opens.key, "n")).unwrap();
        let version: i64 = now.conn.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(version, 2, "a server put back to the version before still opens it");
    }
}
