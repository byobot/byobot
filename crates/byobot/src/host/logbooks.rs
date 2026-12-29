//! The accounts' logbooks on the server's disk: each one locked file in its account's folder, open only while a request
//! that brought its key is answered.

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use byobot_core::error::Error;
use byobot_core::table::{self, Store, unseen};
use byobot_core::table::{Key, Place};
use serde_json::{Value, json};

use super::accounts::{Caller, Gives, Link, Opens, private, secret};
use super::email::{Address, Sealed};
use super::{ACCOUNT_BYTES, Host, READS};
use crate::home::{Home, LOCKED};
use crate::owner::Opened;
use crate::whoop::Whoop;

/// How long a change of an account's file waits for the requests reading it.
pub const WAIT: Duration = Duration::from_secs(20);
/// Whoever opens an account's file shares this lock, so the file isn't copied or replaced meanwhile.
const LOCK: &str = "logbook.lock";
/// Everyone takes this one before `LOCK`, so new requests line up behind whoever waits for the file to be free.
const DOOR: &str = "logbook.door";

fn lock_file(dir: &Path, name: &str) -> Result<File, Error> {
    let path = dir.join(name);
    private(&path).map_err(|e| Error::Store(format!("{}: {e}", path.display())))
}

fn shared(dir: &Path, name: &str) -> Result<File, Error> {
    let file = lock_file(dir, name)?;
    file.lock_shared().map_err(|e| Error::Store(format!("{}: {e}", dir.display())))?;
    Ok(file)
}

/// The account whose folder is `dir`, with nobody else reading its file until this is dropped.
pub fn alone(dir: &Path, wait: Duration) -> Result<[File; 2], Error> {
    let until = Instant::now() + wait;
    Ok([whole(dir, DOOR, until)?, whole(dir, LOCK, until)?])
}

fn whole(dir: &Path, name: &str, until: Instant) -> Result<File, Error> {
    let file = lock_file(dir, name)?;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
            Err(TryLockError::WouldBlock) => {
                return Err(Error::Busy("the logbook is in use; try again in a minute".into()));
            }
            Err(TryLockError::Error(e)) => return Err(Error::Store(format!("{}: {e}", dir.display()))),
        }
    }
}

/// Open the logbook `at` a place, which must be there already, taking no more than its share of the disk and of memory.
pub fn open(at: &Place) -> Result<Opened, Error> {
    open_up_to(at, ACCOUNT_BYTES)
}

fn open_up_to(at: &Place, most: i64) -> Result<Opened, Error> {
    let dir = at.path.parent().unwrap_or(Path::new("."));
    if !at.path.is_file() {
        return Err(moved());
    }
    let held = shared(dir, DOOR).and_then(|_door| shared(dir, LOCK))?;
    let mut store = there(at)?;
    store.limit(most);
    store.limit_reads(READS);
    Ok(Opened { store, _held: Some(held) })
}

/// The store at a place, never a new one. Its key came out of a lock that opened, so a file it doesn't open is damaged.
fn there(at: &Place) -> Result<Store, Error> {
    if !at.path.is_file() {
        return Err(moved());
    }
    table::open(at).map_err(|e| match e {
        Error::Forbidden(_) => Error::Store(format!("{} is damaged", at.path.display())),
        e => e,
    })
}

/// A request that came just before the account's file was replaced.
fn moved() -> Error {
    Error::Busy("this logbook was just moved; try again".into())
}

/// Copy the locked file at `from` as it stands, still locked, while nothing has it open; false if it isn't there.
pub fn copy(from: &Path, to: &Path) -> Result<bool, Error> {
    let io = |e: std::io::Error| Error::Store(format!("{}: {e}", from.display()));
    let (Some(dir), Some(into)) = (from.parent().filter(|d| d.is_dir()), to.parent()) else { return Ok(false) };
    let _alone = alone(dir, WAIT)?;
    if !from.is_file() {
        return Ok(false);
    }
    std::fs::create_dir_all(into).map_err(io)?;
    for end in ["", "-wal"] {
        let [from, to] = [from, to].map(|p| PathBuf::from(format!("{}{end}", p.display())));
        if from.is_file() {
            std::fs::copy(&from, &to).and_then(|_| File::open(&to)?.sync_all()).map_err(io)?;
        }
    }
    Ok(true)
}

fn new_file() -> Result<String, Error> {
    let name: String = secret()?.chars().filter(char::is_ascii_alphanumeric).take(12).collect();
    Ok(format!("{LOCKED}{name}.db"))
}

/// Make sure a new file's name is on the disk before `host.db` counts on it.
fn flushed(dir: &Path) -> Result<(), Error> {
    File::open(dir).and_then(|d| d.sync_all()).map_err(|e| Error::Store(format!("{}: {e}", dir.display())))
}

