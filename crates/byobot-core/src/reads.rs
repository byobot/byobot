//! Reads for people and agents: lists of records, swaps, the last times you did an activity, and the data guide.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use rusqlite::types::Value as SqlValue;
use serde_json::{Map, Value, json};

use crate::error::{Error, Result, invalid};
use crate::store::{Store, text};
use crate::time;

/// What each table, view and column means, for agents writing SQL.
pub fn guide() -> Result<&'static Value> {
    static GUIDE: OnceLock<std::result::Result<Value, String>> = OnceLock::new();
    match GUIDE.get_or_init(|| serde_json::from_str(include_str!("guide.json")).map_err(|e| e.to_string())) {
        Ok(guide) => Ok(guide),
        Err(e) => Err(Error::Store(format!("the guide isn't JSON: {e}"))),
    }
}

/// What `list` lists: (kind, table, the time column `since` and `until` bound, order). `workout` is each workout
/// once across you and your sources.
const LISTS: [(&str, &str, Option<&str>, &str); 11] = [
    ("activity", "activities", None, "name, id"),
    ("location", "locations", None, "name, id"),
    ("setting", "settings", None, "id"),
    ("plan", "plans", Some("starts_on"), "starts_on DESC, id"),
    ("planned_session", "planned_sessions", Some("start_ms"), "start_ms DESC, id"),
    ("session", "sessions", Some("start_ms"), "start_ms DESC, id"),
    ("effort", "efforts", Some("start_ms"), "start_ms DESC, id"),
    ("observation", "observations", Some("start_ms"), "start_ms DESC, id"),
    ("source_record", "source_records", None, "unixepoch(revised_at, 'subsec') DESC, id"),
    ("overlay", "overlays", None, "id"),
    ("workout", "workouts", Some("start_ms"), "start_ms DESC, id"),
];
const JSON_COLUMNS: [&str; 9] =
    ["tags", "equipment", "targets", "default_metrics", "resistance_curve", "value", "raw", "fields", "reference"];
const BRIEF_ACTIVITY: [&str; 9] =
    ["id", "name", "targets", "load_type", "equipment", "movement_type", "fatigue", "default_metrics", "library"];

/// Every kind `list` takes.
pub(crate) fn list_kinds() -> Vec<&'static str> {
    std::iter::once("event").chain(LISTS.iter().map(|l| l.0)).collect()
}

/// Each `list` filter and the kinds it fits.
pub(crate) fn filters() -> Vec<(&'static str, Vec<&'static str>)> {
    let timed: Vec<_> = LISTS.iter().filter(|l| l.2.is_some()).map(|l| l.0).chain(["event"]).collect();
    vec![
        ("id", list_kinds().into_iter().filter(|k| *k != "workout").collect()),
        ("type", vec!["event", "observation", "source_record"]),
        ("activity", vec!["effort"]),
        ("source", vec!["observation", "source_record", "workout"]),
        ("library", vec!["activity"]),
        ("muscle", vec!["activity"]),
        ("equipment", vec!["activity"]),
        ("since", timed.clone()),
        ("until", timed),
    ]
}

/// A column as JSON. Numbers are doubles, so REAL columns give back a whole number without a fraction, as
/// canonical JSON writes it.
pub(crate) fn json(v: SqlValue) -> Value {
    const EXACT: f64 = 9_007_199_254_740_992.0;
    match v {
        SqlValue::Integer(i) => i.into(),
        SqlValue::Real(f) if f.fract() == 0.0 && f.abs() <= EXACT => (f as i64).into(),
        SqlValue::Real(f) => f.into(),
        SqlValue::Text(t) => t.into(),
        SqlValue::Null | SqlValue::Blob(_) => Value::Null,
    }
}

/// The rows of `sql`, each as a JSON object.
pub(crate) fn objects(store: &Store, sql: &str, args: &[SqlValue]) -> Result<Vec<Map<String, Value>>> {
    Ok(store.rows(sql, args)?.into_iter().map(|r| r.into_iter().map(|(k, v)| (k, json(v))).collect()).collect())
}

