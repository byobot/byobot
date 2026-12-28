//! The schema/v1 contract: validating events, the rules beyond the schemas, derived ids and outcomes.
//!
//! The rules also read payloads the schemas didn't check (an unknown kind, a newer kind version), so what they
//! can't read is `Unreadable` rather than a panic.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, OnceLock};

use jsonschema::{Registry, Validator};
use regex::Regex;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::canonical::{jcs, same};
use crate::ids::{derived, sha256_hex};
use crate::query::shown;
use crate::time::{self, Moment};

pub(crate) const SCHEMA_VERSION: u64 = 1;
pub const SLUG_KINDS: [&str; 3] = ["activity", "location", "setting"];
/// The most bytes an event may take as canonical JSON.
pub const MAX_EVENT_BYTES: usize = 1 << 20;
const PLACEHOLDER_ID: &str = "00000000-0000-7000-8000-000000000000";

/// The shipped schemas: common, records, event, registry, health and sync.
pub const SCHEMAS: [&str; 6] = [
    include_str!("../../../schema/v1/common.schema.json"),
    include_str!("../../../schema/v1/records.schema.json"),
    include_str!("../../../schema/v1/event.schema.json"),
    include_str!("../../../schema/v1/registry.schema.json"),
    include_str!("../../../schema/v1/health.schema.json"),
    include_str!("../../../schema/v1/sync.schema.json"),
];
const BASE: &str =
    concat!("https://raw.githubusercontent.com/byobot/byobot/v", env!("CARGO_PKG_VERSION"), "/schema/v1/");
pub const REGISTRY: &str = include_str!("../../../schema/v1/registry.json");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejected(pub String);

/// The payload can't be read: a key is missing, or a value has the wrong type or is out of range.
#[derive(Debug, PartialEq, Eq)]
pub struct Unreadable;

pub(crate) type Read<T> = Result<T, Unreadable>;

