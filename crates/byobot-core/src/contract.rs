//! The schema/v1 contract: validating events, the rules beyond the schemas, derived ids and outcomes.
//!
//! The rules read a payload the way the Python core does, so a payload the schemas didn't check (an
//! unknown kind, a newer kind version) breaks the same rules, or can't be read, in both.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, OnceLock};

use jsonschema::{Registry, Validator};
use regex::Regex;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::canonical::{float_repr, jcs};
use crate::ids::{derived, sha256_hex};
use crate::num::Num;
use crate::wall::Moment;

pub const SCHEMA_VERSION: u64 = 1;
pub const SLUG_KINDS: [&str; 3] = ["activity", "location", "setting"];
pub const PLACEHOLDER_ID: &str = "00000000-0000-7000-8000-000000000000";

/// The shipped schemas: common, records, event, registry and sync.
pub const SCHEMAS: [&str; 5] = [
    include_str!("../../../schema/v1/common.schema.json"),
    include_str!("../../../schema/v1/records.schema.json"),
    include_str!("../../../schema/v1/event.schema.json"),
    include_str!("../../../schema/v1/registry.schema.json"),
    include_str!("../../../schema/v1/sync.schema.json"),
];
const BASE: &str =
    concat!("https://raw.githubusercontent.com/byobot/byobot/v", env!("CARGO_PKG_VERSION"), "/schema/v1/");
pub const REGISTRY: &str = include_str!("../../../schema/v1/registry.json");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rejected(pub String);

/// The payload can't be read, where Python raises `KeyError`, `TypeError`, `ValueError`,
/// `AttributeError` or `OverflowError`.
#[derive(Debug, PartialEq, Eq)]
pub struct Unreadable;

pub(crate) type Read<T> = Result<T, Unreadable>;

impl From<crate::num::Overflow> for Unreadable {
    fn from(_: crate::num::Overflow) -> Self {
        Unreadable
    }
}

impl From<crate::canonical::NotFinite> for Unreadable {
    fn from(_: crate::canonical::NotFinite) -> Self {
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
    units: Vec<(String, Option<Num>)>,
    values: Vec<String>,
    pattern: Option<Regex>,
    minimum: Option<Num>,
    maximum: Option<Num>,
    exclusive_minimum: Option<Num>,
    on: Vec<String>,
}

/// The schemas and registry one install knows. The registry may be newer than the shipped one, and so may the
/// schemas events are checked against.
pub struct Contract {
    registry: Value,
    kinds: BTreeMap<String, Num>,
    namespaces: BTreeMap<String, Uuid>,
    codes: BTreeMap<String, Code>,
    events: Option<[Validator; 2]>, // now and later, when not the shipped schemas
}

impl Contract {
    pub fn shipped() -> &'static Contract {
        static SHIPPED: OnceLock<Contract> = OnceLock::new();
        SHIPPED.get_or_init(|| Contract::new(serde_json::from_str(REGISTRY).unwrap()).unwrap())
    }

    /// A contract for `registry`, which must be a valid registry.json.
    pub fn new(registry: Value) -> Result<Contract, String> {
        if let Some(error) = validator("registry.schema.json").iter_errors(&registry).next() {
            return Err(format!("{}: {error}", place(&error, "registry")));
        }
        let kinds = registry["kinds"].as_object().unwrap().iter();
        let kinds = kinds.map(|(k, v)| (k.clone(), Num::from_value(&v["version"]).unwrap())).collect();
        let namespaces = registry["namespaces"].as_object().unwrap().iter();
        let namespaces = namespaces.map(|(k, v)| (k.clone(), Uuid::parse_str(v.as_str().unwrap()).unwrap())).collect();
        let mut codes = BTreeMap::new();
        for (name, spec) in registry["codes"].as_object().unwrap() {
            codes.insert(name.clone(), Code::new(spec)?);
        }
        Ok(Contract { registry, kinds, namespaces, codes, events: None })
    }