/// A date bounds a local date; a timestamp bounds an instant, in Unix milliseconds.
fn bound(at: &str) -> Result<SqlValue> {
    if time::date(at).is_some() {
        return Ok(text(at));
    }
    match time::parse(at).and_then(time::Written::moment) {
        Some(m) => Ok(SqlValue::Integer(m.millis())),
        None => Err(invalid(format!("{} is not a date (YYYY-MM-DD) or a timestamp", Value::from(at)))),
    }
}

/// A metric row as reads show it: its value (or text), min, max and unit, where set.
fn metric(row: &Map<String, Value>) -> Map<String, Value> {
    let set = |k: &str| row.get(k).filter(|v| !v.is_null()).cloned();
    let mut m: Map<String, Value> =
        ["value", "min", "max", "unit"].into_iter().filter_map(|k| Some((k.to_string(), set(k)?))).collect();
    if let Some(t) = set("text") {
        m.insert("value".into(), t);
    }
    m
}

fn code(row: &Map<String, Value>) -> String {
    row["code"].as_str().unwrap_or_default().to_string()
}

/// A record's metrics by code, for the record itself or one part of it.
pub(crate) fn metrics(store: &Store, kind: &str, rid: &str, part: &str) -> Result<Map<String, Value>> {
    let sql = "SELECT code, value, min, max, unit, text FROM metrics \
               WHERE owner_kind = ? AND owner_id = ? AND part_id = ? ORDER BY code";
    let rows = objects(store, sql, &[text(kind), text(rid), text(part)])?;
    Ok(rows.iter().map(|r| (code(r), metric(r).into())).collect())
}

/// A workout's metrics by code, each with the record it came from.
pub(crate) fn workout_metrics(store: &Store, workout: &str) -> Result<Map<String, Value>> {
    let sql = "SELECT * FROM workout_metrics WHERE workout_id = ? ORDER BY code";
    let mut out = Map::new();
    for r in objects(store, sql, &[text(workout)])? {
        let mut m = metric(&r);
        m.insert("from".into(), json!({"kind": r["from_kind"], "id": r["from_id"]}));
        out.insert(code(&r), m.into());
    }
    Ok(out)
}

fn arg<'a>(filters: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    filters.get(name).and_then(Value::as_str)
}

struct Where {
    clauses: Vec<String>,
    args: Vec<SqlValue>,
}

impl Where {
    /// `clause`, with `value` for each of its `times` placeholders, when the filter was given.
    fn add(&mut self, clause: &str, value: Option<&str>, times: usize) {
        if let Some(v) = value {
            self.clauses.push(clause.into());
            self.args.extend(std::iter::repeat_n(text(v), times));
        }
    }

    /// `since` and `until`: a date bounds the `day` column, both ends taking the day they name; a timestamp bounds
    /// the `instant` column if there is one, else its own date, with `until` before it.
    fn between(&mut self, filters: &Map<String, Value>, day: &str, instant: Option<&str>) -> Result<()> {
        for (name, op, on_day) in [("since", ">=", ">="), ("until", "<", "<=")] {
            let Some(at) = arg(filters, name) else { continue };
            let (column, value, op) = match (bound(at)?, instant) {
                (ms @ SqlValue::Integer(_), Some(column)) => (column, ms, op),
                (SqlValue::Integer(_), None) => (day, text(&at[..10]), op),
                (date, _) => (day, date, on_day),
            };
            self.clauses.push(format!("{column} {op} ?"));
            self.args.push(value);
        }
        Ok(())
    }
}

/// How `list` shows each record.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    /// The record's table row.
    Full,
    /// Only what picking an activity needs.
    Brief,
    /// Its id and current payload, as `log` and `edit` take it.
    Payload,
}