impl From<crate::canonical::BadNumber> for Unreadable {
    fn from(_: crate::canonical::BadNumber) -> Self {
        Unreadable
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ValueType {
    Quantity,
    Integer,
    Number,
    Text,
    Category,
}

#[derive(Debug)]
struct Code {
    value: ValueType,
    units: Vec<(String, Option<f64>)>,
    values: Vec<String>,
    pattern: Option<Regex>,
    minimum: Option<f64>,
    maximum: Option<f64>,
    exclusive_minimum: Option<f64>,
    on: Vec<String>,
}

/// The schemas and registry one install knows. The registry may be newer than the shipped one, and the event
/// schemas may carry a newer install's changes (see `with_schemas`).
pub struct Contract {
    registry: Value,
    kinds: BTreeMap<String, u64>,
    namespaces: BTreeMap<String, Uuid>,
    codes: BTreeMap<String, Code>,
    events: Option<[Validator; 2]>, // now and later, when not the shipped schemas
}

impl Contract {
    pub fn shipped() -> Result<Arc<Contract>, String> {
        static SHIPPED: OnceLock<Result<Arc<Contract>, String>> = OnceLock::new();
        SHIPPED
            .get_or_init(|| {
                let registry = serde_json::from_str(REGISTRY).map_err(|e| e.to_string())?;
                Ok(Arc::new(Contract::new(registry)?))
            })
            .clone()
    }

    /// A contract for `registry`, which must be a valid registry.json.
    pub fn new(registry: Value) -> Result<Contract, String> {
        if let Some(error) = validator("registry.schema.json")?.iter_errors(&registry).next() {
            return Err(format!("{}: {error}", place(&error, "registry")));
        }
        let mut kinds = BTreeMap::new();
        for (k, v) in registry["kinds"].as_object().ok_or("registry kinds is an object")? {
            let version = v["version"].as_u64().ok_or_else(|| format!("kind {k} has no version"))?;
            kinds.insert(k.clone(), version);
        }
        let mut namespaces = BTreeMap::new();
        for (k, v) in registry["namespaces"].as_object().ok_or("registry namespaces is an object")? {
            let text = v.as_str().ok_or_else(|| format!("namespace {k} is a string"))?;
            namespaces.insert(k.clone(), Uuid::parse_str(text).map_err(|e| format!("namespace {k}: {e}"))?);
        }
        let mut codes = BTreeMap::new();
        for (name, spec) in registry["codes"].as_object().ok_or("registry codes is an object")? {
            codes.insert(name.clone(), Code::new(spec)?);
        }
        Ok(Contract { registry, kinds, namespaces, codes, events: None })
    }

    /// A contract for `registry` whose events are checked against `schemas` in place of the shipped ones: this
    /// release's schemas, each under its own `$id`, changed as a newer install's would be.
    pub fn with_schemas(registry: Value, schemas: Vec<Value>) -> Result<Contract, String> {
        let prepared = prepare(schemas)?;
        let events = [build(&prepared, "event.schema.json")?, build(&prepared, "event.schema.json#/$defs/later")?];
        Ok(Contract { events: Some(events), ..Contract::new(registry)? })
    }

    pub(crate) fn registry(&self) -> &Value {
        &self.registry
    }

    pub fn version(&self, kind: &str) -> Option<u64> {
        self.kinds.get(kind).copied()
    }

    pub(crate) fn namespace(&self, name: &str) -> &Uuid {
        &self.namespaces[name]
    }

    pub fn derived(&self, namespace: &str, parts: &Value) -> Read<String> {
        Ok(derived(self.namespace(namespace), parts)?)
    }

    pub(crate) fn source_record_id(&self, source: &Value, source_type: &Value, source_id: &Value) -> Read<String> {
        self.derived("source_record", &json!([source, source_type, text(source_id)]))
    }

    /// Ok if the event keeps to the schemas and the rules.
    pub fn check(&self, event: &Value) -> Result<(), Rejected> {
        let later = later(event);
        let target = if later { "event.schema.json#/$defs/later" } else { "event.schema.json" };
        let validator = match &self.events {
            Some(own) => &own[usize::from(later)],
            None => validator(target).map_err(Rejected)?,
        };
        if let Some(error) = validator.iter_errors(event).next() {
            let value = shown(&error.instance().to_string());
            return Err(Rejected(format!("{}: {}", place(&error, "event"), error.masked_with(value))));
        }
        match jcs(event) {
            Err(e) => return Err(Rejected(e.to_string())),
            Ok(c) if c.len() > MAX_EVENT_BYTES => {
                return Err(Rejected(format!("the event is over {MAX_EVENT_BYTES} bytes")));
            }
            Ok(_) => {}
        }
        if later {
            return Ok(());
        }
        let broken = match self.broken_rules(event) {
            Ok(broken) => broken,
            Err(Unreadable) if self.understands(event) => return Err(Rejected("payload can't be read".into())),
            Err(Unreadable) => BTreeSet::new(), // a newer payload: its own install checked it
        };
        if broken.is_empty() {
            return Ok(());
        }
        Err(Rejected(format!("broken rule: {}", broken.into_iter().collect::<Vec<_>>().join(", "))))
    }

    /// Why a payload can't be written as a `kind` record, checked as a put by a placeholder author.
    pub fn payload_errors(&self, kind: &str, payload: &Value, rid: Option<&str>) -> Vec<String> {
        let placeholder = if SLUG_KINDS.contains(&kind) { "placeholder" } else { PLACEHOLDER_ID };
        let version = self.version(kind).unwrap_or(1);
        let event = json!({
            "id": PLACEHOLDER_ID, "schema_version": SCHEMA_VERSION, "op": "put", "kind_version": version,
            "record": {"kind": kind, "id": rid.filter(|r| !r.is_empty()).unwrap_or(placeholder)},
            "hlc": "0000000000000-000000", "ts": "2026-01-01T00:00:00Z", "device_id": "00000000-0000-0000-0000-000000000000",
            "actor": {"kind": "human", "id": "check"}, "prev": [], "payload": payload,
        });
        match self.check(&event) {
            Err(Rejected(reason)) => {
                let reason = reason.strip_prefix("payload: ").unwrap_or(&reason);
                vec![reason.strip_prefix("payload/").unwrap_or(reason).to_string()]
            }
            Ok(()) => self.refusals(kind, payload),
        }
    }

    /// Whether this install can project the event (it is stored either way).
    pub fn understands(&self, event: &Value) -> bool {
        if later(event) {
            return false;
        }
        let (kind, put) = (event["record"]["kind"].as_str().unwrap_or(""), event["op"] == "put");
        let Some(known) = self.version(kind) else { return false };
        if put && event["kind_version"].as_f64().is_none_or(|v| v > known as f64) {
            return false;
        }
        let setting = event["record"]["id"].as_str().unwrap_or("");
        !(kind == "setting" && put && self.registry["settings"].get(setting).is_none())
    }

    pub fn broken_rules(&self, event: &Value) -> Read<BTreeSet<&'static str>> {
        let mut broken = BTreeSet::new();
        if event["prev"].as_array().is_some_and(|p| p.contains(&event["id"]))
            || event.get("reverts") == Some(&event["id"])
        {
            broken.insert("self_reference");
        }
        if !real_day("timestamp", &event["ts"])? {
            broken.insert("real_date");
        }
        if event["op"] != "put" || event.get("erased_by").is_some() {
            return Ok(broken);
        }
        let (kind, rid, p) =
            (event["record"]["kind"].as_str().unwrap_or(""), &event["record"]["id"], &event["payload"]);
        let fields = or_empty(get(p, "fields")?);
        for t in [get(p, "time")?, get(fields, "time")?] {
            let Some(Value::Object(t)) = t else { continue };
            let mut times = vec![];
            for at in ["start", "end"].iter().filter_map(|k| t.get(*k)) {
                if real_day("timestamp", at)? {
                    times.push(instant(at)?);
                } else {
                    broken.insert("real_date");
                }
            }
            if times.len() == 2 && times[1] < times[0] {
                broken.insert("time_order");
            }
        }
        for k in ["starts_on", "ends_on"] {
            if let Some(day) = get(p, k)?
                && !real_day("date", day)?
            {
                broken.insert("real_date");
            }
        }
        if kind == "setting" && rid == "followed_plans" {
            for entry in items(index(p, "value")?)? {
                if !real_day("date", index(entry, "from")?)? {
                    broken.insert("real_date");
                }
            }
        }
        if kind == "plan" && get(p, "ends_on")?.is_some() && p["ends_on"].as_str() < index(p, "starts_on")?.as_str() {
            broken.insert("date_order");
        }
        for (code, m) in measures(kind, p)? {
            let m = m.as_object().ok_or(Unreadable)?;
            let ranged = m.contains_key("min") || m.contains_key("max");
            let bounds: Vec<f64> = [m.get("min"), m.get("value").filter(|_| ranged), m.get("max")]
                .into_iter()
                .flatten()
                .filter_map(Value::as_f64)
                .collect();
            if bounds.windows(2).any(|w| w[1] < w[0]) {
                broken.insert("range_order");
            }
            if !self.code_ok(&code, m)? {
                broken.insert("code_value");
            }
        }
        if kind == "observation"
            && let Some(Value::Object(r)) = get(p, "reference")?
            && let (Some(lo), Some(hi)) = (r.get("min").and_then(Value::as_f64), r.get("max").and_then(Value::as_f64))
            && hi < lo
        {
            broken.insert("range_order");
        }
        if matches!(kind, "plan" | "planned_session") {
            let mut parts = vec![];
            for holder in block_holders(kind, p)? {
                if kind == "plan" {
                    parts.push(index(holder, "id")?);
                }
                for block in items(index(holder, "blocks")?)? {
                    parts.push(index(block, "id")?);
                    for effort in items(index(block, "efforts")?)? {
                        parts.push(index(effort, "id")?);
                    }
                }
            }
            if parts.iter().enumerate().any(|(i, k)| parts[..i].iter().any(|p| same(p, k))) {
                broken.insert("part_ids");
            }
        }
        let p = p.as_object().ok_or(Unreadable)?;
        if kind == "source_record" && ["source", "source_type", "source_id"].iter().all(|k| p.contains_key(*k)) {
            let derived = self.source_record_id(&p["source"], &p["source_type"], &p["source_id"])?;
            if rid.as_str() != Some(&derived) {
                broken.insert("derived_id");
            }
        }
        if kind == "overlay" && p.contains_key("effect") && p.get("target").is_some_and(Value::is_object) {
            let target = &p["target"];
            let parts = json!([p["effect"], index(target, "kind")?, index(target, "id")?]);
            if rid.as_str() != Some(&self.derived("overlay", &parts)?) {
                broken.insert("derived_id");
            }
        }
        Ok(broken)
    }

    /// Whether a measure keeps to its code's registry entry. A code the registry doesn't know always does.
    pub(crate) fn code_ok(&self, code: &Value, m: &Map<String, Value>) -> Read<bool> {
        let Some(spec) = code.as_str().and_then(|c| self.codes.get(c)) else { return Ok(true) };
        if (spec.value == ValueType::Quantity) != m.contains_key("unit") {
            return Ok(false);
        }
        let given: Vec<&Value> = ["value", "min", "max"].iter().filter_map(|k| m.get(*k)).collect();
        let numbers: Vec<f64> = given.iter().filter_map(|v| v.as_f64()).collect();
        if matches!(spec.value, ValueType::Quantity | ValueType::Integer | ValueType::Number) {
            if numbers.len() != given.len() {
                return Ok(false);
            }
            if spec.value == ValueType::Integer && numbers.iter().any(|n| n.fract() != 0.0) {
                return Ok(false);
            }
        }
        if spec.value == ValueType::Text {
            let Some(Value::String(value)) = m.get("value") else { return Ok(false) };
            if !spec.pattern.as_ref().ok_or(Unreadable)?.is_match(value) {
                return Ok(false);
            }
        }
        if spec.value == ValueType::Category && !m.get("value").is_some_and(Value::is_string) {
            return Ok(false);
        }
        let factor = match spec.value {
            ValueType::Text | ValueType::Category => return Ok(true),
            ValueType::Quantity => m["unit"].as_str().and_then(|u| spec.factor(u)),
            ValueType::Integer | ValueType::Number => Some(1.0),
        };
        let Some(factor) = factor else { return Ok(true) };
        for n in numbers {
            let x = n * factor;
            if spec.minimum.is_some_and(|min| x < min)
                || spec.maximum.is_some_and(|max| x > max)
                || spec.exclusive_minimum.is_some_and(|min| x <= min)
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Why a command won't write this payload: codes, units and values outside the registry, a code on a kind it
    /// isn't for, or a zone this install doesn't know. Delivery still keeps them; only writers are held to them.
    pub(crate) fn refusals(&self, kind: &str, p: &Value) -> Vec<String> {
        let mut out = vec![];
        // Only home_zone's value is written as a zone.
        if let (true, Some(Value::String(name))) = (kind == "setting", p.get("value"))
            && shaped("zone", name)
            && time::zone(name).is_none()
        {
            out.push(format!("{name} isn't a time zone; use an IANA name such as America/New_York"));
        }
        for (code, m) in measures(kind, p).unwrap_or_default() {
            let Some(code) = code.as_str() else { continue };
            let Some(spec) = self.codes.get(code) else {
                if !code.starts_with("x.") {
                    out.push(format!("unknown code {code}; use a registry code or your own x. one"));
                }
                continue;
            };
            if kind != "overlay" && !self.goes_on(code, kind) {
                let instead = if kind == "plan" { "; set it on a day of the plan instead" } else { "" };
                out.push(format!("{code} isn't used on {kind}{instead}"));
            }
            if let Some(u) = m.get("unit")
                && u.as_str().is_none_or(|u| !spec.units.iter().any(|(k, _)| k == u))
            {
                let units = spec.units.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>().join(", ");
                let units = if units.is_empty() { "none".into() } else { units };
                out.push(format!("{code} has no unit {}; use one of {units}", text(u)));
            }
            let value = m.get("value").unwrap_or(&Value::Null);
            if spec.value == ValueType::Category && !value.as_str().is_some_and(|v| spec.values.iter().any(|x| x == v))
            {
                out.push(format!("{code} has no value {}; use one of {}", text(value), spec.values.join(", ")));
            }
        }
        out
    }

    /// Whether `code` may be written on a `kind`. Your own codes go on any.
    pub(crate) fn goes_on(&self, code: &str, kind: &str) -> bool {
        self.codes.get(code).is_none_or(|spec| spec.on.iter().any(|on| on == kind))
    }

    /// `m[key]` in the code's own unit, or None when it can't be converted.
    pub(crate) fn canonical(&self, code: &str, m: &Map<String, Value>, key: &str) -> Read<Option<f64>> {
        let (Some(spec), Some(x)) = (self.codes.get(code), m.get(key).and_then(Value::as_f64)) else {
            return Ok(None);
        };
        match spec.value {
            ValueType::Integer | ValueType::Number => Ok(Some(x)),
            ValueType::Text | ValueType::Category => Ok(None),
            ValueType::Quantity => {
                Ok(m.get("unit").and_then(Value::as_str).and_then(|u| spec.factor(u)).map(|factor| x * factor))
            }
        }
    }

    /// What decides which events this contract projects, and how: the whole registry.
    pub(crate) fn fingerprint(&self) -> Result<String, crate::canonical::BadNumber> {
        Ok(sha256_hex(&jcs(&self.registry)?))
    }
}

impl Code {
    fn new(spec: &Value) -> Result<Code, String> {
        let value = match spec["value"].as_str() {
            Some("quantity") => ValueType::Quantity,
            Some("integer") => ValueType::Integer,
            Some("number") => ValueType::Number,
            Some("text") => ValueType::Text,
            _ => ValueType::Category,
        };
        let units = spec.get("units").and_then(Value::as_object).into_iter().flatten();
        let pattern = match spec.get("pattern").and_then(Value::as_str) {
            Some(p) => Some(Regex::new(&format!("^(?:{p})$")).map_err(|e| format!("pattern {p}: {e}"))?),
            None => None,
        };
        let strings = |key: &str| {
            spec.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(String::from)
        };
        let number = |key: &str| spec.get(key).and_then(Value::as_f64);
        Ok(Code {
            value,
            units: units.map(|(u, f)| (u.clone(), f.as_f64())).collect(),
            values: strings("values").collect(),
            pattern,
            minimum: number("minimum"),
            maximum: number("maximum"),
            exclusive_minimum: number("exclusive_minimum"),
            on: strings("on").collect(),
        })
    }

    fn factor(&self, unit: &str) -> Option<f64> {
        self.units.iter().find(|(u, _)| u == unit).and_then(|(_, f)| *f)
    }
}

/// Whether the event is of a later schema_version: kept and relayed, never applied (except an erase).
pub(crate) fn later(event: &Value) -> bool {
    event.get("schema_version").and_then(Value::as_f64).is_some_and(|v| v > SCHEMA_VERSION as f64)
}

/// Whether `value` is written as common.schema.json's `def` (zone, timestamp or date) writes it.
fn patterns() -> Result<&'static BTreeMap<&'static str, Regex>, String> {
    static PATTERNS: OnceLock<Result<BTreeMap<&'static str, Regex>, String>> = OnceLock::new();
    PATTERNS
        .get_or_init(|| {
            let defs = &shipped_schema("common.schema.json")?["$defs"];
            ["zone", "timestamp", "date"]
                .into_iter()
                .map(|d| {
                    let pattern = defs[d]["pattern"].as_str().ok_or_else(|| format!("{d} has no pattern"))?;
                    Ok((d, Regex::new(pattern).map_err(|e| format!("{d} pattern: {e}"))?))
                })
                .collect()
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn shaped(def: &str, value: &str) -> bool {
    patterns().ok().is_some_and(|patterns| patterns.get(def).is_some_and(|pattern| pattern.is_match(value)))
}

/// Whether a timestamp or date names a day the calendar has; unreadable if it isn't written as one.
fn real_day(def: &str, v: &Value) -> Read<bool> {
    let s = v.as_str().filter(|s| shaped(def, s)).ok_or(Unreadable)?;
    Ok(if def == "date" { time::date(s).is_some() } else { time::parse(s).is_some() })
}

/// A shipped schema document by its file name, such as `sync.schema.json`.
pub(crate) fn shipped_schema(name: &str) -> Result<Value, String> {
    let found = SCHEMAS.iter().map(|s| serde_json::from_str::<Value>(s).map_err(|e| e.to_string()));
    found
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .find(|s| s["$id"].as_str().is_some_and(|id| id.ends_with(name)))
        .ok_or_else(|| format!("no schema {name}"))
}

/// Why a sync message (a `$defs` entry of sync.schema.json, such as request) is malformed.
pub fn sync_errors(definition: &str, document: &Value) -> Vec<String> {
    let found = match validator(&format!("sync.schema.json#/$defs/{definition}")) {
        Ok(found) => found,
        Err(e) => return vec![e],
    };
    found.iter_errors(document).map(|e| format!("{}: {e}", place(&e, "message"))).collect()
}

/// A validator for a shipped schema, or a definition in one, such as `event.schema.json#/$defs/later`.
fn validator(target: &str) -> Result<&'static Validator, String> {
    static PREPARED: OnceLock<Result<Registry<'static>, String>> = OnceLock::new();
    static BUILT: Mutex<BTreeMap<String, &'static Validator>> = Mutex::new(BTreeMap::new());
    let registry = PREPARED
        .get_or_init(|| {
            let schemas = SCHEMAS
                .iter()
                .map(|s| serde_json::from_str(s).map_err(|e| e.to_string()))
                .collect::<Result<Vec<_>, _>>()?;
            prepare(schemas)
        })
        .as_ref()
        .map_err(Clone::clone)?;
    let mut built = BUILT.lock().map_err(|_| "the schema cache was poisoned".to_string())?;
    if let Some(found) = built.get(target) {
        return Ok(*found);
    }
    let made = Box::leak(Box::new(build(registry, target)?));
    built.insert(target.to_string(), made);
    Ok(made)
}

fn prepare(schemas: Vec<Value>) -> Result<Registry<'static>, String> {
    let named = schemas.into_iter().map(|s| (s["$id"].as_str().unwrap_or_default().to_string(), s));
    Registry::new().extend(named).and_then(|r| r.prepare()).map_err(|e| e.to_string())
}

fn build(registry: &Registry<'static>, target: &str) -> Result<Validator, String> {
    let options = jsonschema::options().with_registry(registry).should_validate_formats(false);
    options.build(&json!({"$ref": format!("{BASE}{target}")})).map_err(|e| e.to_string())
}

fn place(error: &jsonschema::ValidationError, default: &str) -> String {
    let path: Vec<String> = error.instance_path().iter().map(|s| s.to_string()).collect();
    if path.is_empty() { default.to_string() } else { path.join("/") }
}

/// What holds blocks in a payload: a planned session itself, each workout of a plan.
fn block_holders<'a>(kind: &str, p: &'a Value) -> Read<Vec<&'a Value>> {
    Ok(match kind {
        "planned_session" => vec![p],
        "plan" => get(p, "workouts")?.map_or(Ok(&[][..]), items)?.iter().collect(),
        _ => vec![],
    })
}

/// The metrics a payload holds, with their codes.
fn measures(kind: &str, p: &Value) -> Read<Vec<(Value, Value)>> {
    fn metrics(out: &mut Vec<(Value, Value)>, holder: &Value) -> Read<()> {
        let Value::Object(m) = or_empty(get(holder, "metrics")?) else { return Err(Unreadable) };
        out.extend(m.iter().map(|(c, m)| (Value::String(c.clone()), m.clone())));
        Ok(())
    }
    let mut out = vec![];
    if matches!(kind, "session" | "effort" | "planned_session") {
        metrics(&mut out, p)?;
    }
    for holder in block_holders(kind, p)? {
        for block in items(get(holder, "blocks")?.unwrap_or(&json!([])))? {
            metrics(&mut out, block)?;
            for effort in items(get(block, "efforts")?.unwrap_or(&json!([])))? {
                metrics(&mut out, effort)?;
            }
        }
    }
    if kind == "overlay" {
        metrics(&mut out, or_empty(get(p, "fields")?))?;
    }
    if kind == "observation" && get(p, "code")?.is_some() {
        let m: Map<String, Value> =
            ["value", "min", "max", "unit"].iter().filter_map(|k| Some((k.to_string(), p.get(*k)?.clone()))).collect();
        out.push((p["code"].clone(), Value::Object(m)));
    }
    Ok(out)
}

/// The value at `key` of an object.
fn get<'a>(v: &'a Value, key: &str) -> Read<Option<&'a Value>> {
    v.as_object().map(|o| o.get(key)).ok_or(Unreadable)
}

