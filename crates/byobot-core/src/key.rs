//! The key a server's stores are encrypted under, and opening a store's file with it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, ErrorCode, OpenFlags, OptionalExtension};
use zeroize::Zeroizing;

use crate::error::{Error, Result};
use crate::ids::hex;

/// 256 random bits, gone from memory once dropped.
#[derive(Clone, PartialEq, Eq)]
pub struct Key(Zeroizing<[u8; 32]>);

impl Key {
    pub fn random() -> Result<Key> {
        let mut bytes = Zeroizing::new([0; 32]);
        getrandom::fill(bytes.as_mut()).map_err(|e| Error::Store(format!("no randomness: {e}")))?;
        Ok(Key(bytes))
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Key> {
        Some(Key(Zeroizing::new(bytes.try_into().ok()?)))
    }

    pub fn bytes(&self) -> &[u8] {
        self.0.as_ref()
    }

    /// As SQLCipher takes a raw key.
    fn literal(&self) -> Zeroizing<String> {
        Zeroizing::new(format!("x'{}'", Zeroizing::new(hex(self.bytes())).as_str()))
    }
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key")
    }
}

/// Where a store is: its file, and the key it's encrypted under, if it is.
#[derive(Clone, Debug)]
pub struct Place {
    pub path: PathBuf,
    pub key: Option<Key>,
}

impl<P: AsRef<Path>> From<P> for Place {
    fn from(path: P) -> Place {
        Place { path: path.as_ref().into(), key: None }
    }
}

impl From<&Place> for Place {
    fn from(at: &Place) -> Place {
        at.clone()
    }
}

impl Place {
    /// A connection to the file, which is refused unless it's encrypted under the key, or plain without one.
    pub(crate) fn connect(&self, flags: OpenFlags, busy: Duration) -> Result<Connection> {
        let conn = Connection::open_with_flags(&self.path, flags)?;
        conn.busy_timeout(busy)?;
        let Some(key) = &self.key else { return Ok(conn) };
        let able: Option<String> = conn.query_row("PRAGMA cipher_version", [], |r| r.get(0)).optional()?;
        if able.is_none() {
            return Err(Error::Store("this byobot can't open a locked logbook".into()));
        }
        conn.query_row("PRAGMA cipher_log_level = NONE", [], |_| Ok(())).optional()?;
        conn.query_row(&format!("PRAGMA key = \"{}\"", key.literal().as_str()), [], |_| Ok(())).optional()?;
        conn.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(())).map_err(|e| {
            if e.sqlite_error_code() == Some(ErrorCode::NotADatabase) {
                Error::Forbidden("this logbook isn't locked with that key".into())
            } else {
                e.into()
            }
        })?;
        Ok(conn)
    }

    /// Write `conn`'s whole database to this place, whose file mustn't exist yet.
    pub(crate) fn fill(&self, conn: &Connection) -> Result<()> {
        let key = self.key.as_ref().map(Key::literal).unwrap_or_default();
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        conn.execute("ATTACH ?1 AS copy KEY ?2", [&self.path.to_string_lossy(), key.as_str()])?;
        let copied = conn
            .query_row("SELECT sqlcipher_export('copy')", [], |_| Ok(()))
            .and_then(|()| conn.pragma_update(Some("copy"), "user_version", version));
        conn.execute_batch("DETACH copy")?;
        Ok(copied?)
    }
}

#[cfg(test)]
#[cfg(feature = "locked")]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::query::query;
    use crate::scratch::Scratch;
    use crate::table::{Store, command_named, open};

    const GYM: &str = "Example gym";

    fn log(store: &mut Store) {
        let args = json!({"kind": "location", "id": "example_gym", "payload": {"name": GYM}});
        let actor = json!({"kind": "human", "id": "me"});
        command_named("log").unwrap().run(store, &actor, args.as_object().unwrap().clone()).unwrap();
    }

    /// Whether any file beside the store holds the gym's name.
    fn readable(scratch: &Scratch) -> bool {
        std::fs::read_dir(&scratch.0)
            .unwrap()
            .any(|f| std::fs::read(f.unwrap().path()).unwrap().windows(GYM.len()).any(|bytes| bytes == GYM.as_bytes()))
    }

    #[test]
    fn a_locked_store_is_unreadable_on_disk_and_opens_only_with_its_key() {
        let scratch = Scratch::new();
        let at = Place { path: scratch.db(), key: Some(Key::random().unwrap()) };
        let mut store = open(&at).unwrap();
        log(&mut store);
        assert!(!readable(&scratch), "while it's open");
        assert_eq!(query(&at, "SELECT name FROM locations", 10, 5.0).unwrap()["rows"], json!([{"name": GYM}]));
        drop(store);
        assert!(!readable(&scratch), "once it's closed");
        assert_eq!(open(&at).unwrap().records("location").unwrap().len(), 1);
        let other = Place { key: Some(Key::random().unwrap()), ..at.clone() };
        for wrong in [Place::from(&at.path), other] {
            assert!(open(&wrong).is_err());
            assert!(query(&wrong, "SELECT name FROM locations", 10, 5.0).is_err());
        }
    }

    #[test]
    fn a_key_never_opens_a_plain_store() {
        let scratch = Scratch::new();
        log(&mut open(scratch.db()).unwrap());
        let locked = Place { path: scratch.db(), key: Some(Key::random().unwrap()) };
        assert!(matches!(open(&locked), Err(Error::Forbidden(_))));
        assert_eq!(open(scratch.db()).unwrap().records("location").unwrap().len(), 1, "and leaves it as it was");
    }

    #[test]
    fn a_copy_under_a_new_key_holds_the_same_logbook() {
        let scratch = Scratch::new();
        let mut plain = open(scratch.0.join("plain.db")).unwrap();
        log(&mut plain);
        let first = Place { path: scratch.0.join("first.db"), key: Some(Key::random().unwrap()) };
        plain.copy(&first).unwrap();
        let second = Place { path: scratch.0.join("second.db"), key: Some(Key::random().unwrap()) };
        open(&first).unwrap().copy(&second).unwrap();
        let copy = open(&second).unwrap();
        assert_eq!((copy.store_id(), copy.store_key()), (plain.store_id(), plain.store_key()));
        assert_eq!((copy.head().unwrap(), copy.events(0).unwrap()), (plain.head().unwrap(), plain.events(0).unwrap()));
        assert!(plain.copy(&second).is_err(), "never over another store");
    }

    #[test]
    fn a_query_cant_reach_the_key_or_write_a_copy() {
        let scratch = Scratch::new();
        let at = Place { path: scratch.db(), key: Some(Key::random().unwrap()) };
        open(&at).unwrap();
        for sql in [
            "SELECT sqlcipher_export('main')",
            "SELECT * FROM pragma_key",
            "SELECT * FROM pragma_cipher_settings",
            "PRAGMA key",
            "PRAGMA cipher_version",
            "ATTACH 'copy.db' AS copy KEY ''",
        ] {
            assert!(query(&at, sql, 10, 5.0).is_err(), "{sql}");
        }
    }
}
