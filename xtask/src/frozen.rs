//! Frozen versions: stores are kept, so what they hold changes only with the version that guards it. Each surface
//! is read at the merge base and in the working tree, without the words that only explain it, and one that changed
//! needs its version raised.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value, json};

const EVENT: &str = "event.schema.json";
const SYNC_SCHEMA: &str = "sync.schema.json";
const REGISTRY: &str = "registry.json";
const SCHEMAS: [&str; 4] = [EVENT, "records.schema.json", "common.schema.json", SYNC_SCHEMA];
const CONTRACT: &str = "crates/byobot-core/src/contract.rs";
const STORE: &str = "crates/byobot-core/src/store.rs";
const SYNC: &str = "crates/byobot-core/src/sync/mod.rs";

/// Keys that only explain a schema or name its file.
const NOTES: [&str; 6] = ["description", "title", "$comment", "examples", "$id", "$schema"];

/// What a version guards, as one repository holds it: the version's name, its value, and the guarded shape.
type Surfaces = BTreeMap<String, (String, i64, Value)>;

/// Why the working tree changes a frozen surface since `base` without raising its version.
pub fn check(repo: &Path, base: &str) -> Result<Vec<String>, String> {
    let fork = crate::rules::git(repo, &["merge-base", base, "HEAD"])?;
    let fork = fork.trim();
    let then = |path: &str| {
        let out = Command::new("git").args(["show", &format!("{fork}:{path}")]).current_dir(repo).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let now = |path: &str| std::fs::read_to_string(repo.join(path)).ok();
    let Some(before) = surfaces(&then)? else { return Ok(vec![]) };
    let after = surfaces(&now)?.ok_or("the working tree has no schema/v1")?;
    Ok(compare(&before, &after))
}

fn compare(before: &Surfaces, after: &Surfaces) -> Vec<String> {
    let mut found = vec![];
    for (what, (marker, was, shape)) in before {
        let Some((_, is, new_shape)) = after.get(what) else {
            found.push(format!("{what} went missing; stores hold it, so it stays"));
            continue;
        };
        if is < was {
            found.push(format!("{marker} went down from {was} to {is}"));
        } else if is == was && new_shape != shape {
            found.push(format!(
                "{what} changed, and {marker} is still {was}; stores hold it, so ask first and raise {marker} \
                 (see AGENTS.md), or undo the change"
            ));
        }
    }
    found
}

fn surfaces(read: &dyn Fn(&str) -> Option<String>) -> Result<Option<Surfaces>, String> {
    let Some(event) = read(&format!("schema/v1/{EVENT}")) else { return Ok(None) };
    let mut docs = BTreeMap::new();
    for name in SCHEMAS {
        let text = if name == EVENT { Some(event.clone()) } else { read(&format!("schema/v1/{name}")) };
        let text = text.ok_or(format!("no schema/v1/{name}"))?;
        docs.insert(name, serde_json::from_str::<Value>(&text).map_err(|e| format!("schema/v1/{name}: {e}"))?);
    }
    let registry: Value = serde_json::from_str(&read(&format!("schema/v1/{REGISTRY}")).ok_or("no registry.json")?)
        .map_err(|e| format!("schema/v1/{REGISTRY}: {e}"))?;
    let source = |path: &str| read(path).ok_or(format!("no {path}"));
    let mut out = Surfaces::new();

    let mut envelope = docs[EVENT].clone();
    let branches = envelope.get_mut("allOf").and_then(Value::as_array_mut).map(std::mem::take).unwrap_or_default();
    let (own, by_kind): (Vec<Value>, Vec<Value>) = branches.into_iter().partition(|b| kinds_named(b).is_empty());
    envelope["allOf"] = Value::Array(own);
    let envelope = json!([shape(&envelope, EVENT, &docs), bare(&registry["namespaces"])]);
    out.insert(
        "the event envelope".into(),
        ("SCHEMA_VERSION".into(), marker(&source(CONTRACT)?, "SCHEMA_VERSION")?, envelope),
    );

    for (kind, entry) in registry["kinds"].as_object().ok_or("registry.json has no kinds")? {
        let version = entry["version"].as_i64().ok_or(format!("registry.json: {kind} has no version"))?;
        let name = format!("{kind}'s version in registry.json");
        let mut mine: BTreeMap<String, Vec<Value>> = BTreeMap::from([(format!("the {kind} kind's events"), vec![])]);
        for branch in by_kind.iter().filter(|b| kinds_named(b).contains(kind)) {
            let what = match record_named(branch) {
                Some(id) => format!("the {kind} {id}"),
                None => format!("the {kind} kind's events"),
            };
            mine.entry(what).or_default().push(shape(branch, EVENT, &docs));
        }
        out.extend(mine.into_iter().map(|(what, shapes)| (what, (name.clone(), version, Value::Array(shapes)))));
    }

    let sync = shape(&docs[SYNC_SCHEMA], SYNC_SCHEMA, &docs);
    out.insert("the sync messages".into(), ("sync::VERSION".into(), marker(&source(SYNC)?, "VERSION")?, sync));

    let store = source(STORE)?;
    let tables = json!(kept_tables(&store)?);
    out.insert("the store's kept tables".into(), ("STORE_VERSION".into(), marker(&store, "STORE_VERSION")?, tables));
    Ok(Some(out))
}

/// The kinds an `allOf` branch of the envelope applies to, by its condition on `record.kind`.
fn kinds_named(branch: &Value) -> Vec<String> {
    let kind = &branch["if"]["properties"]["record"]["properties"]["kind"];
    let one = kind["const"].as_str().map(String::from);
    let many = kind["enum"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from);
    one.into_iter().chain(many).collect()
}

/// The one record an `allOf` branch applies to, such as a setting: a replica that doesn't know the setting keeps it
/// unread, so a new one starts at its kind's version as a new kind starts at 1.
fn record_named(branch: &Value) -> Option<&str> {
    branch["if"]["properties"]["record"]["properties"]["id"]["const"].as_str()
}

/// `schema` with every `$ref` replaced by what it names, and without its notes.
fn shape(schema: &Value, file: &str, docs: &BTreeMap<&str, Value>) -> Value {
    bare(&resolve(schema, file, docs, &mut vec![]))
}

fn resolve(v: &Value, file: &str, docs: &BTreeMap<&str, Value>, seen: &mut Vec<String>) -> Value {
    match v {
        Value::Object(o) => {
            let mut out = Map::new();
            for (key, child) in o {
                let target = (key == "$ref").then(|| child.as_str()).flatten().and_then(|r| {
                    let (doc, pointer) = r.split_once('#')?;
                    let doc = if doc.is_empty() { file } else { doc };
                    let at = format!("{doc}#{pointer}");
                    let (name, schema) = docs.get_key_value(doc)?;
                    (!seen.contains(&at)).then(|| schema.pointer(pointer).map(|s| (*name, s, at))).flatten()
                });
                let value = match target {
                    Some((doc, schema, at)) => {
                        seen.push(at);
                        let inlined = resolve(schema, doc, docs, seen);
                        seen.pop();
                        inlined
                    }
                    None => resolve(child, file, docs, seen),
                };
                out.insert(key.clone(), value);
            }
            Value::Object(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| resolve(x, file, docs, seen)).collect()),
        other => other.clone(),
    }
}

/// `schema` without the keys that only explain it, and with its unordered lists sorted. A property named like a
/// note, such as a payload's `description`, stays.
fn bare(schema: &Value) -> Value {
    match schema {
        Value::Object(o) => {
            let mut out = Map::new();
            for (key, child) in o {
                let value = match key.as_str() {
                    "properties" | "$defs" | "patternProperties" if child.is_object() => Value::Object(
                        child.as_object().into_iter().flatten().map(|(k, v)| (k.clone(), bare(v))).collect(),
                    ),
                    "required" | "enum" => {
                        let mut items: Vec<Value> = child.as_array().cloned().unwrap_or_default();
                        items.sort_by_key(Value::to_string);
                        Value::Array(items)
                    }
                    k if NOTES.contains(&k) => continue,
                    _ => bare(child),
                };
                out.insert(key.clone(), value);
            }
            Value::Object(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(bare).collect()),
        other => other.clone(),
    }
}

fn marker(source: &str, name: &str) -> Result<i64, String> {
    let re = Regex::new(&format!(r"const {name}: \w+ = (\d+);")).map_err(|e| e.to_string())?;
    re.captures(source).and_then(|c| c[1].parse().ok()).ok_or(format!("no `const {name}` with a number in its file"))
}

fn statements_re() -> Result<&'static (Regex, Regex, Regex), String> {
    static RE: LazyLock<std::result::Result<(Regex, Regex, Regex), regex::Error>> = LazyLock::new(|| {
        Ok((
            Regex::new(r#"(?s)const DDL: &str = "(.*?)";"#)?,
            Regex::new(r#"const INDEX: \[&str; \d+\] = \[([^\]]*)\]"#)?,
            Regex::new(r"(?i)\b(?:TABLE(?:\s+IF\s+NOT\s+EXISTS)?|ON)\s+(\w+)")?,
        ))
    });
    RE.as_ref().map_err(|e| format!("the store patterns: {e}"))
}

/// The store's statements, one string each, but those of the tables it rebuilds on open (`INDEX`).
fn kept_tables(store: &str) -> Result<Vec<String>, String> {
    let (ddl, index, table) = statements_re()?;
    let ddl = ddl.captures(store).ok_or("store.rs has no `const DDL`")?;
    let index = index.captures(store).ok_or("store.rs has no `const INDEX`")?;
    let rebuilt: Vec<&str> = index[1].split(',').map(|t| t.trim().trim_matches('"')).collect();
    Ok(ddl[1]
        .split(';')
        .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| !s.is_empty())
        .filter(|s| table.captures(s).is_none_or(|c| !rebuilt.contains(&&c[1])))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [(&str, &str); 8] = [
        (
            "schema/v1/registry.json",
            r#"{"kinds": {"effort": {"version": 1}, "setting": {"version": 1}}, "namespaces": {"overlay": "a"}}"#,
        ),
        (
            "schema/v1/event.schema.json",
            r#"{"$id": "x", "properties": {"op": {"enum": ["put", "retract"]}, "payload": {"type": "object"}},
              "allOf": [{"if": {"properties": {"op": {"const": "put"}}}, "then": {"required": ["kind_version"]}},
                {"if": {"properties": {"kind_version": {"const": 1},
                  "record": {"properties": {"kind": {"const": "effort"}}}}},
                 "then": {"properties": {"payload": {"$ref": "records.schema.json#/$defs/effort"}}}},
                {"if": {"properties": {"record": {"properties": {"kind": {"const": "setting"}, "id": {"const": "zone"}}}}},
                 "then": {"properties": {"payload": {"type": "object"}}}}]}"#,
        ),
        (
            "schema/v1/records.schema.json",
            r#"{"$defs": {"effort": {"description": "One set.",
              "properties": {"reps": {"$ref": "common.schema.json#/$defs/count"},
                "description": {"type": "string"}}}}}"#,
        ),
        ("schema/v1/common.schema.json", r#"{"$defs": {"count": {"type": "integer", "minimum": 0}}}"#),
        ("schema/v1/sync.schema.json", r#"{"$defs": {"request": {"properties": {"sync": {"const": 1}}}}}"#),
        ("crates/byobot-core/src/contract.rs", "pub(crate) const SCHEMA_VERSION: u64 = 1;\n"),
        (
            "crates/byobot-core/src/store.rs",
            "pub const STORE_VERSION: i64 = 1;\npub(crate) const DDL: &str = \"\nCREATE TABLE IF NOT EXISTS events \
             (id TEXT);\nCREATE TABLE IF NOT EXISTS records (id TEXT);\nCREATE INDEX IF NOT EXISTS records_id ON \
             records (id);\n\";\nconst INDEX: [&str; 1] = [\"records\"];\n",
        ),
        ("crates/byobot-core/src/sync/mod.rs", "pub const VERSION: i64 = 1;\n"),
    ];

    #[test]
    fn a_change_to_what_stores_hold_raises_its_version() {
        let repo = std::env::temp_dir().join(format!("xtask-frozen-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&repo);
        for (path, text) in FILES {
            std::fs::create_dir_all(repo.join(path).parent().unwrap()).unwrap();
            std::fs::write(repo.join(path), text).unwrap();
        }
        let run = |args: &[&str]| crate::rules::git(&repo, args).unwrap();
        run(&["init", "-q", "-b", "main"]);
        run(&["add", "."]);
        run(&[
            "-c",
            "user.name=Example",
            "-c",
            "user.email=1+octo@users.noreply.github.com",
            "commit",
            "-q",
            "-m",
            "x",
        ]);
        let found = |edits: &[(&str, &str, &str)]| {
            run(&["checkout", "-q", "--", "."]);
            for (path, from, to) in edits {
                let text = std::fs::read_to_string(repo.join(path)).unwrap();
                assert!(text.contains(from), "{path} has no {from}");
                std::fs::write(repo.join(path), text.replacen(from, to, 1)).unwrap();
            }
            check(&repo, "main").unwrap()
        };
        let records = "schema/v1/records.schema.json";
        let registry = "schema/v1/registry.json";
        let event = "schema/v1/event.schema.json";
        let store = "crates/byobot-core/src/store.rs";
        let sync = "crates/byobot-core/src/sync/mod.rs";
        let raised = (registry, r#""effort": {"version": 1}"#, r#""effort": {"version": 2}"#);

        assert_eq!(found(&[]), Vec::<String>::new());
        assert_eq!(found(&[(records, "One set.", "One set, such as a squat."), (event, r#""x""#, r#""y""#)]), [""; 0]);
        let narrower = ("schema/v1/common.schema.json", r#""minimum": 0"#, r#""minimum": 1"#);
        let caught = found(&[narrower]);
        assert!(caught.len() == 1 && caught[0].starts_with("the effort kind's events changed"), "{caught:?}");
        assert_eq!(found(&[narrower, raised]), [""; 0]);
        let field = (records, r#""description": {"type": "string"}"#, r#""description": {"type": "integer"}"#);
        assert_eq!(found(&[field]).len(), 1, "a payload field named description is part of the payload");
        assert_eq!(
            found(&[(registry, r#""setting": {"version": 1}"#, r#""setting": {"version": 1}, "nap": {"version": 1}"#)]),
            [""; 0],
            "a new kind starts at its own version 1"
        );
        let setting = |id: &str, ty: &str| {
            format!(
                r#"{{"if": {{"properties": {{"record": {{"properties": {{"kind": {{"const": "setting"}}, "id": {{"const": "{id}"}}}}}}}}}},
                 "then": {{"properties": {{"payload": {{"type": "{ty}"}}}}}}}}"#
            )
        };
        let (held, new) = (setting("zone", "object"), setting("nap", "object"));
        assert_eq!(found(&[(event, &held, &format!("{held}, {new}"))]), [""; 0], "a new setting starts at version 1");
        let caught = found(&[(event, &held, &setting("zone", "string"))]);
        assert!(caught.len() == 1 && caught[0].starts_with("the setting zone changed"), "{caught:?}");
        let gone = found(&[(registry, r#", "setting": {"version": 1}"#, "")]);
        let missing = |what| format!("the setting {what} went missing; stores hold it, so it stays");
        assert_eq!(gone, [missing("kind's events"), missing("zone")]);
        let envelope = found(&[(event, r#"["put", "retract"]"#, r#"["put", "retract", "erase"]"#)]);
        assert!(envelope.len() == 1 && envelope[0].contains("SCHEMA_VERSION is still 1"), "{envelope:?}");
        let message = ("schema/v1/sync.schema.json", r#""const": 1"#, r#""const": 2"#);
        assert_eq!(found(&[message]).len(), 1);
        assert_eq!(found(&[message, (sync, "= 1;", "= 2;")]), [""; 0]);
        let column = found(&[(store, "events (id TEXT)", "events (id TEXT, at TEXT)")]);
        assert!(column.len() == 1 && column[0].contains("STORE_VERSION is still 1"), "{column:?}");
        assert_eq!(found(&[(store, "records (id TEXT)", "records (id TEXT, at TEXT)")]), [""; 0], "rebuilt on open");
        assert_eq!(
            found(&[(store, "STORE_VERSION: i64 = 1", "STORE_VERSION: i64 = 0")]),
            ["STORE_VERSION went down from 1 to 0"]
        );
        std::fs::remove_dir_all(&repo).unwrap();
    }

    #[test]
    fn the_working_tree_names_every_frozen_surface() {
        let repo = crate::root().unwrap();
        let read = |path: &str| std::fs::read_to_string(repo.join(path)).ok();
        let surfaces = surfaces(&read).unwrap().unwrap();
        let registry: Value =
            serde_json::from_str(&std::fs::read_to_string(repo.join("schema/v1/registry.json")).unwrap()).unwrap();
        for kind in registry["kinds"].as_object().unwrap().keys() {
            let (_, _, shape) = &surfaces[&format!("the {kind} kind's events")];
            assert!(shape.as_array().is_some_and(|b| !b.is_empty()), "{kind} has no branch in event.schema.json");
            assert!(!shape.to_string().contains("\"$ref\":\""), "{kind} has a $ref left unresolved");
        }
        let (_, _, tables) = &surfaces["the store's kept tables"];
        let tables = tables.to_string();
        assert!(tables.contains("EXISTS events") && !tables.contains("EXISTS records"), "{tables}");
        assert_eq!(compare(&surfaces, &surfaces), Vec::<String>::new());
    }
}