/// The value at `key` of an object, which must have it.
fn index<'a>(v: &'a Value, key: &str) -> Read<&'a Value> {
    get(v, key)?.ok_or(Unreadable)
}

/// The value, or an empty object if there is none.
fn or_empty(v: Option<&Value>) -> &Value {
    static EMPTY: OnceLock<Value> = OnceLock::new();
    v.unwrap_or_else(|| EMPTY.get_or_init(|| json!({})))
}

/// Whether a value holds something: it isn't null, false, zero or empty.
pub(crate) fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// A list's items.
pub(crate) fn items(v: &Value) -> Read<&[Value]> {
    v.as_array().map(Vec::as_slice).ok_or(Unreadable)
}

/// An RFC 3339 timestamp, as microseconds since the Unix epoch.
pub(crate) fn instant(v: &Value) -> Read<i64> {
    moment(v).map(|m| m.micros)
}

/// An RFC 3339 timestamp and the offset it's written in.
pub(crate) fn moment(v: &Value) -> Read<Moment> {
    v.as_str().and_then(time::parse).and_then(time::Written::moment).ok_or(Unreadable)
}

/// A value in a message: a string as it is, anything else as JSON.
pub(crate) fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        _ => v.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_errors_name_what_the_schema_and_the_registry_refuse() {
        let contract = Contract::shipped().unwrap();
        let effort = |metrics: Value| json!({"activity_id": "ab_wheel_rollout", "time": {"start": "2026-03-02T10:00:00-05:00"}, "metrics": metrics});
        assert_eq!(
            contract.payload_errors("effort", &effort(json!({"reps": {"value": 5}})), None),
            Vec::<String>::new()
        );
        let errors = contract.payload_errors("effort", &effort(json!({"nope": {"value": 5}})), None);
        assert_eq!(errors, ["unknown code nope; use a registry code or your own x. one"]);
        assert_eq!(contract.payload_errors("effort", &json!([]), None).len(), 1);
        let missing = contract.payload_errors("effort", &json!({"activity_id": "ab_wheel_rollout"}), None);
        assert_eq!(missing, ["\"time\" is a required property"]);
        let wrong =
            contract.payload_errors("effort", &json!({"activity_id": "ab_wheel_rollout", "time": {"start": 5}}), None);
        assert!(wrong[0].starts_with("time/start: 5 "), "{wrong:?}");
        let long =
            json!({"activity_id": "ab_wheel_rollout".repeat(1000), "time": {"start": "2026-03-02T10:00:00-05:00"}});
        let cut = contract.payload_errors("effort", &long, None);
        let start = format!("activity_id: \"{}... does not match ", &"ab_wheel_rollout".repeat(8)[..63]);
        assert!(cut[0].starts_with(&start) && cut[0].len() < 200, "{cut:?}");
        let refused = |kind: &str, metrics: Value| contract.refusals(kind, &json!({"metrics": metrics}));
        assert!(refused("effort", json!({"load": {"value": 100, "unit": "kg"}, "x.grip": {"value": 1}})).is_empty());
        assert_eq!(
            refused("effort", json!({"load": {"value": 100, "unit": "g"}})),
            ["load has no unit g; use one of kg, [lb_av]"]
        );
        assert_eq!(refused("effort", json!({"sleep_stage": {"value": "nope"}}))[0], "sleep_stage isn't used on effort");
        let overlay = json!({"fields": {"metrics": {"sleep_stage": {"value": "awake"}}}});
        assert!(contract.refusals("overlay", &overlay).is_empty(), "an overlay corrects any kind's codes");
        let unknown = json!({"fields": {"metrics": {"nope": {"value": 1}}}});
        assert_eq!(contract.refusals("overlay", &unknown).len(), 1);
        let zone = |name: &str| contract.payload_errors("setting", &json!({"value": name}), Some("home_zone"));
        assert!(zone("Europe/Paris").is_empty() && zone("UTC").is_empty());
        assert_eq!(
            zone("Europe/Pariss"),
            ["Europe/Pariss isn't a time zone; use an IANA name such as America/New_York"]
        );
        let stage = |value: &str| contract.refusals("observation", &json!({"code": "sleep_stage", "value": value}));
        assert!(stage("awake").is_empty());
        assert!(stage("nope")[0].starts_with("sleep_stage has no value nope; use one of in_bed, "));
    }

    #[test]
    fn only_text_in_a_zone_or_time_shape_is_read_as_one() {
        let contract = Contract::shipped().unwrap();
        let event = |ts: &str| json!({"id": "e", "op": "remove", "ts": ts});
        assert!(contract.broken_rules(&event("2026-03-02T10:00:00Z")).unwrap().is_empty());
        assert!(contract.broken_rules(&event("2026-03-02T10:00:00")).is_err(), "a timestamp has an offset");
        assert!(contract.refusals("setting", &json!({"value": "kg"})).is_empty());
    }

    #[test]
    fn a_time_may_end_as_it_starts() {
        let contract = Contract::shipped().unwrap();
        let at = "2026-03-02T10:00:00-05:00";
        let effort = json!({"activity_id": "ab_wheel_rollout", "time": {"start": at, "end": at}});
        assert!(contract.payload_errors("effort", &effort, None).is_empty());
    }

    #[test]
    fn a_plan_holds_no_weights() {
        let contract = Contract::shipped().unwrap();
        let errors = |metrics: Value| {
            let blocks =
                json!([{"id": "b", "efforts": [{"id": "e", "activity_id": "ab_wheel_rollout", "metrics": metrics}]}]);
            let workout = json!({"id": "w", "name": "Lower", "days": ["monday"], "blocks": blocks});
            contract.payload_errors("plan", &json!({"name": "Strength", "workouts": [workout]}), None)
        };
        assert!(errors(json!({"reps": {"min": 5, "max": 8}})).is_empty());
        let load = json!({"load": {"value": 100, "unit": "kg"}});
        assert_eq!(errors(load), ["load isn't used on plan; set it on a day of the plan instead"]);
        assert_eq!(errors(json!({"pct_of_1rm": {"value": 75}})).len(), 1);
    }

    #[test]
    fn a_range_runs_low_to_high_with_either_bound() {
        let contract = Contract::shipped().unwrap();
        let errors = |reps: Value| {
            let effort = json!({"activity_id": "ab_wheel_rollout", "time": {"start": "2026-03-02T10:00:00-05:00"},
                "metrics": {"reps": reps}});
            contract.payload_errors("effort", &effort, None)
        };
        assert!(errors(json!({"min": 8, "value": 8, "max": 8})).is_empty());
        for reps in [json!({"min": 8, "value": 5}), json!({"value": 9, "max": 8}), json!({"min": 9, "max": 8})] {
            assert_eq!(errors(reps.clone()), ["broken rule: range_order"], "{reps}");
        }
    }

    #[test]
    fn a_quantity_is_bounded_in_its_codes_own_unit() {
        let contract = Contract::shipped().unwrap();
        let ok = |code: &str, value: f64, unit: &str| {
            let m = json!({"value": value, "unit": unit});
            contract.code_ok(&json!(code), m.as_object().unwrap()).unwrap()
        };
        assert!(ok("body_mass", 1500.0, "[lb_av]") && ok("body_mass", 700.0, "kg") && ok("body_mass", 0.5, "kg"));
        assert!(!ok("body_mass", 1600.0, "[lb_av]") && !ok("body_mass", 701.0, "kg") && !ok("body_mass", 0.0, "kg"));
        assert!(ok("load", 0.0, "kg") && ok("load", 1.0, "kg") && !ok("load", -1.0, "kg"));
    }

    #[test]
    fn truthy_is_false_for_null_false_zero_and_empty() {
        for v in [json!(null), json!(false), json!(0), json!(0.0), json!(""), json!([]), json!({})] {
            assert!(!truthy(&v), "{v}");
        }
        for v in [json!(true), json!(-1), json!(0.5), json!("0"), json!([0]), json!({"a": null})] {
            assert!(truthy(&v), "{v}");
        }
    }

    #[test]
    fn a_newer_payload_is_taken_unread() {
        let event = |version: u64| {
            json!({"id": PLACEHOLDER_ID, "schema_version": 1, "op": "put", "kind_version": version,
                "record": {"kind": "effort", "id": PLACEHOLDER_ID}, "hlc": "0000000000000-000000",
                "ts": "2026-01-01T00:00:00Z", "device_id": "00000000-0000-0000-0000-000000000000", "actor": {"kind": "human", "id": "check"},
                "prev": [], "payload": {"activity_id": "ab_wheel_rollout", "time": {"start": 5}}})
        };
        let contract = Contract::shipped().unwrap();
        assert_eq!(contract.check(&event(2)), Ok(()));
        assert!(contract.check(&event(1)).is_err());
        let mut newer = event(2);
        newer["payload"] = json!({"source": "whoop", "source_type": "workout", "source_id": "w1",
            "effect": "exclude", "target": {"kind": "session", "id": "s1"}, "code": "body_mass", "value": 0});
        assert_eq!(contract.check(&newer), Ok(()), "each kind's own rules are only its own");
    }

    #[test]
    fn an_understood_payload_that_cant_be_read_is_refused() {
        let mut schemas: Vec<Value> = SCHEMAS.iter().map(|s| serde_json::from_str(s).unwrap()).collect();
        schemas[0]["$defs"]["time"]["properties"]["start"] = json!({});
        let contract = Contract::with_schemas(serde_json::from_str(REGISTRY).unwrap(), schemas).unwrap();
        let event = |version: u64| {
            json!({"id": PLACEHOLDER_ID, "schema_version": 1, "op": "put", "kind_version": version,
                "record": {"kind": "effort", "id": PLACEHOLDER_ID}, "hlc": "0000000000000-000000",
                "ts": "2026-01-01T00:00:00Z", "device_id": "00000000-0000-0000-0000-000000000000",
                "actor": {"kind": "human", "id": "check"}, "prev": [],
                "payload": {"activity_id": "ab_wheel_rollout", "time": {"start": 5}}})
        };
        assert_eq!(
            contract.check(&event(1)),
            Err(Rejected("payload can't be read".into())),
            "start is left unchecked, since the shipped pattern refuses a number, so the rules have to read it"
        );
        assert_eq!(contract.check(&event(2)), Ok(()), "a newer kind version was checked by the install that wrote it");
    }

    #[test]
    fn an_event_takes_at_most_one_mib_as_canonical_json() {
        let mut event = json!({"id": PLACEHOLDER_ID, "schema_version": 1, "op": "put", "kind_version": 2,
            "record": {"kind": "effort", "id": PLACEHOLDER_ID}, "hlc": "0000000000000-000000",
            "ts": "2026-01-01T00:00:00Z", "device_id": "00000000-0000-0000-0000-000000000000",
            "actor": {"kind": "human", "id": "check"}, "prev": [], "payload": {"notes": ""}});
        let room = MAX_EVENT_BYTES - jcs(&event).unwrap().len();
        event["payload"]["notes"] = "x".repeat(room).into();
        assert_eq!(Contract::shipped().unwrap().check(&event), Ok(()));
        event["payload"]["notes"] = "x".repeat(room + 1).into();
        assert_eq!(Contract::shipped().unwrap().check(&event), Err(Rejected("the event is over 1048576 bytes".into())));
    }

    #[test]
    fn instants_need_an_offset() {
        let at = |s: &str| instant(&json!(s));
        assert_eq!(at("2026-01-01T01:00:00+01:00"), at("2026-01-01T00:00:00Z"));
        assert!(at("2026-01-01T00:00:00.1Z").unwrap() > at("2026-01-01T00:00:00Z").unwrap());
        for bad in ["2026-01-01T00:00:00", "2026-01-01T24:00:00Z", "2026-01-01T00:00:00.Z", "2026-01-01T00:00:00+1:00"]
        {
            assert_eq!(at(bad), Err(Unreadable), "{bad}");
        }
    }

    #[test]
    fn numbers_must_be_doubles() {
        let mut event: Value = serde_json::from_str(
            r#"{"id": "01a2147e-0000-7000-8000-000000000001", "schema_version": 1, "op": "put", "kind_version": 1,
            "record": {"kind": "effort", "id": "01a2147e-0000-7000-8000-000000000002"}, "hlc": "0000000000000-000000",
            "ts": "2026-01-01T00:00:00Z", "device_id": "00000000-0000-0000-0000-000000000000", "actor": {"kind": "human", "id": "check"}, "prev": [],
            "payload": {"activity_id": "row", "time": {"start": "2026-01-01T00:00:00Z"},
            "metrics": {"reps": {"value": 9007199254740993}}}}"#,
        )
        .unwrap();
        let rejected = Contract::shipped().unwrap().check(&event).unwrap_err();
        assert!(rejected.0.starts_with("numbers must be finite"), "{rejected:?}");
        event["payload"]["metrics"]["reps"]["value"] = json!(5.0);
        assert_eq!(Contract::shipped().unwrap().check(&event), Ok(()));
    }

    #[test]
    fn a_contract_checks_events_against_its_own_schemas() {
        let effort = json!({
            "id": PLACEHOLDER_ID, "schema_version": 1, "op": "put", "kind_version": 1,
            "record": {"kind": "effort", "id": PLACEHOLDER_ID}, "hlc": "0000000000000-000000",
            "ts": "2026-01-01T00:00:00Z", "device_id": "00000000-0000-0000-0000-000000000000", "actor": {"kind": "human", "id": "check"}, "prev": [],
            "payload": {"activity_id": "row", "time": {"start": "2026-01-01T00:00:00Z"}, "x_new_field": 1},
        });
        let shipped = Contract::shipped().unwrap();
        assert!(shipped.check(&effort).is_err());
        let mut schemas: Vec<Value> = SCHEMAS.iter().map(|s| serde_json::from_str(s).unwrap()).collect();
        schemas[1]["$defs"]["effort"]["properties"]["x_new_field"] = json!({"type": "integer"});
        let newer = Contract::with_schemas(shipped.registry().clone(), schemas).unwrap();
        assert_eq!(newer.check(&effort), Ok(()));
    }

    #[test]
    fn a_known_kind_whose_payload_its_rules_cant_read_is_refused() {
        let effort = json!({
            "id": PLACEHOLDER_ID, "schema_version": 1, "op": "put", "kind_version": 1,
            "record": {"kind": "effort", "id": PLACEHOLDER_ID}, "hlc": "0000000000000-000000",
            "ts": "2026-01-01T00:00:00Z", "device_id": "00000000-0000-0000-0000-000000000000", "actor": {"kind": "human", "id": "check"}, "prev": [],
            "payload": {"activity_id": "row", "time": {"start": "soon"}},
        });
        let shipped = Contract::shipped().unwrap();
        let mut schemas: Vec<Value> = SCHEMAS.iter().map(|s| serde_json::from_str(s).unwrap()).collect();
        schemas[1]["$defs"]["header"]["properties"]["time"] = json!({});
        let lax = Contract::with_schemas(shipped.registry().clone(), schemas).unwrap();
        assert_eq!(lax.check(&effort), Err(Rejected("payload can't be read".into())));
    }
}