/// Records of one kind, newest first, filtered by every filter `list` takes.
pub fn list(store: &Store, kind: &str, filters: &Map<String, Value>, detail: Detail, limit: usize) -> Result<Value> {
    let f = |name| arg(filters, name);
    let mut w = Where { clauses: vec![], args: vec![] };
    let (sql, order) = if kind == "event" {
        w.add("kind = ?", f("type"), 1);
        w.add("id = ?", f("id"), 1);
        // ts keeps its writer's offset
        let instant = "CAST(round((julianday(ts) - 2440587.5) * 86400000) AS INTEGER)";
        w.between(filters, "substr(ts, 1, 10)", Some(instant))?;
        let sql = "SELECT seq, id, kind, record_id, op, hlc, ts, device_id, actor_kind, actor_id, actor_model, batch, \
                   reverts, reason, payload FROM events";
        (sql.to_string(), "seq DESC")
    } else {
        let &(_, table, time, order) = LISTS.iter().find(|l| l.0 == kind).ok_or_else(|| unknown(kind))?;
        w.add("id = ?", f("id"), 1);
        match kind {
            "observation" => w.add("code = ?", f("type"), 1),
            "source_record" => w.add("source_type = ?", f("type"), 1),
            "effort" => w.add("activity_id = ?", f("activity"), 1),
            _ => {}
        }
        if ["observation", "source_record"].contains(&kind) {
            w.add("source = ?", f("source"), 1);
        }
        if let Some(library) = filters.get("library").and_then(Value::as_bool) {
            w.clauses.push("library = ?".into());
            w.args.push(SqlValue::Integer(library.into()));
        }
        if kind == "workout" {
            let theirs = "id IN (SELECT workout_id FROM workout_items i JOIN source_records s ON s.id = i.id \
                          WHERE s.source = ?)";
            w.add(theirs, f("source"), 1);
        }
        if kind == "activity" {
            let works = "EXISTS (SELECT 1 FROM json_each(targets, '$.main') WHERE value = ? \
                         UNION ALL SELECT 1 FROM json_each(targets, '$.synergists') WHERE value = ?)";
            w.add(works, f("muscle"), 2);
            let kit = "(load_type = ? OR EXISTS (SELECT 1 FROM json_each(equipment) WHERE value = ?))";
            w.add(kit, f("equipment"), 2);
        }
        match time {
            Some("start_ms") => w.between(filters, "local_date", Some("start_ms"))?,
            Some(day) => w.between(filters, day, None)?,
            None => {}
        }
        (format!("SELECT * FROM {table}"), order)
    };
    let filter = if w.clauses.is_empty() { String::new() } else { format!(" WHERE {}", w.clauses.join(" AND ")) };
    w.args.push(SqlValue::Integer(limit.saturating_add(1).try_into().unwrap_or(i64::MAX)));
    let mut rows = objects(store, &format!("{sql}{filter} ORDER BY {order} LIMIT ?"), &w.args)?;
    let truncated = rows.len() > limit;
    rows.truncate(limit);
    let items = if detail == Detail::Payload {
        rows.iter().map(|row| written(store, kind, row["id"].as_str().unwrap_or_default())).collect::<Result<_>>()?
    } else {
        let newer = store.newer(kind)?;
        let brief = detail == Detail::Brief;
        rows.into_iter().map(|row| shape(store, kind, row, brief, &newer)).collect::<Result<Vec<_>>>()?
    };
    Ok(json!({"kind": kind, "count": items.len(), "truncated": truncated, "items": items}))
}

/// A record's id and current payload; a library activity you never changed is the library's.
fn written(store: &Store, kind: &str, rid: &str) -> Result<Value> {
    let mut item = json!({"id": rid});
    if let Some(record) = store.record(kind, rid)?.filter(|r| r.live) {
        item["payload"] = store.current(kind, rid)?.map_or(Value::Null, |e| e["payload"].clone());
        if record.conflict {
            item["conflict"] = true.into();
        }
    } else if let Some(shipped) = store.library.by_id().get(rid).filter(|_| kind == "activity") {
        item["payload"] = shipped.clone();
    }
    Ok(item)
}

