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
  challenge TEXT NOT NULL, redirect_uri TEXT NOT NULL, expires_at INTEGER NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS tokens (hash BLOB PRIMARY KEY, grant_id TEXT NOT NULL REFERENCES grants ON DELETE CASCADE,
  refresh INTEGER NOT NULL, spent INTEGER NOT NULL, expires_at INTEGER NOT NULL) STRICT;
CREATE INDEX IF NOT EXISTS grants_by_account ON grants (account);
";

pub const INVITE_SECONDS: i64 = 7 * 24 * 3600;
const CODE_SECONDS: i64 = 300;
pub const ACCESS_SECONDS: i64 = 3600;
const REFRESH_SECONDS: i64 = 90 * 24 * 3600;
/// Apps that registered but were never approved are forgotten after this long.
const UNAPPROVED_SECONDS: i64 = 24 * 3600;
/// At most this many apps wait unapproved at once, so registering can't fill the disk.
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

/// Who an access token speaks for.
#[derive(Clone, Debug)]
pub struct Caller {
    pub account: String,
    pub app: String,
    pub access: Access,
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

    pub fn set_password(&self, account: &str, hash: &str) -> Result<(), Error> {
        let sql = "INSERT INTO accounts VALUES (?1, ?2) ON CONFLICT DO UPDATE SET password = ?2";
        self.conn.execute(sql, [account, hash])?;
        Ok(())
    }

    /// A code that sets `account`'s password once, within a week.
    pub fn invite(&self, account: &str) -> Result<String, Error> {
        let code = secret()?;
        let sql = "INSERT INTO invites VALUES (?, ?, ?)";
        self.conn.execute(sql, params![hash(&code), account, now() + INVITE_SECONDS])?;
        Ok(code)
    }

    /// The account an unexpired invite is for.
    pub fn invited(&self, code: &str) -> Result<Option<String>, Error> {
        let sql = "SELECT account FROM invites WHERE hash = ? AND expires_at > ?";
        Ok(self.conn.query_row(sql, params![hash(code), now()], |r| r.get(0)).optional()?)
    }

    /// Spend an invite to set its account's password; the account it was for.
    pub fn accept(&mut self, code: &str, password_hash: &str) -> Result<String, Error> {
        let tx = self.conn.transaction()?;
        let sql = "DELETE FROM invites WHERE hash = ? AND expires_at > ? RETURNING account";
        let account: Option<String> = tx.query_row(sql, params![hash(code), now()], |r| r.get(0)).optional()?;
        let account = account.ok_or_else(|| Error::NotFound("this invite was used or has expired".into()))?;
        tx.execute(
            "INSERT INTO accounts VALUES (?1, ?2) ON CONFLICT DO UPDATE SET password = ?2",
            [&account, password_hash],
        )?;
        tx.commit()?;
        Ok(account)
    }

    /// Register an app (RFC 7591); its id, and a secret if it asked to be confidential.
    pub fn register(&self, app: &App) -> Result<(String, Option<String>), Error> {
        self.prune()?;
        let waiting: i64 = self.conn.query_row(
            "SELECT count(*) FROM apps WHERE NOT EXISTS (SELECT 1 FROM grants WHERE app = apps.id)",
            [],
            |r| r.get(0),
        )?;
        if waiting >= UNAPPROVED {
            return Err(Error::Conflict("too many apps are waiting to be approved; try again later".into()));
        }
        let id = secret()?;
        let secret = if app.confidential { Some(secret()?) } else { None };
        let uris = serde_json::to_string(&app.redirect_uris).expect("JSON");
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

    /// The account approved the app: a grant, and the one-time code the app trades for its tokens.
    pub fn approve(
        &mut self,
        account: &str,
        app: &str,
        access: Access,
        challenge: &str,
        redirect_uri: &str,
    ) -> Result<String, Error> {
        let (grant, code) = (grant_id()?, secret()?);
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT INTO grants VALUES (?, ?, ?, ?, ?, NULL)",
            params![grant, account, app, access.name(), now()],
        )?;
        tx.execute(
            "INSERT INTO codes VALUES (?, ?, ?, ?, ?)",
            params![hash(&code), grant, challenge, redirect_uri, now() + CODE_SECONDS],
        )?;
        tx.commit()?;
        Ok(code)
    }