/// Take away a database file and what SQLite keeps beside it.
fn delete(path: &Path) {
    for end in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(PathBuf::from(format!("{}{end}", path.display())));
    }
}

impl Host {
    pub(super) fn folder(&self, account: &str) -> PathBuf {
        Home::named(&self.root, account).dir
    }

    /// Where `account`'s logbook is.
    pub(super) fn place(&self, account: &str, opens: &Opens) -> Arc<Place> {
        Arc::new(Place { path: self.folder(account).join(&opens.file), key: Some(opens.key.clone()) })
    }

    /// Spend a link for the sign-in key its page showed. A new account's logbook is made here, or the one its profile
    /// already holds is locked, and the `email` it came with is kept. A fresh start copies the logbook to a new file under
    /// a new key and signs out every app.
    pub(super) fn join(
        &self,
        code: &str,
        link: &Link,
        sign_in_key: &str,
        email: Option<&Address>,
    ) -> Result<(), Error> {
        let account = link.account()?;
        let dir = self.folder(account);
        let accept =
            |opens: &Opens, email: Option<&Sealed>| self.accounts(|a| a.accept(code, link, sign_in_key, opens, email));
        if let (Gives::Again, Some(opens)) = (link.gives, &link.opens) {
            return accept(opens, None);
        }
        let new = Opens { file: new_file()?, key: Key::random()? };
        let email = email
            .zip(self.asks.as_ref())
            .map(|(address, asks)| Sealed::new(address, false, account, &asks.lock, &new.key))
            .transpose()?;
        let to = self.place(account, &new);
        let _alone = alone(&dir, WAIT)?;
        let plain = dir.join("byobot.db");
        let made = match &link.opens {
            Some(old) => there(&self.place(account, old)).and_then(|s| s.copy(&to)),
            None if plain.is_file() => table::open(&plain).and_then(|s| s.copy(&to)),
            None => table::open(to.as_ref()).map(drop),
        };
        let kept = made.and_then(|()| flushed(&dir)).and_then(|()| accept(&new, email.as_ref()));
        if let Err(e) = kept {
            delete(&to.path);
            return Err(e);
        }
        match &link.opens {
            Some(old) => self.end(account, old),
            None if plain.is_file() => {
                Whoop::new(&dir).seal(&dir, &new.key)?;
                delete(&plain);
            }
            None => {}
        }
        Ok(())
    }

    /// Take away the plain files of accounts that joined, in case the server stopped just before it did.
    pub(super) fn clear_plain(&self) -> Result<(), Error> {
        for (name, file) in self.accounts(|a| a.files())? {
            let dir = self.folder(&name);
            if dir.join(file).is_file() {
                delete(&dir.join("byobot.db"));
            }
        }
        Ok(())
    }

    /// Take away what a fresh start left behind: the old file and the WHOOP sign-in sealed under its key.
    fn end(&self, account: &str, old: &Opens) {
        let place = self.place(account, old);
        delete(&place.path);
        let mut whoop = self.whoop_in(&place);
        std::thread::spawn(move || whoop.disconnect());
    }

    /// Put an empty logbook in the place of the caller's, so their phone, which holds a whole copy, fills it again as it
    /// syncs. The phone says which logbook it holds and how far it has seen. When the server has more, it answers with its
    /// head, and the phone sends that back once its person says to leave the rest.
    pub(super) fn start_over(&self, caller: &Caller, sent: &Value) -> Result<Value, Error> {
        let text = |field: &str| sent[field].as_str().unwrap_or_default();
        let new = Opens { file: new_file()?, key: caller.opens.key.clone() };
        let (old, to) = (self.place(&caller.account, &caller.opens), self.place(&caller.account, &new));
        let _alone = alone(&self.folder(&caller.account), WAIT)?;
        if let Ok(Some(head)) = there(&old).and_then(|s| unseen(&s, sent)) {
            return Ok(json!({"started_over": false, "head": head}));
        }
        let made = table::open(to.as_ref()).and_then(|mut s| s.adopt(text("store_id"), text("store_key")));
        let kept = made
            .and_then(|()| flushed(&self.folder(&caller.account)))
            .and_then(|()| self.accounts(|a| a.refile(&caller.account, &caller.opens.file, &new.file)));
        if !matches!(kept, Ok(true)) {
            delete(&to.path);
            kept?;
            return Err(moved());
        }
        delete(&old.path);
        tracing::warn!(account = caller.account, "started a logbook over from a phone");
        Ok(json!({"started_over": true}))
    }
}

#[cfg(test)]
mod tests {
    use byobot_core::table::{command_named, start_over};

    use super::super::accounts::Access;
    use super::super::accounts::tests::KEY;
    use super::super::tests::{approved, person};
    use super::*;

