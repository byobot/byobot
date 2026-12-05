//! The core for Swift: open a store, run a command from the core's table, take in Apple Health samples and step
//! sync, in JSON.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use byobot_core::error::Error;
use byobot_core::{sources, store, sync, table};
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
    /// The phone now holds the server's store, with every event it held; sync again.
    Joined,
}

#[derive(uniffi::Object)]
pub struct Store {
    store: Mutex<store::Store>,
    generation: AtomicU64,
}

#[uniffi::export]
impl Store {
    /// Open the store at `path`, making it if there is none. A new byobot may rebuild it here, so call it off the
    /// main thread.
    #[uniffi::constructor]
    pub fn open(path: String) -> Result<Arc<Store>, Failure> {
        let store = store::Store::open(path.as_ref(), store::Options::default())?;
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
        let events =
            sources::ingest_samples(&mut self.lock(), &list("samples", &samples)?, &list("deleted", &deleted)?)?;
        if !events.is_empty() {
            self.generation.fetch_add(1, Ordering::SeqCst);
        }
        Ok(json!({"events": events}).to_string())
    }

    /// The next request to send the server.
    pub fn sync_request(&self) -> Result<String, Failure> {
        Ok(sync::request(&self.lock(), sync::BATCH)?.to_string())
    }

    /// Apply the server's answer to the last request.
    pub fn sync_apply(&self, answer: String) -> Result<Applied, Failure> {
        let answer = parsed("answer", &answer)?;
        let mut store = self.lock();
        let before = store.head()?;
        let applied = sync::apply(&mut store, &answer)?;
        if store.head()? != before {
            self.generation.fetch_add(1, Ordering::SeqCst);
        }
        Ok(match applied {
            sync::Applied::Synced { more } => Applied::Synced { more },
            sync::Applied::Reset => Applied::Reset,
            sync::Applied::Joined => Applied::Joined,
        })
    }

    /// The whole logbook as `byobot export` writes it, for `byobot import logbook`. It holds the store's key.
    pub fn export(&self) -> Result<String, Failure> {
        Ok(self.lock().export()?.concat())
    }

    /// Goes up with every write, so a reader can tell when anything changed.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }
}

impl Store {
    fn lock(&self) -> MutexGuard<'_, store::Store> {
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