    /// Trade a code for tokens. The code goes whatever happens; it works once, for the app it was made for, with
    /// the verifier whose hash the app sent when it asked, at the same redirect, within five minutes.
    pub fn exchange(
        &mut self,
        code: &str,
        app: &str,
        verifier: &str,
        redirect_uri: Option<&str>,
    ) -> Result<Value, Error> {
        let tx = self.conn.transaction()?;
        let sql = "DELETE FROM codes WHERE hash = ? RETURNING grant_id, challenge, redirect_uri, expires_at";
        let row: Option<(String, String, String, i64)> =
            tx.query_row(sql, [hash(code)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).optional()?;
        let refused = |why: &str| Error::Forbidden(format!("invalid_grant: {why}"));
        let result = match row {
            None => Err(refused("the code was used or never given")),
            Some((_, _, _, expires)) if expires <= now() => Err(refused("the code has expired")),
            Some((grant, challenge, uri, _)) => {
                let owner: Option<String> =
                    tx.query_row("SELECT app FROM grants WHERE id = ?", [&grant], |r| r.get(0)).optional()?;
                if owner.as_deref() != Some(app) {
                    Err(refused("the code was given to another app"))
                } else if BASE64URL_NOPAD.encode(&Sha256::digest(verifier.as_bytes())) != challenge {
                    Err(refused("the code verifier doesn't match"))
                } else if redirect_uri.is_some_and(|r| r != uri) {
                    Err(refused("the redirect URI doesn't match"))
                } else {
                    issue(&tx, &grant)
                }
            }
        };
        tx.commit()?;
        result
    }

    /// Spend a refresh token for a new pair. One presented again after it was spent ends its grant: only a copy of
    /// it could be.
    pub fn refresh(&mut self, token: &str, app: &str) -> Result<Value, Error> {
        let tx = self.conn.transaction()?;
        let sql = "SELECT t.grant_id, t.spent, t.expires_at, g.app FROM tokens t JOIN grants g ON g.id = t.grant_id \
                   WHERE t.hash = ? AND t.refresh";
        let row: Option<(String, bool, i64, String)> =
            tx.query_row(sql, [hash(token)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).optional()?;
        let refused = |why: &str| Error::Forbidden(format!("invalid_grant: {why}"));
        let result = match row {
            None => Err(refused("the refresh token isn't known")),
            Some((_, _, _, owner)) if owner != app => Err(refused("the refresh token was given to another app")),
            Some((grant, true, _, _)) => {
                tx.execute("DELETE FROM grants WHERE id = ?", [&grant])?;
                Err(refused("the refresh token was already used, so this app was signed out"))
            }
            Some((_, _, expires, _)) if expires <= now() => Err(refused("the refresh token has expired")),
            Some((grant, false, _, _)) => {
                tx.execute("UPDATE tokens SET spent = 1 WHERE hash = ?", [hash(token)])?;
                issue(&tx, &grant)
            }
        };
        tx.commit()?;
        result
    }

    /// Who an unexpired access token speaks for.
    pub fn caller(&self, token: &str) -> Result<Option<Caller>, Error> {
        let sql = "SELECT g.id, g.account, a.name, g.access FROM tokens t JOIN grants g ON g.id = t.grant_id \
                   JOIN apps a ON a.id = g.app WHERE t.hash = ? AND NOT t.refresh AND t.expires_at > ?";
        let row: Option<(String, Caller)> = self
            .conn
            .query_row(sql, params![hash(token), now()], |r| {
                Ok((
                    r.get(0)?,
                    Caller { account: r.get(1)?, app: r.get(2)?, access: Access::named(&r.get::<_, String>(3)?)? },
                ))
            })
            .optional()?;
        let Some((grant, caller)) = row else { return Ok(None) };
        // Only `app list` reads it, so a full disk mustn't turn every app away.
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
fn private(path: &Path) -> std::io::Result<()> {
    let mut dir = std::fs::DirBuilder::new();
    dir.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut dir, 0o700);
    dir.create(path.parent().unwrap_or(Path::new(".")))?;
    let mut file = std::fs::OpenOptions::new();
    file.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut file, 0o600);
    file.open(path).map(drop)
}

/// A fresh access and refresh token for `grant`, as the token endpoint answers them.
fn issue(tx: &Transaction, grant: &str) -> Result<Value, Error> {
    let (access, refresh) = (secret()?, secret()?);
    let sql = "INSERT INTO tokens VALUES (?, ?, ?, 0, ?)";
    tx.execute(sql, params![hash(&access), grant, false, now() + ACCESS_SECONDS])?;
    tx.execute(sql, params![hash(&refresh), grant, true, now() + REFRESH_SECONDS])?;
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
    byobot_core::time::Moment { micros: seconds * 1_000_000, offset_minutes: 0 }.stamp()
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
        db.approve("guest", &id, Access::Read, "challenge", "http://127.0.0.1:9/cb").unwrap();
        db.prune().unwrap();
        assert_eq!(db.grants("guest").unwrap().len(), 1, "its code still works");
        db.conn.execute("UPDATE codes SET expires_at = 0", []).unwrap();
        db.prune().unwrap();
        assert_eq!(db.grants("guest").unwrap(), Vec::<Value>::new());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_app_gets_in_when_host_db_cant_be_written() {
        let path = std::env::temp_dir().join(format!("byobot-host-{}.db", secret().unwrap()));
        let mut accounts = Accounts::open(&path).unwrap();
        accounts.set_password("guest", "a hash").unwrap();
        let app = App { name: "Example agent".into(), redirect_uris: vec![], confidential: false };
        let (app, _) = accounts.register(&app).unwrap();
        let verifier = "v".repeat(43);
        let challenge = BASE64URL_NOPAD.encode(&Sha256::digest(verifier.as_bytes()));
        let code = accounts.approve("guest", &app, Access::Read, &challenge, "http://127.0.0.1/cb").unwrap();
        let tokens = accounts.exchange(&code, &app, &verifier, None).unwrap();
        accounts.conn.pragma_update(None, "query_only", true).unwrap();
        let caller = accounts.caller(tokens["access_token"].as_str().unwrap()).unwrap();
        assert_eq!(caller.map(|c| c.account).as_deref(), Some("guest"));
        drop(accounts);
        for end in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{end}", path.display()));
        }
    }
}