fn unknown(kind: &str) -> Error {
    invalid(format!("can't list {}", Value::from(kind)))
}

fn parsed(v: &Value) -> Value {
    v.as_str().and_then(|s| serde_json::from_str(s).ok()).unwrap_or_else(|| v.clone())
}

fn shape(
    store: &Store,
    kind: &str,
    mut row: Map<String, Value>,
    brief: bool,
    newer: &BTreeSet<String>,
) -> Result<Value> {
    if row.get("id").and_then(Value::as_str).is_some_and(|id| newer.contains(id)) {
        // this record also holds a version a newer byobot wrote, which this one can't read
        row.insert("newer".into(), true.into());
    }
    for col in JSON_COLUMNS {
        if let Some(v) = row.get_mut(col) {
            *v = parsed(v);
        }
    }
    if kind == "event"
        && let Some(v) = row.get_mut("payload")
    {
        *v = parsed(v);
    }
    if kind == "activity" && brief {
        row.retain(|k, v| BRIEF_ACTIVITY.contains(&k.as_str()) && !v.is_null());
    }
    let id = row.get("id").and_then(Value::as_str).unwrap_or_default().to_string();
    if kind == "session" || kind == "effort" {
        row.insert("metrics".into(), metrics(store, kind, &id, "")?.into());
    }
    if kind == "session" {
        let efforts =
            objects(store, "SELECT id FROM efforts WHERE session_id = ? ORDER BY start_ms, id", &[text(&id)])?;
        row.insert("efforts".into(), efforts.into_iter().map(|mut e| e.remove("id").unwrap_or_default()).collect());
    }
    if kind == "planned_session" {
        row.insert("metrics".into(), metrics(store, kind, &id, "")?.into());
        let sql = "SELECT id, name, rounds FROM planned_blocks WHERE planned_session_id = ? ORDER BY position";
        let mut blocks = objects(store, sql, &[text(&id)])?;
        for block in &mut blocks {
            let bid = block["id"].as_str().unwrap_or_default().to_string();
            block.insert("metrics".into(), metrics(store, kind, &id, &bid)?.into());
            let sql = "SELECT id, activity_id, side, warmup FROM planned_efforts WHERE planned_session_id = ? AND block_id = ? \
                       ORDER BY position";
            let mut efforts = objects(store, sql, &[text(&id), text(&bid)])?;
            for effort in &mut efforts {
                let eid = effort["id"].as_str().unwrap_or_default().to_string();
                effort.insert("metrics".into(), metrics(store, kind, &id, &eid)?.into());
                warmup(effort);
            }
            block.insert("efforts".into(), efforts.into_iter().map(Value::Object).collect());
        }
        row.insert("blocks".into(), blocks.into_iter().map(Value::Object).collect());
    }
    if kind == "workout" {
        row.remove("id");
        row.insert("items".into(), workout_items(store, &id)?.into());
        row.insert("metrics".into(), workout_metrics(store, &id)?.into());
    }
    Ok(row.into())
}

/// Shows a warmup as the record writes it, `true`, and leaves the key out otherwise.
fn warmup(row: &mut Map<String, Value>) {
    if row.remove("warmup").is_some_and(|w| !w.is_null()) {
        row.insert("warmup".into(), true.into());
    }
}

/// The sessions and source records one workout is made of, each with its source.
pub(crate) fn workout_items(store: &Store, workout: &str) -> Result<Vec<Value>> {
    let sql = "SELECT i.kind, i.id, s.source FROM workout_items i LEFT JOIN source_records s \
               ON i.kind = 'source_record' AND s.id = i.id WHERE workout_id = ? ORDER BY i.kind, i.id";
    Ok(objects(store, sql, &[text(workout)])?.into_iter().map(Value::Object).collect())
}

/// The equipment at a location: the list you set by hand (the location's, else your default), the kit the
/// exercises planned or done there need, each with the activities that need it, and what you said it lacks.
pub(crate) struct Kit {
    pub by_hand: Option<BTreeSet<String>>,
    pub inferred: BTreeMap<String, BTreeSet<String>>,
    pub lacks: BTreeSet<String>,
}

