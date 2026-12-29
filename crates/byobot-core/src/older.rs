//! Records written at an earlier kind version, read as today's.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use crate::library::{Library, equipment};

/// The event with its payload as its kind's version now has it.
pub(crate) fn as_now(mut event: Value) -> Value {
    let version = event["kind_version"].as_u64().unwrap_or_default();
    match event["record"]["kind"].as_str() {
        Some("location") if version < 3 => location(&mut event["payload"]),
        Some("plan") if version < 2 => plan(&mut event["payload"]),
        _ => {}
    }
    event
}

/// A plan's dates went with version 2: the `followed_plans` setting has them.
fn plan(payload: &mut Value) {
    for date in ["starts_on", "ends_on"] {
        payload.as_object_mut().and_then(|p| p.shift_remove(date));
    }
}

/// Load types that stood for every machine of their kind before each machine had its own name.
const MACHINES: [&str; 2] = ["machine", "plate_loaded_machine"];

/// Before version 3 a location's `equipment` only added to what its exercises needed, so it isn't all it has. It has
/// everything but what it `lacks`, and what `equipment` names that the vocabulary doesn't.
fn location(payload: &mut Value) {
    let Some(fields) = payload.as_object_mut() else { return };
    let mut names = |field| {
        let list = fields.remove(field).unwrap_or_default();
        list.as_array().into_iter().flatten().filter_map(|n| n.as_str().map(String::from)).collect::<BTreeSet<_>>()
    };
    let (own, lacks) = (names("equipment"), names("lacks"));
    let own: BTreeSet<String> =
        own.into_iter().filter(|n| !equipment().contains(n) && !MACHINES.contains(&n.as_str())).collect();
    if own.is_empty() && lacks.is_empty() {
        return;
    }
    let gone = machines(&lacks);
    let known = equipment().iter().filter(|e| !lacks.contains(*e) && !gone.contains(*e));
    let have: BTreeSet<&String> = known.chain(&own).collect();
    fields.insert("equipment".into(), json!(have));
}

/// The machines a location without `lacks` can't have: each is only used by exercises of a kind it lacks. A Smith machine
/// had its own name already.
fn machines(lacks: &BTreeSet<String>) -> BTreeSet<String> {
    let mut only: BTreeMap<String, bool> = BTreeMap::new();
    for activity in Library::shipped().iter().flat_map(|l| l.by_id().values()) {
        let lacked = activity["load_type"].as_str().is_some_and(|l| MACHINES.contains(&l) && lacks.contains(l));
        for item in activity["equipment"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            *only.entry(item.into()).or_insert(true) &= lacked;
        }
    }
    only.into_iter().filter(|(item, lacked)| *lacked && item != "smith_machine").map(|(item, _)| item).collect()
}
