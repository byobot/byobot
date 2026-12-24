//! The core for Swift: open a store, run a command from the core's table, take in Apple Health samples and step
//! sync, in JSON.

#![warn(clippy::panic, clippy::print_stdout, clippy::print_stderr)]

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use byobot_core::error::Error;
use byobot_core::table;
use serde_json::{Map, Value, json};

uniffi::setup_scaffolding!("ByobotCore");

#[derive(Debug, uniffi::Error)]
pub enum Failure {
    /// `code` is the core's, such as invalid or conflict.
    Refused { code: String, message: String },
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Failure::Refused { message, .. } = self;
        f.write_str(message)
    }
}

impl std::error::Error for Failure {}

impl From<Error> for Failure {
    fn from(e: Error) -> Failure {
        let out = e.to_json();
        Failure::Refused { code: text(&out["error"]), message: text(&out["message"]) }
    }
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn refused(message: String) -> Failure {
    Failure::Refused { code: "invalid".into(), message }
}

fn parsed(name: &str, json: &str) -> Result<Value, Failure> {
    serde_json::from_str(json).map_err(|e| refused(format!("{name} isn't JSON: {e}")))
}

/// What became of a server's answer.
#[derive(Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Applied {
    /// Taken in; `more` when another exchange is due.
    Synced { more: bool },
    /// The server's log changed under the phone; sync again from the start.
    Reset,
    /// The server holds another store; the phone keeps everything and counts it unsent.
    OtherStore,
    /// Nothing was taken in: the answer erases `records` the phone holds, more than the person agreed to.
    Erases { records: u64 },
}

#[derive(uniffi::Object)]
pub struct Store {
    store: Mutex<table::Store>,
    generation: AtomicU64,
}

#[uniffi::export]
impl Store {
    /// Open the store at `path`, making it if there is none. A new byobot may rebuild it here, so call it off the
    /// main thread.
    #[uniffi::constructor]
    pub fn open(path: String) -> Result<Arc<Store>, Failure> {
        let store = table::open(path)?;
        Ok(Arc::new(Store { store: Mutex::new(store), generation: AtomicU64::new(0) }))
    }

    /// Run a command from the core's table as the person; `args` is a JSON object.
    pub fn run(&self, command: String, args: String) -> Result<String, Failure> {
        let found = table::command_named(&command).ok_or_else(|| refused(format!("no command {command}")))?;
        let args: Map<String, Value> = match parsed("args", &args)? {
            Value::Object(args) => args,
            _ => return Err(refused("args is a JSON object".into())),
        };
        let out = found.run(&mut self.lock(), &json!({"kind": "human", "id": "me"}), args)?;
        if found.writes {
            self.generation.fetch_add(1, Ordering::SeqCst);
        }
        Ok(out.to_string())
    }

    /// Apple Health samples and the ones it says were deleted, each a JSON list.
    pub fn ingest(&self, samples: String, deleted: String) -> Result<String, Failure> {
        let list = |name, json| match parsed(name, json)? {
            Value::Array(items) => Ok(items),
            _ => Err(refused(format!("{name} is a JSON list"))),
        };
        let events = table::ingest_samples(&mut self.lock(), &list("samples", &samples)?, &list("deleted", &deleted)?)?;
        if !events.is_empty() {
            self.generation.fetch_add(1, Ordering::SeqCst);
        }
        Ok(json!({"events": events}).to_string())
    }

    /// The next request to send the server. One that isn't `sending` carries no events: it only asks whether the
    /// server holds this phone's store.
    pub fn sync_request(&self, sending: bool) -> Result<String, Failure> {
        Ok(table::request(&self.lock(), if sending { table::BATCH } else { 0 })?.to_string())
    }

    /// Apply the server's answer to the last request, unless it erases more than `erasing` records the phone holds.
    pub fn sync_apply(&self, answer: String, erasing: u64) -> Result<Applied, Failure> {
        let answer = parsed("answer", &answer)?;
        let mut store = self.lock();
        let records = erases(&store, &answer)?;
        if records > erasing {
            return Ok(Applied::Erases { records });
        }
        let before = store.head()?;
        let applied = table::apply(&mut store, &answer)?;
        if store.head()? != before {
            self.generation.fetch_add(1, Ordering::SeqCst);
        }
        Ok(match applied {
            table::Applied::Synced { more } => Applied::Synced { more },
            table::Applied::Reset => Applied::Reset,
            table::Applied::OtherStore => Applied::OtherStore,
        })
    }