impl Kit {
    /// What counts as there; None, with nothing known, means everything counts.
    fn counted(&self, store: &Store) -> Result<Option<BTreeSet<String>>> {
        let have: BTreeSet<String> = if self.by_hand.is_none() && self.inferred.is_empty() {
            if self.lacks.is_empty() {
                return Ok(None);
            }
            every_need(store)?
        } else {
            self.by_hand.iter().flatten().chain(self.inferred.keys()).cloned().collect()
        };
        Ok(Some(have.difference(&self.lacks).cloned().collect()))
    }
}

/// Activities planned at `location` in a session not skipped or cancelled, or done there and not skipped.
const DONE_OR_PLANNED_AT: &str = "SELECT id, load_type, equipment FROM activities WHERE id IN (\
    SELECT e.activity_id FROM efforts e LEFT JOIN sessions s ON s.id = e.session_id \
    WHERE coalesce(e.location_id, s.location_id) = ?1 AND e.status IS NOT 'skipped' \
    UNION SELECT p.activity_id FROM planned_efforts p JOIN planned_sessions ps ON ps.id = p.planned_session_id \
    WHERE ps.location_id = ?1 AND ps.status IS NOT 'skipped' AND ps.status IS NOT 'cancelled')";

/// Each activity's id and what it needs, from rows of id, load_type and equipment.
fn needed(rows: Vec<Map<String, Value>>) -> impl Iterator<Item = (String, Vec<String>)> {
    rows.into_iter().map(|mut a| {
        a["equipment"] = parsed(&a["equipment"]);
        let id = a["id"].as_str().unwrap_or_default().to_string();
        (id, needs(&Value::Object(a)))
    })
}

/// Everything any activity needs.
fn every_need(store: &Store) -> Result<BTreeSet<String>> {
    let rows = objects(store, "SELECT id, load_type, equipment FROM activities", &[])?;
    Ok(needed(rows).flat_map(|(_, n)| n).collect())
}

fn strings(v: &Value) -> Option<BTreeSet<String>> {
    v.as_array().map(|a| a.iter().filter_map(|e| e.as_str().map(String::from)).collect())
}

pub(crate) fn kit(store: &Store, location: Option<&str>) -> Result<Kit> {
    let mut kit = Kit { by_hand: None, inferred: BTreeMap::new(), lacks: BTreeSet::new() };
    if let Some(location) = location {
        let found =
            store.current("location", location)?.ok_or_else(|| Error::NotFound(format!("no location {location}")))?;
        kit.by_hand = strings(&found["payload"]["equipment"]);
        kit.lacks = strings(&found["payload"]["lacks"]).unwrap_or_default();
        for (id, needs) in needed(objects(store, DONE_OR_PLANNED_AT, &[text(location)])?) {
            for item in needs {
                kit.inferred.entry(item).or_default().insert(id.clone());
            }
        }
    }
    if kit.by_hand.is_none() {
        let rows = objects(store, "SELECT value FROM settings WHERE id = 'equipment'", &[])?;
        kit.by_hand = rows.first().and_then(|r| strings(&parsed(&r["value"])));
    }
    Ok(kit)
}

/// The equipment at `location`, else your default: what counts, what you set by hand, what the exercises planned or
/// done there need and what you said it lacks.
pub fn equipment_list(store: &Store, location: Option<&str>) -> Result<Value> {
    let kit = kit(store, location)?;
    let inferred: Vec<Value> =
        kit.inferred.iter().map(|(item, from)| json!({"equipment": item, "activities": from})).collect();
    Ok(json!({"location_id": location, "equipment": kit.counted(store)?, "by_hand": kit.by_hand,
        "inferred": inferred, "lacks": kit.lacks}))
}

