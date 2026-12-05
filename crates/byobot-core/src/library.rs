//! The activity library that ships with byobot: one payload per activity, named by its id.

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use serde_json::{Map, Value};

use crate::canonical::jcs;
use crate::ids::sha256_hex;

const FILES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/library.rs"));

/// The muscle, load type, equipment and movement type names library activities use.
pub(crate) const VOCABULARY: &str = include_str!("../../../library/vocabulary.json");

pub struct Library {
    by_id: BTreeMap<String, Value>,
    fingerprint: String,
}

impl Library {
    pub fn shipped() -> Arc<Library> {
        static SHIPPED: OnceLock<Arc<Library>> = OnceLock::new();
        SHIPPED
            .get_or_init(|| {
                let activities = FILES.iter().map(|(id, text)| {
                    let mut a = Map::from_iter([("id".to_string(), Value::from(*id))]);
                    a.extend(
                        serde_json::from_str::<Map<String, Value>>(text).expect("a library file is a JSON object"),
                    );
                    a
                });
                Arc::new(Library::new(activities.collect()))
            })
            .clone()
    }

    /// From each activity's payload with its id.
    pub fn new(mut activities: Vec<Map<String, Value>>) -> Library {
        activities.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
        let all = Value::from(activities.iter().cloned().map(Value::Object).collect::<Vec<_>>());
        let fingerprint = sha256_hex(&jcs(&all).expect("the library's numbers are doubles"));
        let by_id = activities.into_iter().map(|mut a| {
            let id = a.remove("id").and_then(|id| id.as_str().map(String::from)).unwrap_or_default();
            (id, Value::Object(a))
        });
        Library { by_id: by_id.collect(), fingerprint }
    }

    /// Every activity's payload, by id.
    pub fn by_id(&self) -> &BTreeMap<String, Value> {
        &self.by_id
    }

    /// Changes whenever any activity changes.
    pub(crate) fn fingerprint(&self) -> &str {
        &self.fingerprint
    }
}
