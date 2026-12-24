//! The server's own database, `host.db` in the byobot home: accounts, the apps people approved and the codes and
//! tokens those apps hold, as `spec/access.qnt` models them. Codes, tokens and passwords are kept only as hashes.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use byobot_core::error::Error;
use data_encoding::{BASE64URL_NOPAD, HEXLOWER};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const VERSION: i64 = 1;
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS settings (name TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS accounts (name TEXT PRIMARY KEY, password TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS invites (hash BLOB PRIMARY KEY, account TEXT NOT NULL, expires_at INTEGER NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS apps (id TEXT PRIMARY KEY, name TEXT NOT NULL, redirect_uris TEXT NOT NULL, secret BLOB,
  created_at INTEGER NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS grants (id TEXT PRIMARY KEY, account TEXT NOT NULL REFERENCES accounts ON DELETE CASCADE,
  app TEXT NOT NULL REFERENCES apps ON DELETE CASCADE, access TEXT NOT NULL, created_at INTEGER NOT NULL,
  used_at INTEGER) STRICT;
CREATE TABLE IF NOT EXISTS codes (hash BLOB PRIMARY KEY, grant_id TEXT NOT NULL REFERENCES grants ON DELETE CASCADE,
  challenge TEXT NOT NULL, redirect_uri TEXT NOT NULL, spent INTEGER NOT NULL, expires_at INTEGER NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS tokens (hash BLOB PRIMARY KEY, grant_id TEXT NOT NULL REFERENCES grants ON DELETE CASCADE,
  refresh INTEGER NOT NULL, parent BLOB, used_at INTEGER, expires_at INTEGER NOT NULL) STRICT;
CREATE INDEX IF NOT EXISTS tokens_by_parent ON tokens (parent);
CREATE INDEX IF NOT EXISTS grants_by_account ON grants (account);
";

const INVITE_SECONDS: i64 = 7 * 24 * 3600;
const RESET_SECONDS: i64 = 24 * 3600;
const CODE_SECONDS: i64 = 300;
pub const ACCESS_SECONDS: i64 = 3600;
const REFRESH_SECONDS: i64 = 90 * 24 * 3600;
/// How long a spent refresh token may get a new pair again, for an app whose answer was lost.
const LOST_SECONDS: i64 = 60;
/// Apps that registered but were never approved are forgotten after this long.
const UNAPPROVED_SECONDS: i64 = 3600;
/// At most this many apps wait unapproved at once, so registering can't fill the disk; a new one pushes out the
/// oldest.
const UNAPPROVED: i64 = 500;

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

/// A link's code that sets a password.
pub struct Invite {
    pub code: String,
    pub resets: bool,
    pub expires_at: i64,
}

/// Who an access token speaks for.
#[derive(Clone, Debug)]
pub struct Caller {
    pub account: String,
    pub app: String,
    pub access: Access,
    /// The approval behind the token, by the id `grants` shows.
    pub grant: String,
}

impl Accounts {
    pub fn open(path: &Path) -> Result<Accounts, Error> {
        private(path).map_err(|e| Error::Store(format!("{}: {e}", path.display())))?;
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.pragma_update(None, "journal_mode", "wal")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > VERSION {
            return Err(Error::Store(format!("host.db is from a newer byobot (version {version})")));
        }
        conn.execute_batch(SCHEMA)?;
        conn.pragma_update(None, "user_version", VERSION)?;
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

    /// The account's password hash, if it has one.
    pub fn password(&self, account: &str) -> Result<Option<String>, Error> {
        let sql = "SELECT password FROM accounts WHERE name = ?";
        Ok(self.conn.query_row(sql, [account], |r| r.get(0)).optional()?)
    }

    /// Set `account`'s password, which ends the account's approvals.
    pub fn set_password(&mut self, account: &str, hash: &str) -> Result<(), Error> {
        let tx = self.conn.transaction()?;
        password(&tx, account, hash)?;
        tx.commit()?;
        Ok(())
    }

    /// Every account with a password.
    pub fn names(&self) -> Result<Vec<String>, Error> {
        let mut stmt = self.conn.prepare("SELECT name FROM accounts ORDER BY name")?;
        Ok(stmt.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?)
    }

    /// The account that may invite people from its phone.
    pub fn admin(&self) -> Result<Option<String>, Error> {
        self.setting("admin")
    }

    /// Forget `account`: its password, invites and approvals, and that it was the admin.
    pub fn remove(&mut self, account: &str) -> Result<(), Error> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM invites WHERE account = ?", [account])?;
        tx.execute("DELETE FROM accounts WHERE name = ?", [account])?;
        tx.execute("DELETE FROM settings WHERE name = 'admin' AND value = ?", [account])?;
        tx.commit()?;
        Ok(())
    }

    /// A link's code that sets `account`'s password once, within a week, or resets it within a day. It replaces the
    /// account's open links.
    pub fn invite(&mut self, account: &str) -> Result<Invite, Error> {
        self.link(account, true)
    }

    /// An invite to an account with no password yet, as the admin's phone makes one, so it never replaces a
    /// password.
    pub fn invite_new(&mut self, account: &str) -> Result<Invite, Error> {
        self.link(account, false)
    }

    fn link(&mut self, account: &str, may_reset: bool) -> Result<Invite, Error> {
        let code = secret()?;
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM invites WHERE account = ?", [account])?;
        let resets: bool =
            tx.query_row("SELECT EXISTS (SELECT 1 FROM accounts WHERE name = ?)", [account], |r| r.get(0))?;
        if resets && !may_reset {
            return Err(Error::Conflict(format!("{account} already has a password")));
        }
        let expires_at = now() + if resets { RESET_SECONDS } else { INVITE_SECONDS };
        tx.execute("INSERT INTO invites VALUES (?, ?, ?)", params![hash(&code), account, expires_at])?;
        tx.commit()?;
        Ok(Invite { code, resets, expires_at })
    }

    /// The account an unexpired invite is for, and whether it resets a password.
    pub fn invited(&self, code: &str) -> Result<Option<(String, bool)>, Error> {
        let sql = "SELECT account, EXISTS (SELECT 1 FROM accounts WHERE name = account) FROM invites \
                   WHERE hash = ? AND expires_at > ?";
        Ok(self.conn.query_row(sql, params![hash(code), now()], |r| Ok((r.get(0)?, r.get(1)?))).optional()?)
    }

    /// Spend an invite to set its account's password, which ends the account's approvals; the account it was for.
    pub fn accept(&mut self, code: &str, password_hash: &str) -> Result<String, Error> {
        let tx = self.conn.transaction()?;
        let sql = "DELETE FROM invites WHERE hash = ? AND expires_at > ? RETURNING account";
        let account: Option<String> = tx.query_row(sql, params![hash(code), now()], |r| r.get(0)).optional()?;
        let account = account.ok_or_else(|| Error::NotFound("this invite was used or has expired".into()))?;
        password(&tx, &account, password_hash)?;
        tx.commit()?;
        Ok(account)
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

    /// The account approved the app: a grant, and the one-time code the app trades for its tokens. `password` is the
    /// hash that was checked; refused if it isn't the account's any more.
    pub fn approve(
        &mut self,
        account: &str,
        password: &str,
        app: &str,
        access: Access,
        challenge: &str,
        redirect_uri: &str,
    ) -> Result<String, Error> {
        let (grant, code) = (grant_id()?, secret()?);
        let tx = self.conn.transaction()?;
        let added = tx.execute(
            "INSERT INTO grants SELECT ?, name, ?, ?, ?, NULL FROM accounts WHERE name = ? AND password = ?",
            params![grant, app, access.name(), now(), account, password],
        )?;
        if added == 0 {
            return Err(Error::Forbidden("the password changed".into()));
        }
        tx.execute(
            "INSERT INTO codes VALUES (?, ?, ?, ?, 0, ?)",
            params![hash(&code), grant, challenge, redirect_uri, now() + CODE_SECONDS],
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
        let sql = "SELECT grant_id, challenge, redirect_uri, spent, expires_at FROM codes WHERE hash = ?";
        let row: Option<(String, String, String, bool, i64)> = tx
            .query_row(sql, [hash(code)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .optional()?;
        tx.execute("UPDATE codes SET spent = 1 WHERE hash = ?", [hash(code)])?;
        let refused = |why: &str| Error::Forbidden(format!("invalid_grant: {why}"));
        let result = match row {
            None => Err(refused("the code isn't known")),
            Some((grant, _, _, true, _)) => {
                tx.execute("DELETE FROM grants WHERE id = ?", [&grant])?;
                Err(refused("the code was already used, so this app was signed out"))
            }
            Some((_, _, _, _, expires)) if expires <= now() => Err(refused("the code has expired")),
            Some((grant, challenge, uri, _, _)) => {
                let owner: Option<String> =
                    tx.query_row("SELECT app FROM grants WHERE id = ?", [&grant], |r| r.get(0)).optional()?;
                if owner.as_deref() != Some(app) {
                    Err(refused("the code was given to another app"))
                } else if BASE64URL_NOPAD.encode(&Sha256::digest(verifier.as_bytes())) != challenge {
                    Err(refused("the code verifier doesn't match"))
                } else if redirect_uri.is_some_and(|r| r != uri) {
                    Err(refused("the redirect URI doesn't match"))
                } else {
                    issue(&tx, &grant, None)
                }
            }
        };
        tx.commit()?;
        result
    }

    /// Spend a refresh token for a new pair. One presented again after it was spent ends its grant, since only a
    /// copy of it could be, unless its answer was lost: within a minute, while the pair it got is untouched, it gets
    /// a new pair once more and that pair ends.
    pub fn refresh(&mut self, token: &str, app: &str) -> Result<Value, Error> {
        let tx = self.conn.transaction()?;
        let presented = hash(token);
        let sql = "SELECT t.grant_id, t.used_at, t.expires_at, g.app, g.account, a.name FROM tokens t \
                   JOIN grants g ON g.id = t.grant_id JOIN apps a ON a.id = g.app WHERE t.hash = ? AND t.refresh";
        let row: Option<(String, Option<i64>, i64, String, String, String)> = tx
            .query_row(sql, [&presented], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))
            .optional()?;
        let refused = |why: &str| Error::Forbidden(format!("invalid_grant: {why}"));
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
                issue(&tx, &grant, Some(&presented))
            }
            Some((grant, Some(_), _, _, account, name)) => {
                tracing::warn!(%account, app = name, "a spent refresh token came back, so the app was signed out");
                tx.execute("DELETE FROM grants WHERE id = ?", [&grant])?;
                Err(refused("the refresh token was already used, so this app was signed out"))
            }
            Some((_, _, expires, ..)) if expires <= now() => Err(refused("the refresh token has expired")),
            Some((grant, None, ..)) => {
                tx.execute("UPDATE tokens SET used_at = ? WHERE hash = ?", params![now(), presented])?;
                issue(&tx, &grant, Some(&presented))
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

    /// Who an unexpired access token speaks for.
    pub fn caller(&self, token: &str) -> Result<Option<Caller>, Error> {
        let sql = "SELECT g.id, t.used_at IS NULL, g.account, a.name, g.access FROM tokens t \
                   JOIN grants g ON g.id = t.grant_id JOIN apps a ON a.id = g.app \
                   WHERE t.hash = ? AND NOT t.refresh AND t.expires_at > ?";
        let row: Option<(String, bool, Caller)> = self
            .conn
            .query_row(sql, params![hash(token), now()], |r| {
                let grant: String = r.get(0)?;
                let caller = Caller {
                    account: r.get(2)?,
                    app: r.get(3)?,
                    access: Access::named(&r.get::<_, String>(4)?)?,
                    grant: short(&grant),
                };
                Ok((grant, r.get(1)?, caller))
            })
            .optional()?;
        let Some((grant, first, caller)) = row else { return Ok(None) };
        // A used pair is never given again, so a first use is refused unless it's recorded.
        if first {
            self.conn.execute("UPDATE tokens SET used_at = ? WHERE hash = ?", params![now(), hash(token)])?;
        }
        // Best effort: a full disk mustn't turn away an app already in.
        let _ = self.conn.execute("UPDATE grants SET used_at = ? WHERE id = ?", params![now(), grant]);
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

    /// Forget what has expired, approvals nothing can use any more and apps nobody approved.
    pub fn prune(&self) -> Result<(), Error> {
        let t = now();
        self.conn.execute("DELETE FROM codes WHERE expires_at <= ?", [t])?;
        self.conn.execute("DELETE FROM tokens WHERE expires_at <= ?", [t])?;
        self.conn.execute("DELETE FROM invites WHERE expires_at <= ?", [t])?;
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

/// A new password shuts out whoever knew the old one, so it ends the account's approvals, and its open invites.
fn password(tx: &Transaction, account: &str, hash: &str) -> Result<(), Error> {
    tx.execute("INSERT INTO accounts VALUES (?1, ?2) ON CONFLICT DO UPDATE SET password = ?2", [account, hash])?;
    tx.execute("DELETE FROM grants WHERE account = ?", [account])?;
    tx.execute("DELETE FROM invites WHERE account = ?", [account])?;
    Ok(())
}

/// A fresh access and refresh token for `grant`, as the token endpoint answers them, got for the refresh token
/// whose hash is `parent`, if any.
fn issue(tx: &Transaction, grant: &str, parent: Option<&[u8]>) -> Result<Value, Error> {
    let (access, refresh) = (secret()?, secret()?);
    let sql = "INSERT INTO tokens VALUES (?, ?, ?, ?, NULL, ?)";
    tx.execute(sql, params![hash(&access), grant, false, parent, now() + ACCESS_SECONDS])?;
    tx.execute(sql, params![hash(&refresh), grant, true, parent, now() + REFRESH_SECONDS])?;
    let reach: String = tx.query_row("SELECT access FROM grants WHERE id = ?", [grant], |r| r.get(0))?;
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
fn short(id: &str) -> String {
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
mod tests {
    use super::*;

    #[test]
    fn an_approval_nothing_can_use_any_more_is_forgotten() {
        let dir = std::env::temp_dir().join(format!("byobot-accounts-{}", secret().unwrap()));
        let mut db = Accounts::open(&dir.join("host.db")).unwrap();
        db.set_password("guest", "a hash").unwrap();
        let app = App {
            name: "Example coach".into(),
            redirect_uris: vec!["http://127.0.0.1:9/cb".into()],
            confidential: false,
        };
        let (id, _) = db.register(&app).unwrap();
        db.approve("guest", "a hash", &id, Access::Read, "challenge", "http://127.0.0.1:9/cb").unwrap();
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
        accounts.set_password("guest", "a hash").unwrap();
        let app = App { name: "Example agent".into(), redirect_uris: vec![], confidential: false };
        let (app, _) = accounts.register(&app).unwrap();
        let verifier = "v".repeat(43);
        let challenge = BASE64URL_NOPAD.encode(&Sha256::digest(verifier.as_bytes()));
        let code = accounts.approve("guest", "a hash", &app, Access::Read, &challenge, "http://127.0.0.1/cb").unwrap();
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
        db.set_password("guest", "hash").unwrap();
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
        let code = db.approve("guest", "hash", &id, access, &challenge(), BACK).unwrap();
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
        let approve = |db: &mut Accounts| db.approve("guest", "hash", &id, Access::Read, &challenge(), BACK).unwrap();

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
    fn a_password_changed_since_it_was_checked_approves_nothing() {
        let mut kept = db();
        let db = &mut kept.0;
        let (id, _) = app(db, false);
        db.set_password("guest", "new").unwrap();
        for (account, password) in [("guest", "hash"), ("nobody", "hash")] {
            let approved = db.approve(account, password, &id, Access::Read, &challenge(), BACK);
            assert!(matches!(approved, Err(Error::Forbidden(_))), "{account}");
            assert_eq!(db.grants(account).unwrap(), Vec::<Value>::new());
        }
        db.approve("guest", "new", &id, Access::Read, &challenge(), BACK).unwrap();
        assert_eq!(db.grants("guest").unwrap().len(), 1);
    }

    #[test]
    fn a_code_presented_again_ends_what_it_got() {
        let mut kept = db();
        let db = &mut kept.0;
        let (id, _) = app(db, false);
        let code = db.approve("guest", "hash", &id, Access::Read, &challenge(), BACK).unwrap();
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
    fn a_host_db_from_a_newer_byobot_is_left_alone() {
        let kept = db();
        let path = kept.1.join("host.db");
        assert!(Accounts::open(&path).is_ok(), "its own version opens again");
        kept.0.conn.pragma_update(None, "user_version", VERSION + 1).unwrap();
        let Err(e) = Accounts::open(&path) else { panic!("opened a newer host.db") };
        assert_eq!(e.to_string(), format!("host.db is from a newer byobot (version {})", VERSION + 1));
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
    fn a_lost_refresh_answer_is_given_again_once_within_a_minute() {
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
        db.conn.execute("UPDATE tokens SET used_at = ? WHERE used_at IS NOT NULL", [now() - 60]).unwrap();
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

    #[test]
    fn an_invite_sets_a_password_once_within_its_week() {
        let mut kept = db();
        let db = &mut kept.0;
        let Invite { code, resets, expires_at } = db.invite("guest_2").unwrap();
        let expires: i64 = db.conn.query_row("SELECT expires_at FROM invites", [], |r| r.get(0)).unwrap();
        assert_eq!((expires, resets), (expires_at, false));
        assert!((now() + 7 * 86400 - 60..=now() + 7 * 86400).contains(&expires), "a week");
        assert_eq!(db.invited(&code).unwrap(), Some(("guest_2".into(), false)));
        assert_eq!(db.accept(&code, "new").unwrap(), "guest_2");
        assert_eq!(db.password("guest_2").unwrap().as_deref(), Some("new"));
        assert!(db.invited(&code).unwrap().is_none());
        assert!(matches!(db.accept(&code, "again"), Err(Error::NotFound(_))));

        let late = db.invite("guest_2").unwrap().code;
        db.conn.execute("UPDATE invites SET expires_at = ?", [now()]).unwrap();
        assert!(db.invited(&late).unwrap().is_none());
        assert!(db.accept(&late, "late").is_err());
        assert_eq!(db.password("guest_2").unwrap().as_deref(), Some("new"));
    }

    #[test]
    fn a_link_that_resets_a_password_lasts_a_day_and_replaces_the_account_s_last() {
        let mut kept = db();
        let db = &mut kept.0;
        let other = db.invite("guest_2").unwrap().code;
        let first = db.invite("guest").unwrap().code;
        let Invite { code, resets, expires_at } = db.invite("guest").unwrap();
        assert!(resets && (now() + 86400 - 60..=now() + 86400).contains(&expires_at));
        assert_eq!(db.invited(&code).unwrap(), Some(("guest".into(), true)));
        assert_eq!(db.invited(&first).unwrap(), None);
        assert!(db.invite_new("guest").is_err());
        assert!(db.invited(&code).unwrap().is_some() && db.invited(&other).unwrap().is_some());
    }

    #[test]
    fn a_new_password_voids_only_its_account_s_open_invites() {
        let mut kept = db();
        let db = &mut kept.0;
        let (mine, other) = (db.invite("guest").unwrap().code, db.invite("guest_2").unwrap().code);
        db.set_password("guest", "set at the server").unwrap();
        assert!(db.invited(&mine).unwrap().is_none());
        assert!(db.accept(&mine, "late").is_err());
        assert_eq!(db.password("guest").unwrap().as_deref(), Some("set at the server"));
        assert_eq!(db.invited(&other).unwrap(), Some(("guest_2".into(), false)));
    }

    #[test]
    fn the_admin_s_invites_are_only_to_accounts_with_no_password() {
        let mut kept = db();
        let db = &mut kept.0;
        db.set_password("guest", "hash").unwrap();
        assert!(matches!(db.invite_new("guest"), Err(Error::Conflict(_))));
        assert_eq!(db.password("guest").unwrap().as_deref(), Some("hash"));
        let code = db.invite_new("guest_2").unwrap().code;
        assert_eq!(db.accept(&code, "new").unwrap(), "guest_2");
        assert!(matches!(db.invite_new("guest_2"), Err(Error::Conflict(_))));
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
    fn a_new_password_ends_only_its_account_s_approvals() {
        for invited in [false, true] {
            let mut kept = db();
            let db = &mut kept.0;
            let (_, tokens) = signed_in(db, Access::Write);
            db.set_password("guest_2", "hash").unwrap();
            let (other, _) = app(db, false);
            db.approve("guest_2", "hash", &other, Access::Read, &challenge(), BACK).unwrap();
            if invited {
                let code = db.invite("guest").unwrap().code;
                db.accept(&code, "new").unwrap();
            } else {
                db.set_password("guest", "new").unwrap();
            }
            assert!(db.caller(tokens["access_token"].as_str().unwrap()).unwrap().is_none(), "invited: {invited}");
            assert_eq!(db.grants("guest").unwrap(), Vec::<Value>::new());
            assert_eq!(db.grants("guest_2").unwrap().len(), 1);
        }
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
}
