//! `cargo xtask whoop-snapshot <openapi.json>`: the parts of WHOOP's API that byobot reads, as the response schemas
//! imports are checked against. Enums become plain types and optional fields may be null, so a new sport or score
//! state doesn't break imports; a renamed or retyped field does.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use crate::Output;

pub const PATH: &str = "crates/byobot/src/whoop.schema.json";
const RESPONSES: [&str; 4] =
    ["RecoveryCollection", "PaginatedSleepResponse", "PaginatedCycleResponse", "WorkoutCollection"];
const DROP: [&str; 7] = ["title", "description", "example", "examples", "default", "format", "externalDocs"];

fn nullable(schema: Value) -> Value {
    match schema.get("type") {
        Some(Value::String(t)) if schema.get("$ref").is_none() => {
            let Some(mut s) = schema.as_object().cloned() else { return schema };
            s.insert("type".into(), json!([t, "null"]));
            Value::Object(s)
        }
        _ => json!({"anyOf": [schema, {"type": "null"}]}),
    }
}

fn clean(node: &Value, needed: &mut BTreeSet<String>) -> Result<Value, String> {
    let object = match node {
        Value::Array(items) => {
            return Ok(Value::Array(items.iter().map(|n| clean(n, needed)).collect::<Result<Vec<_>, _>>()?));
        }
        Value::Object(o) => o,
        other => return Ok(other.clone()),
    };
    if let Some(r) = object.get("$ref") {
        let name = r.as_str().and_then(|s| s.rsplit('/').next()).ok_or_else(|| format!("a $ref isn't a path: {r}"))?;
        needed.insert(name.into());
        return Ok(json!({"$ref": r}));
    }
    let required: BTreeSet<&str> =
        object.get("required").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    let mut out: Map<String, Value> = object
        .iter()
        .filter(|(k, _)| !DROP.contains(&k.as_str()))
        .map(|(k, v)| -> Result<(String, Value), String> {
            match (k.as_str(), v) {
                // Field names, not keywords: keep every one and clean its schema.
                ("properties", Value::Object(fields)) => {
                    let fields = fields
                        .iter()
                        .map(|(name, field)| {
                            let field = clean(field, needed)?;
                            Ok((name.clone(), if required.contains(name.as_str()) { field } else { nullable(field) }))
                        })
                        .collect::<Result<Map<_, _>, String>>()?;
                    Ok((k.clone(), Value::Object(fields)))
                }
                _ => Ok((k.clone(), clean(v, needed)?)),
            }
        })
        .collect::<Result<_, String>>()?;
    if let Some(Value::Array(values)) = out.shift_remove("enum") {
        let kind =
            if values.iter().all(Value::is_string) { json!("string") } else { json!(["string", "number", "integer"]) };
        out.entry("type").or_insert(kind);
    }
    Ok(Value::Object(out))
}

pub fn snapshot(doc: &Value) -> Result<Output, String> {
    let source = &doc["components"]["schemas"];
    let mut schemas = BTreeMap::new();
    let mut queue: Vec<String> = RESPONSES.iter().map(|s| s.to_string()).collect();
    while let Some(name) = queue.pop() {
        if schemas.contains_key(&name) {
            continue;
        }
        let mut needed = BTreeSet::new();
        schemas.insert(name.clone(), clean(&source[&name], &mut needed)?);
        queue.extend(needed.into_iter().filter(|n| !schemas.contains_key(n)));
    }
    let schemas: Map<String, Value> = schemas.into_iter().collect();
    let out = json!({"x-whoop-api-version": doc["info"]["version"], "components": {"schemas": schemas}});
    Ok(Output::text(PATH, serde_json::to_string_pretty(&out).map_err(|e| e.to_string())? + "\n"))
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
        let out: serde_json::Value = serde_json::from_slice(&super::snapshot(&doc).unwrap().bytes).unwrap();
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

    #[test]
    fn fields_named_like_schema_keywords_are_kept() {
        let doc = json!({"info": {"version": "2.0.0"}, "components": {"schemas": {
            "RecoveryCollection": {"type": "object", "required": ["records"],
                "properties": {"records": {"type": "array", "items": {"type": "string"}},
                    "description": {"type": "string"}, "format": {"type": "string"}, "enum": {"type": "string"}}},
            "PaginatedSleepResponse": {"type": "object"}, "PaginatedCycleResponse": {"type": "object"},
            "WorkoutCollection": {"type": "object"}}}});
        let out: serde_json::Value = serde_json::from_slice(&super::snapshot(&doc).unwrap().bytes).unwrap();
        let fields = out["components"]["schemas"]["RecoveryCollection"]["properties"].as_object().unwrap();
        assert_eq!(fields.keys().collect::<Vec<_>>(), ["records", "description", "format", "enum"]);
        assert_eq!(fields["enum"], json!({"type": ["string", "null"]}));
    }
}