    struct Test(Host);

    impl Drop for Test {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0.root);
        }
    }

    fn host() -> Test {
        let root = std::env::temp_dir().join(format!("byobot-logbooks-{}", secret().unwrap()));
        Test(Host::new(root, "https://byobot.example.com", Default::default()).unwrap())
    }

    fn log(store: &mut Store, name: &str) -> Result<Value, Error> {
        let args = json!({"kind": "location", "id": name, "payload": {"name": name, "notes": "x".repeat(3000)}});
        let actor = json!({"kind": "human", "id": "me"});
        command_named("log").unwrap().run(store, &actor, args.as_object().unwrap().clone())
    }

    /// The database files in `account`'s folder.
    fn kept(host: &Host, account: &str) -> Vec<String> {
        let files = std::fs::read_dir(host.folder(account)).unwrap().map(|f| f.unwrap().file_name());
        let mut names: Vec<_> = files.map(|f| f.into_string().unwrap()).filter(|f| f.contains(".db")).collect();
        names.sort();
        names
    }

    #[test]
    fn a_full_logbook_takes_nothing_new_and_is_still_read_and_the_others_write_on() {
        let t = host();
        let [mine, theirs] = ["guest", "guest_2"].map(|name| t.0.place(name, &person(&t.0, name).opens));
        let mut full = open_up_to(&mine, 4 << 20).unwrap().store;
        let refused = (0..2000).find_map(|n| log(&mut full, &format!("gym_{n}")).err()).expect("it fills up");
        assert!(matches!(&refused, Error::Conflict(m) if m.contains("logbook is full")), "{refused}");
        assert!(!full.records("location").unwrap().is_empty());
        log(&mut open(&theirs).unwrap().store, "gym").unwrap();
    }

    #[test]
    fn a_logbook_s_file_is_replaced_only_once_nobody_reads_it() {
        let t = host();
        let caller = person(&t.0, "guest");
        let place = t.0.place("guest", &caller.opens);
        let reading = open(&place).unwrap();
        let dir = t.0.folder("guest");
        assert!(matches!(alone(&dir, Duration::ZERO), Err(Error::Busy(_))));
        drop(reading);
        let names = start_over(&open(&place).unwrap().store, None).unwrap();
        t.0.start_over(&caller, &names).unwrap();
        assert!(matches!(open(&place), Err(Error::Busy(_))), "a request from before is told to try again");
        assert!(matches!(t.0.start_over(&caller, &names), Err(Error::Busy(_))), "and starts nothing over");
        assert_eq!(kept(&t.0, "guest").len(), 1);
    }

    #[test]
    fn a_link_that_was_spent_meanwhile_leaves_no_file_behind() {
        let t = host();
        let caller = person(&t.0, "guest");
        let code = t.0.accounts(|a| a.key_link(&caller, Gives::Fresh)).unwrap().0;
        let link = t.0.accounts(|a| a.linked(&code)).unwrap().unwrap();
        t.0.join(&code, &link, "new-1", None).unwrap();
        let after = kept(&t.0, "guest");
        assert!(t.0.join(&code, &link, "new-2", None).is_err());
        assert_eq!(kept(&t.0, "guest"), after);
        assert!(t.0.accounts(|a| a.sign_in("guest", "new-1")).unwrap().is_some());
    }

    #[test]
    fn a_fresh_start_moves_the_whole_logbook_under_a_key_the_old_one_doesnt_open() {
        let t = host();
        let caller = person(&t.0, "guest");
        let before = t.0.place("guest", &caller.opens);
        log(&mut open(&before).unwrap().store, "example_gym").unwrap();
        let code = t.0.accounts(|a| a.key_link(&caller, Gives::Fresh)).unwrap().0;
        let link = t.0.accounts(|a| a.linked(&code)).unwrap().unwrap();
        t.0.join(&code, &link, "new-1", None).unwrap();
        let (opens, _) = t.0.accounts(|a| a.sign_in("guest", "new-1")).unwrap().unwrap();
        let now = t.0.place("guest", &opens);
        assert_eq!(open(&now).unwrap().store.records("location").unwrap().len(), 1);
        let old_key = Place { path: now.path.clone(), key: before.key.clone() };
        assert!(open(&old_key).is_err() && !before.path.exists());
    }

    #[test]
    fn each_app_opens_the_logbook_with_its_own_lock() {
        let t = host();
        let apps = [Access::Read, Access::Write, Access::Sync].map(|a| approved(&t.0, "guest", a).0);
        let (signed_in, _) = t.0.accounts(|a| a.sign_in("guest", KEY)).unwrap().unwrap();
        for app in &apps {
            assert!(app.opens.key == signed_in.key && open(&t.0.place("guest", &app.opens)).is_ok());
        }
    }
}