/// Swaps for `activity`, ranked by the equipment at `location`, else your default.
pub fn swap_list(store: &Store, activity: &str, location: Option<&str>, limit: usize) -> Result<Value> {
    let sql = "SELECT id, name, tags, targets, load_type, equipment FROM activities ORDER BY id";
    let library: Vec<(String, Value)> = objects(store, sql, &[])?
        .into_iter()
        .map(|mut a| {
            for col in ["tags", "targets", "equipment"] {
                a[col] = parsed(&a[col]);
            }
            (a["id"].as_str().unwrap_or_default().to_string(), Value::Object(a))
        })
        .collect();
    if !library.iter().any(|(id, _)| id == activity) {
        return Err(Error::NotFound(format!("no activity {activity}")));
    }
    let have = kit(store, location)?.counted(store)?;
    let items: Vec<Value> = alternatives(activity, &library, have.as_ref(), limit)
        .into_iter()
        .map(|s| {
            let mut item: Map<String, Value> = ["id", "name", "targets", "load_type", "equipment"]
                .iter()
                .filter(|k| !s.activity[**k].is_null())
                .map(|k| (k.to_string(), s.activity[*k].clone()))
                .collect();
            item.insert("score".into(), s.score.into());
            item.insert("missing_equipment".into(), s.missing_equipment.into());
            item.into()
        })
        .collect();
    Ok(json!({"activity_id": activity, "location_id": location, "equipment": have, "count": items.len(),
        "items": items}))
}

/// Swaps stay the kind of the original; an activity with no kind tagged is strength.
const SWAP_KINDS: [&str; 5] = ["strength", "cardio", "conditioning", "mobility", "core"];

#[derive(Debug, Clone, PartialEq)]
pub struct Swap<'a> {
    pub id: &'a str,
    pub activity: &'a Value,
    pub score: f64,
    pub missing_equipment: Vec<String>,
}

fn names<'a>(v: &'a Value, key: &str) -> BTreeSet<&'a str> {
    v[key].as_array().into_iter().flatten().filter_map(Value::as_str).collect()
}

fn kinds(activity: &Value) -> BTreeSet<&str> {
    let kinds: BTreeSet<&str> = names(activity, "tags").into_iter().filter(|t| SWAP_KINDS.contains(t)).collect();
    if kinds.is_empty() { BTreeSet::from(["strength"]) } else { kinds }
}

/// The kit it needs, and its load type when that is equipment itself, such as a barbell.
fn needs(activity: &Value) -> Vec<String> {
    let load = activity["load_type"].as_str().filter(|l| crate::library::equipment().iter().any(|e| e == l));
    let kit = activity["equipment"].as_array().into_iter().flatten().filter_map(Value::as_str);
    load.into_iter().chain(kit).map(String::from).collect()
}

/// Swaps ranked by the muscles they share and the equipment you have, as the app ranks them: activities that work
/// the same muscles as `original`, the ones you have the equipment for first. `equipment` None
/// means you have everything.
pub fn alternatives<'a>(
    original: &str,
    library: &'a [(String, Value)],
    equipment: Option<&BTreeSet<String>>,
    limit: usize,
) -> Vec<Swap<'a>> {
    let Some((_, o)) = library.iter().find(|(id, _)| id == original) else { return vec![] };
    let (p, s) = (names(&o["targets"], "main"), names(&o["targets"], "synergists"));
    let kind = kinds(o);
    let mut out = vec![];
    for (id, c) in library {
        let (cp, cs) = (names(&c["targets"], "main"), names(&c["targets"], "synergists"));
        if id == original || p.is_disjoint(&cp) || kind.is_disjoint(&kinds(c)) {
            continue;
        }
        let shared = 3 * p.intersection(&cp).count();
        let support = p.intersection(&cs).count() + s.intersection(&cp).count();
        let penalty = 1.5 * cp.difference(&p).count() as f64 + p.difference(&cp).count() as f64;
        let score = (shared + support) as f64 + 0.5 * s.intersection(&cs).count() as f64 - penalty;
        if score <= 0.0 {
            continue;
        }
        let missing =
            equipment.map_or_else(Vec::new, |have| needs(c).into_iter().filter(|n| !have.contains(n)).collect());
        out.push(Swap { id, activity: c, score, missing_equipment: missing });
    }
    let name = |a: &Swap| a.activity["name"].as_str().unwrap_or_default().to_string();
    out.sort_by(|a, b| {
        (!a.missing_equipment.is_empty())
            .cmp(&!b.missing_equipment.is_empty())
            .then(b.score.total_cmp(&a.score))
            .then_with(|| name(a).cmp(&name(b)))
    });
    out.truncate(limit);
    out
}

