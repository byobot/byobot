//! `cargo xtask whoop-snapshot <openapi.json>`: the parts of WHOOP's API that byobot reads, as the response schemas
//! imports are checked against. Enums become plain types and optional fields may be null, so a new sport or score
//! state doesn't break imports; a renamed or retyped field does.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use crate::Output;

pub const PATH: &str = "python/src/byobot/whoop.schema.json";
const RESPONSES: [&str; 4] =
    ["RecoveryCollection", "PaginatedSleepResponse", "PaginatedCycleResponse", "WorkoutCollection"];
const DROP: [&str; 7] = ["title", "description", "example", "examples", "default", "format", "externalDocs"];

fn nullable(schema: Value) -> Value {
    match schema.get("type") {
        Some(Value::String(t)) if schema.get("$ref").is_none() => {
            let mut s = schema.as_object().unwrap().clone();
            s.insert("type".into(), json!([t, "null"]));
            Value::Object(s)
        }
        _ => json!({"anyOf": [schema, {"type": "null"}]}),
    }
}

fn clean(node: &Value, needed: &mut BTreeSet<String>) -> Value {
    let object = match node {
        Value::Array(items) => return Value::Array(items.iter().map(|n| clean(n, needed)).collect()),
        Value::Object(o) => o,
        other => return other.clone(),
    };
    if let Some(r) = object.get("$ref") {
        needed.insert(r.as_str().unwrap().rsplit('/').next().unwrap().into());
        return json!({"$ref": r});
    }
    let mut out: Map<String, Value> = object
        .iter()
        .filter(|(k, _)| !DROP.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), clean(v, needed)))
        .collect();
    if let Some(Value::Array(values)) = out.shift_remove("enum") {
        let kind =
            if values.iter().all(Value::is_string) { json!("string") } else { json!(["string", "number", "integer"]) };
        out.entry("type").or_insert(kind);
    }
    if let Some(Value::Object(properties)) = out.get("properties") {
        let required: BTreeSet<&str> =
            out.get("required").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
        let properties = properties
            .iter()
            .map(|(k, v)| (k.clone(), if required.contains(k.as_str()) { v.clone() } else { nullable(v.clone()) }))
            .collect();
        out.insert("properties".into(), Value::Object(properties));
    }
    Value::Object(out)
}

pub fn snapshot(doc: &Value) -> Output {
    let source = &doc["components"]["schemas"];
    let mut schemas = BTreeMap::new();
    let mut queue: Vec<String> = RESPONSES.iter().map(|s| s.to_string()).collect();
    while let Some(name) = queue.pop() {
        if schemas.contains_key(&name) {
            continue;
        }
        let mut needed = BTreeSet::new();
        schemas.insert(name.clone(), clean(&source[&name], &mut needed));
        queue.extend(needed.into_iter().filter(|n| !schemas.contains_key(n)));
    }
    let schemas: Map<String, Value> = schemas.into_iter().collect();
    let out = json!({"x-whoop-api-version": doc["info"]["version"], "components": {"schemas": schemas}});
    Output::text(PATH, serde_json::to_string_pretty(&out).unwrap() + "\n")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn optional_fields_may_be_null_and_enums_are_plain_types() {
        let doc = json!({"info": {"version": "2.0.0"}, "components": {"schemas": {
            "RecoveryCollection": {"type": "object", "required": ["records"], "description": "x",
                "properties": {"records": {"type": "array", "items": {"$ref": "#/components/schemas/Recovery"}},
                    "next_token": {"type": "string", "example": "a"}}},
            "Recovery": {"type": "object", "properties": {"state": {"enum": ["SCORED", "PENDING"]},
                "score": {"$ref": "#/components/schemas/Score", "description": "y"}}},
            "Score": {"type": "object", "properties": {"kind": {"enum": [1, "a"]}}},
            "PaginatedSleepResponse": {"type": "object"}, "PaginatedCycleResponse": {"type": "object"},
            "WorkoutCollection": {"type": "object"}, "Unused": {"type": "object"}}}});
        let out: serde_json::Value = serde_json::from_slice(&super::snapshot(&doc).bytes).unwrap();
        let schemas = &out["components"]["schemas"];
        assert_eq!(out["x-whoop-api-version"], "2.0.0");
        assert_eq!(
            schemas.as_object().unwrap().keys().collect::<Vec<_>>(),
            [
                "PaginatedCycleResponse",
                "PaginatedSleepResponse",
                "Recovery",
                "RecoveryCollection",
                "Score",
                "WorkoutCollection"
            ]
        );
        assert_eq!(schemas["RecoveryCollection"]["properties"]["next_token"], json!({"type": ["string", "null"]}));
        assert_eq!(
            schemas["RecoveryCollection"]["properties"]["records"]["items"],
            json!({"$ref": "#/components/schemas/Recovery"})
        );
        assert_eq!(schemas["Recovery"]["properties"]["state"], json!({"type": ["string", "null"]}));
        assert_eq!(
            schemas["Recovery"]["properties"]["score"],
            json!({"anyOf": [{"$ref": "#/components/schemas/Score"}, {"type": "null"}]})
        );
        assert_eq!(
            schemas["Score"]["properties"]["kind"]["anyOf"][0],
            json!({"type": ["string", "number", "integer"]})
        );
    }
}
