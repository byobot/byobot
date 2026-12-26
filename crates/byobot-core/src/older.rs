//! Records written at an earlier kind version, read as today's.

use std::collections::BTreeSet;

use serde_json::{Value, json};

use crate::library::equipment;

/// The event with its payload as its kind's version now has it.
pub(crate) fn as_now(mut event: Value) -> Value {
    let version = event["kind_version"].as_u64().unwrap_or_default();
    if event["record"]["kind"] == "location" && version < 3 {
        location(&mut event["payload"]);
    }
    event
}

/// Before version 3 a location's `equipment` only added to what its exercises needed, so it isn't all it has. It has
/// everything but what it `lacks`.
fn location(payload: &mut Value) {
    let Some(fields) = payload.as_object_mut() else { return };
    fields.remove("equipment");
    if let Some(lacks) = fields.remove("lacks") {
        let lacks: BTreeSet<&str> = lacks.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let have: BTreeSet<&String> = equipment().iter().filter(|e| !lacks.contains(e.as_str())).collect();
        fields.insert("equipment".into(), json!(have));
    }
}