    /// What to send the server so it starts its copy over from this phone's, `leaving` what it holds up to the head it
    /// answered with.
    pub fn start_over(&self, leaving: Option<String>) -> Result<String, Failure> {
        let leaving = leaving.map(|head| parsed("head", &head)).transpose()?;
        Ok(table::start_over(&self.lock(), leaving.as_ref())?.to_string())
    }

    /// Whether this store has synced with a server, and so holds that server's store.
    pub fn synced(&self) -> Result<bool, Failure> {
        Ok(table::synced(&self.lock())?)
    }

    /// Events the server doesn't have yet, as far as the phone knows.
    pub fn unsent(&self) -> Result<u64, Failure> {
        Ok(table::unsent(&self.lock())? as u64)
    }

    /// The whole logbook as `byobot export` writes it, for `byobot restore` or `byobot import logbook`. It holds the
    /// store's key.
    pub fn export(&self) -> Result<String, Failure> {
        Ok(self.lock().export()?.concat())
    }

    /// Goes up with every write, so a reader can tell when anything changed.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }
}

/// How many records an answer would erase that the phone still holds.
fn erases(store: &table::Store, answer: &Value) -> Result<u64, Failure> {
    let events = answer["events"].as_array().into_iter().flatten().filter(|e| e["op"] == "erase");
    let records: BTreeSet<_> =
        events.filter_map(|e| Some((e["record"]["kind"].as_str()?, e["record"]["id"].as_str()?))).collect();
    let mut count = 0;
    for (kind, id) in records {
        let held = store.history(kind, id)?;
        count += u64::from(held.iter().any(|e| e["op"] != "erase" && e.get("erased_by").is_none()));
    }
    Ok(count)
}

impl Store {
    fn lock(&self) -> MutexGuard<'_, table::Store> {
        // a panic mid-write rolled its transaction back, so the store is still whole
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder for one test's stores, removed when dropped.
    struct Dir(std::path::PathBuf);