        fn server(&self, name: &str) -> store::Store {
            store::Store::open(&self.0.join(format!("{name}.db")), store::Options::default()).unwrap()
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
        let (s, path) = open();
        let panicked =
            std::panic::catch_unwind(|| s.lock().snapshot(|_| -> byobot_core::error::Result<()> { panic!() }));
        assert!(panicked.is_err());
        s.run("log".into(), r#"{"kind": "location", "id": "home", "payload": {"name": "Home"}}"#.into()).unwrap();
        drop(s);
        let again = Store::open(path.to_string_lossy().into()).unwrap();
        assert_eq!(again.lock().records("location").unwrap().len(), 1);
    }

    /// A server in the same process: exchanges until the phone has nothing more, returning the last outcome.
    fn sync_with(phone: &Store, server: &mut store::Store) -> Applied {
        loop {
            let request: Value = serde_json::from_str(&phone.sync_request().unwrap()).unwrap();
            let answer = sync::serve(server, &request, sync::BATCH).unwrap();
            match phone.sync_apply(answer.to_string()).unwrap() {
                Applied::Synced { more: true } | Applied::Reset | Applied::Joined => continue,
                done => return done,
            }
        }
    }

    #[test]
    fn a_phone_joins_a_server_and_both_end_with_every_event() {
        let d = Dir::new();
        let phone = d.phone();
        let mut home = d.server("home");
        let gym = json!({"kind": "location", "id": "gym", "payload": {"name": "Gym"}});
        table::command_named("log")
            .unwrap()
            .run(&mut home, &json!({"kind": "human", "id": "me"}), gym.as_object().unwrap().clone())
            .unwrap();

        assert_eq!(sync_with(&phone, &mut home), Applied::Synced { more: false });
        assert_eq!(phone.generation(), 1, "what it pulled");
        let home_spot = r#"{"kind": "location", "id": "home", "payload": {"name": "Home"}}"#;
        phone.run("log".into(), home_spot.into()).unwrap();
        assert_eq!(sync_with(&phone, &mut home), Applied::Synced { more: false });
        assert_eq!(phone.generation(), 2, "nothing new came back");

        let listed = table::command_named("list")
            .unwrap()
            .run(
                &mut home,
                &json!({"kind": "human", "id": "me"}),
                json!({"kind": "location"}).as_object().unwrap().clone(),
            )
            .unwrap();
        let mut names: Vec<_> = listed["items"].as_array().unwrap().iter().map(|l| l["name"].clone()).collect();
        names.sort_by_key(|n| n.to_string());
        assert_eq!(names, [json!("Gym"), json!("Home")]);
        let mut other = d.server("other");
        assert_eq!(sync_with(&phone, &mut other), Applied::Synced { more: false });
        assert_eq!(phone.lock().store_id(), other.store_id());
    }

    #[test]
    fn a_phone_with_its_own_events_brings_them_to_a_server_with_its_own() {
        let d = Dir::new();
        let phone = d.phone();
        phone.run("log".into(), r#"{"kind": "location", "id": "home", "payload": {"name": "Home"}}"#.into()).unwrap();
        let mut home = d.server("home");
        let me = json!({"kind": "human", "id": "me"});
        let gym = json!({"kind": "location", "id": "gym", "payload": {"name": "Gym"}});
        table::command_named("log").unwrap().run(&mut home, &me, gym.as_object().unwrap().clone()).unwrap();
        assert_eq!(sync_with(&phone, &mut home), Applied::Synced { more: false });
        assert_eq!(phone.lock().store_id(), home.store_id());
        assert_eq!(home.records("location").unwrap().len(), 2);
        assert_eq!(phone.lock().records("location").unwrap().len(), 2);
        assert!(phone.sync_apply("{}".into()).is_err(), "not an answer");

        let generation = phone.generation();
        let reset = json!({"sync": 1, "status": "reset", "store_id": home.store_id()});
        assert_eq!(phone.sync_apply(reset.to_string()).unwrap(), Applied::Reset);
        let request: Value = serde_json::from_str(&phone.sync_request().unwrap()).unwrap();
        assert_eq!((&request["pulled"], request.get("head")), (&json!(0), None));
        assert_eq!(phone.generation(), generation);
    }

    #[test]
    fn a_phone_whose_export_was_imported_joins_without_doubling_anything() {
        let (phone, _) = open();
        phone.run("log".into(), r#"{"kind": "location", "id": "home", "payload": {"name": "Home"}}"#.into()).unwrap();
        phone
            .run("edit".into(), r#"{"kind": "location", "id": "home", "patch": {"name": "Home gym"}}"#.into())
            .unwrap();
        let weight = json!([{"source": "apple_health", "source_id": "a1", "type": "HKQuantityTypeIdentifierBodyMass",
            "start": "2026-03-01T07:00:00Z", "end": "2026-03-01T07:00:00Z", "value": 80.5, "unit": "kg"}]);
        phone.ingest(weight.to_string(), "[]".into()).unwrap();
        let mut home = server("export-home");
        let me = json!({"kind": "human", "id": "me"});
        let gym = json!({"kind": "location", "id": "gym", "payload": {"name": "Gym"}});
        table::command_named("log").unwrap().run(&mut home, &me, gym.as_object().unwrap().clone()).unwrap();

        let export = phone.export().unwrap();
        assert_eq!(home.import(export.lines()).unwrap()["events"], json!({"accepted": 3}));
        let held = home.events(0).unwrap().len();
        assert_eq!(sync_with(&phone, &mut home), Applied::Synced { more: false });
        assert_eq!(home.events(0).unwrap().len(), held, "the phone's events were the import's");
        assert_eq!(phone.lock().events(0).unwrap().len(), held);
        assert_eq!(home.records("source_record").unwrap().len(), 1);
        assert_eq!(phone.lock().current("location", "home").unwrap().unwrap()["payload"]["name"], "Home gym");
    }

    #[test]
    fn an_export_is_what_import_logbook_reads() {
        let d = Dir::new();
        let phone = d.phone();
        phone.run("log".into(), r#"{"kind": "location", "id": "home", "payload": {"name": "Home"}}"#.into()).unwrap();
        let mut laptop = d.server("laptop");
        laptop.import(phone.export().unwrap().lines()).unwrap();
        assert_eq!(laptop.records("location").unwrap(), phone.lock().records("location").unwrap());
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