    /// A contract for `registry` whose events are checked against `schemas`, each with its `$id`, in place of
    /// the shipped ones.
    pub fn with_schemas(registry: Value, schemas: Vec<Value>) -> Result<Contract, String> {
        let prepared = prepare(schemas)?;
        let events = [build(&prepared, "event.schema.json")?, build(&prepared, "event.schema.json#/$defs/later")?];
        Ok(Contract { events: Some(events), ..Contract::new(registry)? })
    }

    pub fn registry(&self) -> &Value {
        &self.registry
    }

    pub fn version(&self, kind: &str) -> Option<&Num> {
        self.kinds.get(kind)
    }

    pub fn kind_versions(&self) -> &BTreeMap<String, Num> {
        &self.kinds
    }

    pub fn namespace(&self, name: &str) -> &Uuid {
        &self.namespaces[name]
    }

    pub fn derived(&self, namespace: &str, parts: &Value) -> Read<String> {
        Ok(derived(self.namespace(namespace), parts)?)
    }

    pub fn source_record_id(&self, source: &Value, source_type: &Value, source_id: &Value) -> Read<String> {
        self.derived("source_record", &json!([source, source_type, text(source_id)]))
    }

    /// Ok if the event keeps to the schemas and the rules.
    pub fn check(&self, event: &Value) -> Result<(), Rejected> {
        let later = later(event);
        let target = if later { "event.schema.json#/$defs/later" } else { "event.schema.json" };
        let validator = match &self.events {
            Some(own) => &own[usize::from(later)],
            None => validator(target),
        };
        if let Some(error) = validator.iter_errors(event).next() {
            return Err(Rejected(format!("{}: {error}", place(&error, "event"))));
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
        let version = self.version(kind).map_or(json!(1), Num::to_value);
        let event = json!({
            "id": PLACEHOLDER_ID, "schema_version": 1, "op": "put", "kind_version": version,
            "record": {"kind": kind, "id": rid.filter(|r| !r.is_empty()).unwrap_or(placeholder)},
            "hlc": "0000000000000-000000", "ts": "2026-01-01T00:00:00Z", "device_id": "check",
            "actor": {"kind": "human", "id": "check"}, "prev": [], "payload": payload,
        });
        match self.check(&event) {
            Err(Rejected(reason)) => {
                let reason = reason.strip_prefix("payload: ").unwrap_or(&reason);
                vec![reason.strip_prefix("payload/").unwrap_or(reason).to_string()]
            }
            Ok(()) if payload.is_object() => self.refusals(kind, payload),
            Ok(()) => vec![],
        }
    }

    /// Whether this install can project the event (it is stored either way).
    pub fn understands(&self, event: &Value) -> bool {
        if later(event) {
            return false;
        }
        let (kind, put) = (event["record"]["kind"].as_str().unwrap_or(""), event["op"] == "put");
        let Some(known) = self.version(kind) else { return false };
        if put && Num::from_value(&event["kind_version"]).is_none_or(|v| &v > known) {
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
        if event["op"] != "put" || event.get("redacted_by").is_some() {
            return Ok(broken);
        }
        let (kind, rid, p) =
            (event["record"]["kind"].as_str().unwrap_or(""), &event["record"]["id"], &event["payload"]);
        let fields = or_empty(get(p, "fields")?);
        for t in [get(p, "time")?, get(fields, "time")?] {
            if let Some(Value::Object(t)) = t {
                let times = ["start", "end"].iter().filter_map(|k| t.get(*k)).map(instant).collect::<Read<Vec<_>>>()?;
                if times.len() == 2 && times[1] < times[0] {
                    broken.insert("time_order");
                }
            }
        }
        for k in ["starts_on", "ends_on", "scheduled_on"] {
            if let Some(day) = get(p, k)? {
                date(day.as_str().ok_or(Unreadable)?).ok_or(Unreadable)?;
            }
        }
        if kind == "plan" && get(p, "ends_on")?.is_some() && p["ends_on"].as_str() < index(p, "starts_on")?.as_str() {
            broken.insert("date_order");
        }
        for (code, m) in measures(kind, p)? {
            let m = m.as_object().ok_or(Unreadable)?;
            let ranged = m.contains_key("min") || m.contains_key("max");
            let bounds: Vec<Num> = [m.get("min"), m.get("value").filter(|_| ranged), m.get("max")]
                .into_iter()
                .flatten()
                .filter_map(Num::from_value)
                .collect();
            if bounds.windows(2).any(|w| w[1] < w[0]) {
                broken.insert("range_order");
            }
            if !self.code_ok(&code, m)? {
                broken.insert("code_value");
            }
        }
        if kind == "planned_session" {
            let mut parts = vec![];
            for block in items(index(p, "blocks")?)? {
                parts.push(index(block, "id")?);
            }
            for block in items(index(p, "blocks")?)? {
                for effort in items(index(block, "efforts")?)? {
                    parts.push(index(effort, "id")?);
                }
            }
            let keys = parts.into_iter().map(Key::of).collect::<Read<Vec<_>>>()?;
            if keys.iter().enumerate().any(|(i, k)| keys[..i].contains(k)) {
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
    pub fn code_ok(&self, code: &Value, m: &Map<String, Value>) -> Read<bool> {
        let Some(spec) = code.as_str().and_then(|c| self.codes.get(c)) else { return Ok(true) };
        if (spec.value == ValueType::Quantity) != m.contains_key("unit") {
            return Ok(false);
        }
        let given: Vec<&Value> = ["value", "min", "max"].iter().filter_map(|k| m.get(*k)).collect();
        let numbers: Vec<Num> = given.iter().filter_map(|v| Num::from_value(v)).collect();
        if matches!(spec.value, ValueType::Quantity | ValueType::Integer | ValueType::Number) {
            if numbers.len() != given.len() {
                return Ok(false);
            }
            if spec.value == ValueType::Integer {
                for n in &numbers {
                    if !n.is_integral()? {
                        return Ok(false);
                    }
                }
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
            ValueType::Quantity => match unit(&m["unit"])? {
                Some(u) => spec.factor(u),
                None => None,
            },
            ValueType::Integer | ValueType::Number => Some(Num::Int(1.into())),
        };
        let Some(factor) = factor else { return Ok(true) };
        for n in &numbers {
            let x = n.mul(&factor)?;
            if spec.minimum.as_ref().is_some_and(|min| &x < min)
                || spec.maximum.as_ref().is_some_and(|max| &x > max)
                || spec.exclusive_minimum.as_ref().is_some_and(|min| &x <= min)
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Why a command won't write this payload: codes, units and values outside the registry, or a code
    /// on a kind it isn't for. Delivery still keeps them; only writers are held to the registry.
    pub fn refusals(&self, kind: &str, p: &Value) -> Vec<String> {
        let mut out = vec![];
        for (code, m) in measures(kind, p).unwrap_or_default() {
            let Some(code) = code.as_str() else { continue };
            let Some(spec) = self.codes.get(code) else {
                if !code.starts_with("x.") {
                    out.push(format!("unknown code {code}; use a registry code or your own x. one"));
                }
                continue;
            };
            if kind != "overlay" && !spec.on.iter().any(|on| on == kind) {
                out.push(format!("{code} isn't used on {kind}"));
            }
            if let Some(u) = m.get("unit") {
                if unit(u).ok().flatten().is_none_or(|u| !spec.units.iter().any(|(k, _)| k == u)) {
                    let units = spec.units.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>().join(", ");
                    let units = if units.is_empty() { "none".into() } else { units };
                    out.push(format!("{code} has no unit {}; use one of {units}", text(u)));
                }
            }
            let value = m.get("value").unwrap_or(&Value::Null);
            if spec.value == ValueType::Category && !value.as_str().is_some_and(|v| spec.values.iter().any(|x| x == v))
            {
                out.push(format!("{code} has no value {}; use one of {}", text(value), spec.values.join(", ")));
            }
        }
        out
    }

    /// `m[key]` in the code's own unit, or None when it can't be converted.
    pub fn canonical(&self, code: &str, m: &Map<String, Value>, key: &str) -> Read<Option<Num>> {
        let (Some(spec), Some(x)) = (self.codes.get(code), m.get(key).and_then(Num::from_value)) else {
            return Ok(None);
        };
        match spec.value {
            ValueType::Integer | ValueType::Number => Ok(Some(x)),
            ValueType::Text | ValueType::Category => Ok(None),
            ValueType::Quantity => {
                let u = match m.get("unit") {
                    Some(u) => unit(u)?,
                    None => None,
                };
                match u.and_then(|u| spec.factor(u)) {
                    Some(factor) => Ok(Some(x.mul(&factor)?)),
                    None => Ok(None),
                }
            }
        }
    }

    /// What decides which events this contract projects, and how: the whole registry.
    pub fn fingerprint(&self) -> String {
        sha256_hex(&jcs(&self.registry).expect("a registry is finite"))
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
        let number = |key: &str| spec.get(key).and_then(Num::from_value);
        Ok(Code {
            value,
            units: units.map(|(u, f)| (u.clone(), Num::from_value(f))).collect(),
            values: strings("values").collect(),
            pattern,
            minimum: number("minimum"),
            maximum: number("maximum"),
            exclusive_minimum: number("exclusive_minimum"),
            on: strings("on").collect(),
        })
    }

    fn factor(&self, unit: &str) -> Option<Num> {
        self.units.iter().find(|(u, _)| u == unit).and_then(|(_, f)| f.clone())
    }
}

/// Whether the event is of a later schema_version: kept and relayed, never applied (except an erase).
pub fn later(event: &Value) -> bool {
    matches!(event.get("schema_version").and_then(Num::from_value), Some(Num::Int(v)) if v > SCHEMA_VERSION.into())
}

/// A shipped schema document by its file name, such as `sync.schema.json`.
pub(crate) fn shipped_schema(name: &str) -> Value {
    let found = SCHEMAS.iter().map(|s| serde_json::from_str::<Value>(s).unwrap());
    found.into_iter().find(|s| s["$id"].as_str().is_some_and(|id| id.ends_with(name))).unwrap()
}

/// Why a sync protocol message (a `$defs` entry of sync.schema.json, such as plan_window) is malformed.
pub fn sync_errors(definition: &str, document: &Value) -> Vec<String> {
    let errors = validator(&format!("sync.schema.json#/$defs/{definition}")).iter_errors(document);
    errors.map(|e| format!("{}: {e}", place(&e, "message"))).collect()
}

/// A validator for a shipped schema, or a definition in one, such as `event.schema.json#/$defs/later`.
fn validator(target: &str) -> &'static Validator {
    static PREPARED: OnceLock<Registry<'static>> = OnceLock::new();
    static BUILT: Mutex<BTreeMap<String, &'static Validator>> = Mutex::new(BTreeMap::new());
    let registry =
        PREPARED.get_or_init(|| prepare(SCHEMAS.iter().map(|s| serde_json::from_str(s).unwrap()).collect()).unwrap());
    let mut built = BUILT.lock().unwrap();
    built.entry(target.to_string()).or_insert_with(|| Box::leak(Box::new(build(registry, target).unwrap())))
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
    if kind == "planned_session" {
        for block in items(get(p, "blocks")?.unwrap_or(&json!([])))? {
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
        Key::of(&p["code"])?;
        let m: Map<String, Value> =
            ["value", "min", "max", "unit"].iter().filter_map(|k| Some((k.to_string(), p.get(*k)?.clone()))).collect();
        out.push((p["code"].clone(), Value::Object(m)));
    }
    Ok(out)
}

/// `v.get(key)`, which only a dict has.
fn get<'a>(v: &'a Value, key: &str) -> Read<Option<&'a Value>> {
    v.as_object().map(|o| o.get(key)).ok_or(Unreadable)
}

/// `v[key]`, which a dict must hold.
fn index<'a>(v: &'a Value, key: &str) -> Read<&'a Value> {
    get(v, key)?.ok_or(Unreadable)
}

/// `v or {}`.
fn or_empty(v: Option<&Value>) -> &Value {
    static EMPTY: OnceLock<Value> = OnceLock::new();
    match v {
        Some(v) if truthy(v) => v,
        _ => EMPTY.get_or_init(|| json!({})),
    }
}

pub(crate) fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => Num::of(n) != Num::Int(0.into()),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// What `for x in v` gives, where every caller then reads x as a dict: a list's items. An empty dict
/// or string gives nothing; any other value can't be read.
pub(crate) fn items(v: &Value) -> Read<&[Value]> {
    match v {
        Value::Array(a) => Ok(a),
        Value::Object(o) if o.is_empty() => Ok(&[]),
        Value::String(s) if s.is_empty() => Ok(&[]),
        _ => Err(Unreadable),
    }
}

/// A unit as a dict key: a string, nothing (a key no registry has), or unreadable (not hashable).
fn unit(v: &Value) -> Read<Option<&str>> {
    Key::of(v).map(|_| v.as_str())
}

/// A value as Python hashes it, where 1, 1.0 and true are the same key.
#[derive(Debug, PartialEq, Eq)]
enum Key<'a> {
    Null,
    Num(Num),
    Str(&'a str),
}

impl<'a> Key<'a> {
    fn of(v: &'a Value) -> Read<Key<'a>> {
        match v {
            Value::Null => Ok(Key::Null),
            Value::Bool(b) => Ok(Key::Num(Num::Int(u8::from(*b).into()))),
            Value::Number(n) => Ok(Key::Num(Num::of(n))),
            Value::String(s) => Ok(Key::Str(s)),
            _ => Err(Unreadable),
        }
    }
}

/// An RFC 3339 timestamp, as microseconds since the Unix epoch (Python keeps no finer digits).
pub(crate) fn instant(v: &Value) -> Read<i64> {
    moment(v).map(|m| m.micros)
}

/// An RFC 3339 timestamp and the offset it's written in.
pub(crate) fn moment(v: &Value) -> Read<Moment> {
    let s = v.as_str().ok_or(Unreadable)?;
    let (day, rest) = s.split_at_checked(10).ok_or(Unreadable)?;
    let days = date(day).ok_or(Unreadable)?;
    let b = rest.as_bytes();
    if b.len() < 10 || b[0] != b'T' || b[3] != b':' || b[6] != b':' {
        return Err(Unreadable);
    }
    let (h, m, sec) = (digits(&b[1..3], 23)?, digits(&b[4..6], 59)?, digits(&b[7..9], 59)?);
    let mut micros = 0;
    let mut i = 9;
    if b[i] == b'.' {
        let n = b[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
        if !(1..=9).contains(&n) {
            return Err(Unreadable);
        }
        micros = format!("{:0<6}", std::str::from_utf8(&b[i + 1..i + 1 + n.min(6)]).unwrap()).parse().unwrap();
        i += 1 + n;
    }
    let offset = match &b[i..] {
        b"Z" => 0,
        [sign @ (b'+' | b'-'), oh @ .., b':', _, _] if oh.len() == 2 => {
            let minutes = digits(oh, 23)? * 60 + digits(&b[b.len() - 2..], 59)?;
            if *sign == b'+' { minutes } else { -minutes }
        }
        _ => return Err(Unreadable),
    };
    let since_0001 = ((days * 24 + h) * 60 + m - offset) * 60_000_000 + sec * 1_000_000 + micros;
    Ok(Moment { micros: since_0001 - UNIX_EPOCH_DAYS * 86_400_000_000, offset_minutes: offset as i32 })
}

/// 1970-01-01, in days since 0001-01-01.
const UNIX_EPOCH_DAYS: i64 = 719_162;

/// A `YYYY-MM-DD` day that exists, as days since 0001-01-01.
fn date(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let (y, m, d) = (digits(&b[..4], 9999).ok()?, digits(&b[5..7], 12).ok()?, digits(&b[8..10], 31).ok()?);
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let length = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if y < 1 || m < 1 || d < 1 || d > length[(m - 1) as usize] {
        return None;
    }
    let before = (y - 1) * 365 + (y - 1) / 4 - (y - 1) / 100 + (y - 1) / 400;
    Some(before + length[..(m - 1) as usize].iter().sum::<i64>() + d - 1)
}

fn digits(b: &[u8], max: i64) -> Read<i64> {
    if !b.iter().all(u8::is_ascii_digit) {
        return Err(Unreadable);
    }
    let n = b.iter().fold(0, |n, d| n * 10 + i64::from(d - b'0'));
    if n > max { Err(Unreadable) } else { Ok(n) }
}

/// A value as Python's `str` writes it.
pub(crate) fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        _ => repr(v),
    }
}

/// A value as Python's `repr` writes it, taking every character but a control character as printable.
pub(crate) fn repr(v: &Value) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        Value::Number(n) => match Num::of(n) {
            Num::Int(i) => i.to_string(),
            Num::Float(x) if x.is_infinite() => if x > 0.0 { "inf" } else { "-inf" }.into(),
            Num::Float(x) => float_repr(x),
        },
        Value::String(s) => {
            let quote = if s.contains('\'') && !s.contains('"') { '"' } else { '\'' };
            let mut out = String::from(quote);
            for c in s.chars() {
                match c {
                    '\\' => out.push_str("\\\\"),
                    '\n' => out.push_str("\\n"),
                    '\r' => out.push_str("\\r"),
                    '\t' => out.push_str("\\t"),
                    c if c == quote => out.extend(['\\', c]),
                    c if c.is_control() => out.push_str(&format!("\\x{:02x}", c as u32)),
                    c => out.push(c),
                }
            }
            out.push(quote);
            out
        }
        Value::Array(a) => format!("[{}]", a.iter().map(repr).collect::<Vec<_>>().join(", ")),
        Value::Object(o) => {
            let pairs = o.iter().map(|(k, v)| format!("{}: {}", repr(&Value::String(k.clone())), repr(v)));
            format!("{{{}}}", pairs.collect::<Vec<_>>().join(", "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_and_instants_read_as_python_reads_them() {
        assert_eq!(date("0001-01-01"), Some(0));
        assert_eq!(date("2024-02-29"), Some(738_944));
        assert_eq!(date("2026-02-29"), None);
        assert_eq!(date("0000-01-01"), None);
        let at = |s: &str| instant(&json!(s));
        assert_eq!(at("2026-01-01T01:00:00+01:00"), at("2026-01-01T00:00:00Z"));
        assert_eq!(at("2026-01-01T00:00:00.1234569Z"), at("2026-01-01T00:00:00.123456Z"));
        assert!(at("2026-01-01T00:00:00.1Z").unwrap() > at("2026-01-01T00:00:00Z").unwrap());
        for bad in ["2026-01-01T00:00:00", "2026-01-01T24:00:00Z", "2026-01-01T00:00:00.Z", "2026-01-01T00:00:00+1:00"]
        {
            assert_eq!(at(bad), Err(Unreadable), "{bad}");
        }
    }

    #[test]
    fn values_print_as_python_prints_them() {
        let v = json!([null, true, 1.5, 2, "it's", {"a": "\n"}]);
        assert_eq!(text(&v), r#"[None, True, 1.5, 2, "it's", {'a': '\n'}]"#);
    }

    #[test]
    fn a_contract_checks_events_against_its_own_schemas() {
        let effort = json!({
            "id": PLACEHOLDER_ID, "schema_version": 1, "op": "put", "kind_version": 1,
            "record": {"kind": "effort", "id": PLACEHOLDER_ID}, "hlc": "0000000000000-000000",
            "ts": "2026-01-01T00:00:00Z", "device_id": "check", "actor": {"kind": "human", "id": "check"}, "prev": [],
            "payload": {"activity_id": "row", "time": {"start": "2026-01-01T00:00:00Z"}, "x_new_field": 1},
        });
        let shipped = Contract::shipped();
        assert!(shipped.check(&effort).is_err());
        let mut schemas: Vec<Value> = SCHEMAS.iter().map(|s| serde_json::from_str(s).unwrap()).collect();
        schemas[1]["$defs"]["effort"]["properties"]["x_new_field"] = json!({"type": "integer"});
        let newer = Contract::with_schemas(shipped.registry().clone(), schemas).unwrap();
        assert_eq!(newer.check(&effort), Ok(()));
    }
}
