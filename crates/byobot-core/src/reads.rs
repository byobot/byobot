//! Reads for people and agents: lists of records, swaps, the last times you did an activity, and the data guide.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use rusqlite::types::Value as SqlValue;
use serde_json::{Map, Value, json};

use crate::store::{Error, Result, Store};
use crate::swaps;
use crate::time;

/// What each table, view and column means, for agents writing SQL.
pub fn guide() -> &'static Value {
    static GUIDE: OnceLock<Value> = OnceLock::new();
    GUIDE.get_or_init(|| serde_json::from_str(include_str!("guide.json")).expect("the guide is JSON"))
}

/// What `list` lists: (kind, table, the time column `since` and `until` bound, order). `workouts` is each workout
/// once across you and your sources.
const LISTS: [(&str, &str, Option<&str>, &str); 11] = [
    ("activity", "activities", None, "name, id"),
    ("location", "locations", None, "name, id"),
    ("setting", "settings", None, "id"),
    ("plan", "plans", Some("starts_on"), "starts_on DESC, id"),
    ("planned_session", "planned_sessions", Some("scheduled_on"), "scheduled_on DESC, id"),
    ("session", "sessions", Some("start_ms"), "start_ms DESC, id"),
    ("effort", "efforts", Some("start_ms"), "start_ms DESC, id"),
    ("observation", "observations", Some("start_ms"), "start_ms DESC, id"),
    ("source_record", "source_records", None, "revised_at DESC, id"),
    ("overlay", "overlays", None, "id"),
    ("workouts", "occurrences", Some("start_ms"), "start_ms DESC, id"),
];
const JSON_COLUMNS: [&str; 8] =
    ["tags", "equipment", "targets", "default_metrics", "resistance_curve", "value", "raw", "fields"];
const BRIEF_ACTIVITY: [&str; 9] =
    ["id", "name", "targets", "load_type", "equipment", "movement_type", "fatigue", "default_metrics", "source"];

/// Every kind `list` takes.
pub fn list_kinds() -> Vec<&'static str> {
    std::iter::once("events").chain(LISTS.iter().map(|l| l.0)).collect()
}

/// Each `list` filter and the kinds it fits.
pub fn filters() -> Vec<(&'static str, Vec<&'static str>)> {
    let timed: Vec<_> = LISTS.iter().filter(|l| l.2.is_some()).map(|l| l.0).chain(["events"]).collect();
    vec![
        ("id", list_kinds().into_iter().filter(|k| *k != "workouts").collect()),
        ("type", vec!["events", "observation", "source_record"]),
        ("activity", vec!["effort"]),
        ("source", vec!["activity", "observation", "source_record", "workouts"]),
        ("muscle", vec!["activity"]),
        ("equipment", vec!["activity"]),
        ("since", timed.clone()),
        ("until", timed),
    ]
}

pub(crate) fn json(v: SqlValue) -> Value {
    match v {
        SqlValue::Integer(i) => i.into(),
        SqlValue::Real(f) => f.into(),
        SqlValue::Text(t) => t.into(),
        SqlValue::Null | SqlValue::Blob(_) => Value::Null,
    }
}

/// The rows of `sql`, each as a JSON object.
pub(crate) fn objects(store: &Store, sql: &str, args: &[SqlValue]) -> Result<Vec<Map<String, Value>>> {
    Ok(store.rows(sql, args)?.into_iter().map(|r| r.into_iter().map(|(k, v)| (k, json(v))).collect()).collect())
}

fn text(s: &str) -> SqlValue {
    SqlValue::Text(s.into())
}

/// A date bounds a local date; a timestamp bounds an instant, in Unix milliseconds.
fn bound(at: &str) -> Result<SqlValue> {
    if at.len() == 10 && time::date(at).is_some() {
        return Ok(text(at));
    }
    match time::parse(at).and_then(time::Written::moment) {
        Some(m) => Ok(SqlValue::Integer(m.millis())),
        None => Err(Error::Invalid(format!("{} is not a date (YYYY-MM-DD) or a timestamp", Value::from(at)))),
    }
}

