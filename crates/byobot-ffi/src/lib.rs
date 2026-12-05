//! The core for Swift: open a store, run a command from the core's table and take in Apple Health samples, in JSON.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use byobot_core::error::Error;
use byobot_core::{sources, store, table};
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

    fn open() -> (Arc<Store>, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("byobot-ffi-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{}.db", std::thread::current().name().unwrap_or("t").replace("::", "-")));
        let _ = std::fs::remove_file(&path);
        (Store::open(path.to_string_lossy().into()).unwrap(), path)
    }

    #[test]
    fn a_write_moves_the_generation_and_a_read_does_not() {
        let (s, _) = open();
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
        let (s, _) = open();
        let Err(Failure::Refused { code, .. }) = s.run("list".into(), r#"{"kind": "nothing"}"#.into()) else {
            panic!("listed nothing")
        };
        assert_eq!(code, "invalid");
        assert!(s.run("nothing".into(), "{}".into()).is_err());
        assert!(s.run("list".into(), "[]".into()).is_err());
    }

    #[test]
    fn health_samples_are_taken_in() {
        let (s, _) = open();
        let sample = json!([{"source": "apple_health", "source_id": "a1", "type": "HKQuantityTypeIdentifierBodyMass",
            "start": "2026-03-01T07:00:00Z", "end": "2026-03-01T07:00:00Z", "value": 80.5, "unit": "kg"}]);
        let out: Value = serde_json::from_str(&s.ingest(sample.to_string(), "[]".into()).unwrap()).unwrap();
        assert_eq!(out["events"].as_array().unwrap().len(), 1, "{out}");
        assert_eq!(s.generation(), 1);
    }
}