/// The last `limit` times you did `activity`, newest first: one session's sets, or a set logged without one. Sets with
/// a load compare only within one location, so with `location` only sets there come back; with none there, the
/// latest anywhere, marked elsewhere.
pub(crate) fn effort_history(store: &Store, filters: &Map<String, Value>, limit: usize) -> Result<Value> {
    let activity = arg(filters, "activity").unwrap_or_default();
    let location = arg(filters, "location");
    let mut w = Where { clauses: vec!["e.activity_id = ?".into()], args: vec![text(activity)] };
    w.between(filters, "e.local_date", Some("e.start_ms"))?;
    let sql = format!(
        "SELECT e.id, e.session_id, coalesce(e.location_id, s.location_id) AS location_id, e.started_at, \
         e.local_date, e.start_ms, e.side, e.warmup, e.planned_session_id, e.planned_effort_id FROM efforts e \
         LEFT JOIN sessions s ON s.id = e.session_id WHERE {} ORDER BY e.start_ms, e.id",
        w.clauses.join(" AND ")
    );
    let mut sets = objects(store, &sql, &w.args)?;
    if sets.is_empty() && objects(store, "SELECT 1 FROM activities WHERE id = ?", &[text(activity)])?.is_empty() {
        return Err(Error::NotFound(format!("no activity {activity}")));
    }
    for set in &mut sets {
        let id = set["id"].as_str().unwrap_or_default().to_string();
        set.insert("metrics".into(), metrics(store, "effort", &id, "")?.into());
        warmup(set);
    }
    let mut elsewhere = false;
    if let Some(location) = location
        && sets.iter().any(|s| s["metrics"].get("load").or(s["metrics"].get("assistance")).is_some())
    {
        let here: Vec<_> = sets.iter().filter(|s| s["location_id"] == location).cloned().collect();
        if here.is_empty() {
            elsewhere = !sets.is_empty();
        } else {
            sets = here;
        }
    }
    let mut times: BTreeMap<String, Vec<Map<String, Value>>> = BTreeMap::new();
    for set in sets {
        let key = set["session_id"].as_str().or(set["id"].as_str()).unwrap_or_default().to_string();
        times.entry(key).or_default().push(set);
    }
    let mut times: Vec<_> = times.into_values().collect();
    let last = |t: &Vec<Map<String, Value>>| (t[t.len() - 1]["start_ms"].as_i64(), t[t.len() - 1]["id"].to_string());
    times.sort_by_key(|t| std::cmp::Reverse(last(t)));
    times.truncate(limit);
    let times: Vec<Value> = times
        .into_iter()
        .map(|t| {
            let latest = &t[t.len() - 1];
            let head = json!({"date": latest["local_date"], "session_id": latest["session_id"],
                "location_id": latest["location_id"]});
            let sets: Vec<Value> = t
                .iter()
                .map(|r| {
                    let kept = r.iter().filter(|(k, v)| {
                        !["session_id", "local_date", "start_ms"].contains(&k.as_str()) && !v.is_null()
                    });
                    Value::Object(kept.map(|(k, v)| (k.clone(), v.clone())).collect())
                })
                .collect();
            let mut out = head;
            out["sets"] = sets.into();
            out
        })
        .collect();
    Ok(json!({"activity_id": activity, "location_id": location, "elsewhere": elsewhere, "times": times}))
}