/// A record's metrics by code, for the record itself or one part of it.
pub fn metrics(store: &Store, kind: &str, rid: &str, part: &str) -> Result<Map<String, Value>> {
    let sql = "SELECT code, value, min, max, unit, text, overlay_id FROM metrics \
               WHERE owner_kind = ? AND owner_id = ? AND part_id = ? ORDER BY code";
    let mut out = Map::new();
    for mut r in objects(store, sql, &[text(kind), text(rid), text(part)])? {
        let code = r.remove("code").unwrap_or_default().as_str().unwrap_or_default().to_string();
        let mut m: Map<String, Value> = ["value", "min", "max", "unit"]
            .iter()
            .filter(|k| !r[**k].is_null())
            .map(|k| (k.to_string(), r[*k].clone()))
            .collect();
        if !r["text"].is_null() {
            m.insert("value".into(), r["text"].clone());
        }
        if r["overlay_id"].as_str().is_some_and(|o| !o.is_empty()) {
            m.insert("corrected_by".into(), r["overlay_id"].clone());
        }
        out.insert(code, m.into());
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

    /// `since` and `until`: a date bounds the `day` column; a timestamp bounds the `instant` column if there is one,
    /// else its own date.
    fn between(&mut self, filters: &Map<String, Value>, day: &str, instant: Option<&str>) -> Result<()> {
        for (name, op) in [("since", ">="), ("until", "<")] {
            let Some(at) = arg(filters, name) else { continue };
            let (column, value) = match (bound(at)?, instant) {
                (ms @ SqlValue::Integer(_), Some(column)) => (column, ms),
                (SqlValue::Integer(_), None) => (day, text(&at[..10])),
                (date, _) => (day, date),
            };
            self.clauses.push(format!("{column} {op} ?"));
            self.args.push(value);
        }
        Ok(())
    }
}

/// Records of one kind, newest first, filtered by every filter `list` takes; `brief` keeps only what picking an
/// activity needs.
pub fn list(store: &Store, kind: &str, filters: &Map<String, Value>, brief: bool, limit: usize) -> Result<Value> {
    let f = |name| arg(filters, name);
    let mut w = Where { clauses: vec![], args: vec![] };
    let (sql, order) = if kind == "events" {
        w.add("kind = ?", f("type"), 1);
        w.add("id = ?", f("id"), 1);
        // ts keeps its writer's offset
        let instant = "CAST(round((julianday(ts) - 2440587.5) * 86400000) AS INTEGER)";
        w.between(filters, "substr(ts, 1, 10)", Some(instant))?;
        let sql = "SELECT seq, id, kind, record_id, op, hlc, ts, device_id, actor_kind, actor_id, actor_model, batch, \
                   reverts, payload FROM events";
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
        if ["observation", "source_record", "activity"].contains(&kind) {
            w.add("source = ?", f("source"), 1);
        }
        if kind == "workouts" {
            let theirs = "id IN (SELECT occurrence_id FROM occurrence_items i JOIN source_records s ON s.id = i.id \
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
    let newer: BTreeSet<String> = match kind {
        "events" | "workouts" => BTreeSet::new(),
        _ => store.newer(kind)?.into_iter().map(|(_, id)| id).collect(),
    };
    let items = rows.into_iter().map(|row| shape(store, kind, row, brief, &newer)).collect::<Result<Vec<_>>>()?;
    Ok(json!({"kind": kind, "count": items.len(), "truncated": truncated, "items": items}))
}

fn unknown(kind: &str) -> Error {
    Error::Invalid(format!("can't list {}", Value::from(kind)))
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
        if kind != "observation" || col != "value" {
            if let Some(v) = row.get_mut(col) {
                *v = parsed(v);
            }
        }
    }
    if kind == "events" {
        if let Some(v) = row.get_mut("payload") {
            *v = parsed(v);
        }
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
            let sql = "SELECT id, activity_id, side FROM planned_efforts WHERE planned_session_id = ? AND block_id = ? \
                       ORDER BY position";
            let mut efforts = objects(store, sql, &[text(&id), text(&bid)])?;
            for effort in &mut efforts {
                let eid = effort["id"].as_str().unwrap_or_default().to_string();
                effort.insert("metrics".into(), metrics(store, kind, &id, &eid)?.into());
            }
            block.insert("efforts".into(), efforts.into_iter().map(Value::Object).collect());
        }
        row.insert("blocks".into(), blocks.into_iter().map(Value::Object).collect());
    }
    if kind == "workouts" {
        row.remove("id");
        row.insert("items".into(), occurrence_items(store, &id)?.into());
        let mut found = Map::new();
        for m in objects(store, "SELECT * FROM occurrence_metrics WHERE occurrence_id = ? ORDER BY code", &[text(&id)])?
        {
            let mut value: Map<String, Value> = ["value", "unit"]
                .iter()
                .filter(|k| !m[**k].is_null())
                .map(|k| (k.to_string(), m[*k].clone()))
                .collect();
            if !m["text"].is_null() {
                value.insert("value".into(), m["text"].clone());
            }
            value.insert("from".into(), json!({"kind": m["from_kind"], "id": m["from_id"]}));
            found.insert(m["code"].as_str().unwrap_or_default().into(), value.into());
        }
        row.insert("metrics".into(), found.into());
    }
    Ok(row.into())
}

/// The sessions and source records one workout is made of, each with its source.
pub fn occurrence_items(store: &Store, occurrence: &str) -> Result<Vec<Value>> {
    let sql = "SELECT i.kind, i.id, s.source FROM occurrence_items i LEFT JOIN source_records s \
               ON i.kind = 'source_record' AND s.id = i.id WHERE occurrence_id = ? ORDER BY i.kind, i.id";
    Ok(objects(store, sql, &[text(occurrence)])?.into_iter().map(Value::Object).collect())
}

/// The equipment you have at a location, else your default; None means everything counts.
fn equipment(store: &Store, location: Option<&str>) -> Result<Option<Vec<String>>> {
    let list = |v: &Value| v.as_array().map(|a| a.iter().filter_map(|e| e.as_str().map(String::from)).collect());
    if let Some(location) = location {
        let found =
            store.current("location", location)?.ok_or_else(|| Error::NotFound(format!("no location {location}")))?;
        if let Some(have) = list(&found["payload"]["equipment"]) {
            return Ok(Some(have));
        }
    }
    let rows = objects(store, "SELECT value FROM settings WHERE id = 'equipment'", &[])?;
    Ok(rows.first().and_then(|r| list(&parsed(&r["value"]))))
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
    let have = equipment(store, location)?;
    let set: Option<BTreeSet<String>> = have.clone().map(BTreeSet::from_iter);
    let items: Vec<Value> = swaps::alternatives(activity, &library, set.as_ref(), limit)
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

/// The last `limit` times you did `activity`, newest first: one session's sets, or a set logged without one. Sets with
/// a load compare only within one location, so with `location` only sets there come back; with none there, the
/// latest anywhere, marked elsewhere.
pub fn effort_history(store: &Store, activity: &str, location: Option<&str>, limit: usize) -> Result<Value> {
    let sql = "SELECT e.id, e.session_id, coalesce(e.location_id, s.location_id) AS location_id, e.performed_at, \
               e.local_date, e.start_ms, e.side, e.planned_session_id, e.planned_effort_id FROM efforts e \
               LEFT JOIN sessions s ON s.id = e.session_id WHERE e.activity_id = ? ORDER BY e.start_ms, e.id";
    let mut sets = objects(store, sql, &[text(activity)])?;
    if sets.is_empty() && objects(store, "SELECT 1 FROM activities WHERE id = ?", &[text(activity)])?.is_empty() {
        return Err(Error::NotFound(format!("no activity {activity}")));
    }
    for set in &mut sets {
        let id = set["id"].as_str().unwrap_or_default().to_string();
        set.insert("metrics".into(), metrics(store, "effort", &id, "")?.into());
    }
    let mut elsewhere = false;
    if let Some(location) = location {
        if sets.iter().any(|s| s["metrics"].get("load").is_some()) {
            let here: Vec<_> = sets.iter().filter(|s| s["location_id"] == location).cloned().collect();
            if here.is_empty() {
                elsewhere = !sets.is_empty();
            } else {
                sets = here;
            }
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