    impl Dir {
        fn new() -> Dir {
            let test = std::thread::current().name().unwrap_or("t").replace("::", "-");
            let dir = std::env::temp_dir().join(format!("byobot-ffi-{}-{test}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Dir(dir)
        }

        fn phone(&self) -> Arc<Store> {
            Store::open(self.0.join("phone.db").to_string_lossy().into()).unwrap()
        }

        fn server(&self, name: &str) -> table::Store {
            table::open(self.0.join(format!("{name}.db"))).unwrap()
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_write_moves_the_generation_and_a_read_does_not() {
        let d = Dir::new();
        let s = d.phone();
        s.run("list".into(), r#"{"kind": "location"}"#.into()).unwrap();
        assert_eq!(s.generation(), 0);
        let args = r#"{"kind": "location", "id": "home", "payload": {"name": "Home"}}"#;
        s.run("log".into(), args.into()).unwrap();
        assert_eq!(s.generation(), 1);
        let out: Value =
            serde_json::from_str(&s.run("list".into(), r#"{"kind": "location"}"#.into()).unwrap()).unwrap();
        assert_eq!(out["items"][0]["name"], "Home");
    }

    #[test]
    fn failures_carry_the_core_code() {
        let d = Dir::new();
        let s = d.phone();
        let Err(Failure::Refused { code, .. }) = s.run("list".into(), r#"{"kind": "nothing"}"#.into()) else {
            panic!("listed nothing")
        };
        assert_eq!(code, "invalid");
        let Err(e) = s.run("nothing".into(), "{}".into()) else { panic!("ran nothing") };
        assert_eq!(e.to_string(), "no command nothing");
        assert!(s.run("list".into(), "[]".into()).is_err());
    }

    #[test]
    fn writes_after_a_caught_panic_are_kept() {
        let d = Dir::new();
        let s = d.phone();
        let panicked =
            std::panic::catch_unwind(|| s.lock().snapshot(|_| -> byobot_core::error::Result<()> { panic!() }));
        assert!(panicked.is_err());
        s.run("log".into(), r#"{"kind": "location", "id": "home", "payload": {"name": "Home"}}"#.into()).unwrap();
        drop(s);
        let again = d.phone();
        assert_eq!(again.lock().records("location").unwrap().len(), 1);
    }

    /// A server in the same process: exchanges until the phone has nothing more, returning the last outcome.
    fn sync_with(phone: &Store, server: &mut table::Store) -> Applied {
        loop {
            let request: Value = serde_json::from_str(&phone.sync_request(true).unwrap()).unwrap();
            let answer = table::serve(server, &request, table::BATCH).unwrap();
            match phone.sync_apply(answer.to_string(), 0).unwrap() {
                Applied::Synced { more: true } | Applied::Reset => continue,
                done => return done,
            }
        }
    }

    fn log_location(server: &mut table::Store, id: &str, name: &str) {
        let args = json!({"kind": "location", "id": id, "payload": {"name": name}});
        let log = table::command_named("log").unwrap();
        log.run(server, &json!({"kind": "human", "id": "me"}), args.as_object().unwrap().clone()).unwrap();
    }

    #[test]
    fn a_phone_takes_its_servers_store_and_both_end_with_every_event() {
        let d = Dir::new();
        let phone = d.phone();
        let mut home = d.server("home");
        log_location(&mut home, "gym", "Gym");
        assert!(!phone.synced().unwrap());

        assert_eq!(sync_with(&phone, &mut home), Applied::Synced { more: false });
        assert!(phone.synced().unwrap());
        assert_eq!(phone.lock().store_id(), home.store_id());
        assert_eq!(phone.generation(), 1, "what it pulled");
        phone.run("log".into(), r#"{"kind": "location", "id": "home", "payload": {"name": "Home"}}"#.into()).unwrap();
        assert_eq!(phone.unsent().unwrap(), 1);
        assert_eq!(sync_with(&phone, &mut home), Applied::Synced { more: false });
        assert_eq!((phone.generation(), phone.unsent().unwrap()), (2, 0), "nothing new came back");
        assert_eq!(home.records("location").unwrap().len(), 2);
        assert!(phone.sync_apply("{}".into(), 0).is_err(), "not an answer");

        let generation = phone.generation();
        let reset = json!({"sync": 1, "status": "reset", "store_id": home.store_id()});
        assert_eq!(phone.sync_apply(reset.to_string(), 0).unwrap(), Applied::Reset);
        let request: Value = serde_json::from_str(&phone.sync_request(true).unwrap()).unwrap();
        assert_eq!((&request["pulled"], request.get("head")), (&json!(0), None));
        assert_eq!(phone.generation(), generation);
    }

    #[test]
    fn a_phone_erases_what_it_holds_only_once_the_person_agrees() {
        let d = Dir::new();
        let phone = d.phone();
        let mut home = d.server("home");
        for id in ["gym", "park", "pool"] {
            log_location(&mut home, id, "Example");
        }
        sync_with(&phone, &mut home);
        phone.run("log".into(), r#"{"kind": "location", "id": "home", "payload": {"name": "Home"}}"#.into()).unwrap();
        let answered = |server: &mut table::Store| {
            let request: Value = serde_json::from_str(&phone.sync_request(true).unwrap()).unwrap();
            table::serve(server, &request, table::BATCH).unwrap().to_string()
        };
        answered(&mut home);
        let erase = table::command_named("erase").unwrap();
        for id in ["gym", "park", "home"] {
            let args = json!({"kind": "location", "id": id}).as_object().unwrap().clone();
            erase.run(&mut home, &json!({"kind": "human", "id": "me"}), args).unwrap();
        }

        let answer = answered(&mut home);
        let generation = phone.generation();
        for agreed in 0..3 {
            assert_eq!(phone.sync_apply(answer.clone(), agreed).unwrap(), Applied::Erases { records: 3 });
        }
        assert_eq!((phone.generation(), phone.unsent().unwrap()), (generation, 1), "nothing was taken in");
        assert_eq!(phone.lock().records("location").unwrap().len(), 4);
        assert_eq!(phone.sync_apply(answer.clone(), 3).unwrap(), Applied::Synced { more: false });
        assert!(matches!(phone.sync_apply(answer, 0).unwrap(), Applied::Synced { .. }), "the same answer asks nothing");
        assert_eq!(phone.lock().records("location").unwrap().len(), 1);
        assert_eq!(phone.sync_apply(answered(&mut home), 0).unwrap(), Applied::Synced { more: false }, "asked once");

        let fresh = Store::open(d.0.join("fresh.db").to_string_lossy().into()).unwrap();
        assert_eq!(sync_with(&fresh, &mut home), Applied::Synced { more: false }, "it never held them");
    }

    #[test]
    fn a_first_request_after_signing_in_sends_no_events() {
        let d = Dir::new();
        let phone = d.phone();
        let (mut home, mut other) = (d.server("home"), d.server("other"));
        sync_with(&phone, &mut home);
        phone.run("log".into(), r#"{"kind": "location", "id": "home", "payload": {"name": "Home"}}"#.into()).unwrap();
        let first: Value = serde_json::from_str(&phone.sync_request(false).unwrap()).unwrap();
        assert_eq!(first["events"], json!([]));
        let answer = table::serve(&mut other, &first, table::BATCH).unwrap();
        assert_eq!(phone.sync_apply(answer.to_string(), 0).unwrap(), Applied::OtherStore);
        let answer = table::serve(&mut home, &first, table::BATCH).unwrap();
        assert_eq!(phone.sync_apply(answer.to_string(), 0).unwrap(), Applied::Synced { more: true }, "then it sends");
        sync_with(&phone, &mut home);
        assert_eq!(phone.unsent().unwrap(), 0);
    }

    #[test]
    fn a_server_started_over_from_a_phone_gets_everything_back() {
        let d = Dir::new();
        let phone = d.phone();
        let mut home = d.server("home");
        log_location(&mut home, "gym", "Gym");
        sync_with(&phone, &mut home);

        let args = json!({"kind": "location", "id": "gym"}).as_object().unwrap().clone();
        table::command_named("erase").unwrap().run(&mut home, &json!({"kind": "human", "id": "me"}), args).unwrap();
        let asks: Value = serde_json::from_str(&phone.sync_request(true).unwrap()).unwrap();
        let answer = table::serve(&mut home, &asks, table::BATCH).unwrap();
        assert_eq!(phone.sync_apply(answer.to_string(), 0).unwrap(), Applied::Erases { records: 1 }, "refused");

        let names = |leaving| serde_json::from_str::<Value>(&phone.start_over(leaving).unwrap()).unwrap();
        let ahead = table::unseen(&home, &names(None)).unwrap().expect("the erase isn't on the phone");
        let names = names(Some(ahead.to_string()));
        assert_eq!(table::unseen(&home, &names).unwrap(), None);
        let mut emptied = d.server("emptied");
        emptied.adopt(names["store_id"].as_str().unwrap(), names["store_key"].as_str().unwrap()).unwrap();
        let asks: Value = serde_json::from_str(&phone.sync_request(false).unwrap()).unwrap();
        let answer = table::serve(&mut emptied, &asks, table::BATCH).unwrap();
        assert_eq!(phone.sync_apply(answer.to_string(), 0).unwrap(), Applied::Reset);
        assert_eq!(sync_with(&phone, &mut emptied), Applied::Synced { more: false });
        assert_eq!(emptied.records("location").unwrap().len(), 1);
    }

    #[test]
    fn a_store_that_never_synced_sends_none_of_its_own_events() {
        let d = Dir::new();
        let phone = d.phone();
        phone.run("log".into(), r#"{"kind": "location", "id": "home", "payload": {"name": "Home"}}"#.into()).unwrap();
        let Err(Failure::Refused { code, .. }) = phone.sync_request(true) else { panic!("asked with its own events") };
        assert_eq!(code, "conflict");
    }

    #[test]
    fn a_phone_whose_server_lost_its_store_brings_it_back_through_an_export() {
        let d = Dir::new();
        let phone = d.phone();
        let mut home = d.server("home");
        log_location(&mut home, "gym", "Gym");
        sync_with(&phone, &mut home);
        phone.run("log".into(), r#"{"kind": "location", "id": "home", "payload": {"name": "Home"}}"#.into()).unwrap();
        let mut new = d.server("new");
        log_location(&mut new, "park", "Park");

        assert_eq!(sync_with(&phone, &mut new), Applied::OtherStore);
        assert_eq!(phone.lock().records("location").unwrap().len(), 2, "the phone keeps everything");
        let held = phone.lock().events(0).unwrap().len() as u64;
        assert_eq!(phone.unsent().unwrap(), held);
        let export = phone.export().unwrap();
        assert_eq!(new.import(export.lines()).unwrap()["events"], json!({"accepted": held}));

        let again = Store::open(d.0.join("again.db").to_string_lossy().into()).unwrap();
        assert_eq!(sync_with(&again, &mut new), Applied::Synced { more: false });
        assert_eq!(again.lock().records("location").unwrap().len(), 3);
    }

    #[test]
    fn health_samples_are_taken_in() {
        let d = Dir::new();
        let s = d.phone();
        let sample = json!([{"source": "apple_health", "source_id": "a1", "type": "HKQuantityTypeIdentifierBodyMass",
            "start": "2026-03-01T07:00:00Z", "end": "2026-03-01T07:00:00Z", "value": 80.5, "unit": "kg"}]);
        let out: Value = serde_json::from_str(&s.ingest(sample.to_string(), "[]".into()).unwrap()).unwrap();
        assert_eq!(out["events"].as_array().unwrap().len(), 1, "{out}");
        assert_eq!(s.generation(), 1);
        assert!(s.ingest("{}".into(), "[]".into()).is_err());
        assert!(s.ingest("[]".into(), "{}".into()).is_err());
    }
}
