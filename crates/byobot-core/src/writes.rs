//! The writes behind the authoring commands. Each names the version it was made from as `prev`, so a version
//! written meanwhile stays a visible conflict.

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;
use jiff::tz::TimeZone;
use serde_json::{Map, Value, json};

use crate::canonical::same;
use crate::combine::Next;
use crate::contract::{instant, text, truthy};
use crate::error::{Error, Result, invalid};
use crate::library::Library;
use crate::live::{self, efforts_mut, put_or_take};
use crate::mappers;
use crate::plans;
use crate::query;
use crate::reads::{every_equipment, objects};
use crate::store::{Change, Store};
use crate::time::{self, Moment};

pub(crate) const AUTHORED: [&str; 8] =
    ["activity", "location", "setting", "plan", "planned_session", "session", "effort", "observation"];
const TIMED: [&str; 3] = ["session", "effort", "observation"];
const SCHEDULED: &str = "planned_session";
/// The kinds that hold blocks, whose parts have ids of their own.
pub(crate) const PLANNED: [&str; 2] = ["plan", SCHEDULED];

/// What remove, undo and resolve work on: every kind written by hand.
pub(crate) const TAKEN_BACK: [&str; 9] =
    ["activity", "location", "setting", "plan", "planned_session", "session", "effort", "observation", "overlay"];
/// An erased id can't be written again, so a setting never is.
pub(crate) const ERASABLE: [&str; 8] =
    ["activity", "location", "plan", "planned_session", "session", "effort", "observation", "source_record"];

fn taken_back(kind: &str) -> bool {
    TAKEN_BACK.contains(&kind)
}

fn erasable(kind: &str) -> bool {
    ERASABLE.contains(&kind)
}

/// RFC 7386: objects merge key by key, null removes a key, anything else replaces.
fn merge_patch(target: &Value, patch: &Value) -> Value {
    let Value::Object(patch) = patch else { return patch.clone() };
    let mut out = target.as_object().cloned().unwrap_or_else(Map::new);
    for (k, v) in patch {
        if v.is_null() {
            out.shift_remove(k);
        } else {
            let merged = merge_patch(out.get(k).unwrap_or(&Value::Null), v);
            out.insert(k.clone(), merged);
        }
    }
    Value::Object(out)
}

fn authored(kind: &str) -> Result<()> {
    if AUTHORED.contains(&kind) { Ok(()) } else { Err(invalid(format!("{kind} isn't written by hand"))) }
}

/// Your own activities are `x.` ids; a plain id is the library's, which yours may replace.
fn check_activity_id(library: &Library, rid: &str) -> Result<()> {
    if rid.starts_with("x.") || library.by_id().contains_key(rid) {
        return Ok(());
    }
    Err(invalid(format!("{rid} isn't a library activity; your own activities' ids start with x., as in x.{rid}")))
}

fn home_zone(store: &Store) -> Result<Option<TimeZone>> {
    let found = store.current("setting", "home_zone")?;
    let Some(name) = found.as_ref().and_then(|e| e["payload"]["value"].as_str()) else { return Ok(None) };
    let unknown = || invalid(format!("home_zone {name} isn't a time zone this byobot knows; set it again"));
    time::zone(name).map(Some).ok_or_else(unknown)
}

/// The zone the person is in: the home zone, else that of their last session. None leaves it to this machine's.
pub(crate) fn zone(store: &Store) -> Result<Option<TimeZone>> {
    if let Some(zone) = home_zone(store)? {
        return Ok(Some(zone));
    }
    let sql = "SELECT zone FROM sessions WHERE zone IS NOT NULL ORDER BY start_ms DESC, id LIMIT 1";
    let last = objects(store, sql, &[])?.pop();
    Ok(last.as_ref().and_then(|s| s["zone"].as_str()).and_then(time::zone))
}

/// Now where the person is.
pub(crate) fn here(store: &Store) -> Result<Moment> {
    let now = store.now();
    Ok(zone(store)?.map_or(now, |zone| now.seen_in(&zone)))
}

/// Today's date where the person is.
pub(crate) fn today(store: &Store) -> Result<Date> {
    here(store)?.date().ok_or_else(|| invalid("the clock is out of range"))
}

fn local(ts: &Value, zone: Option<&TimeZone>) -> Result<Value> {
    let Value::String(s) = ts else { return Ok(ts.clone()) };
    match time::local(s, zone) {
        Ok(made) => Ok(made.map_or_else(|| ts.clone(), Value::String)),
        Err(_) => Err(invalid(format!("{ts} is out of range"))),
    }
}

/// Times keep the offset they were written in: now, if none was given and the kind happens rather than is planned,
/// and the local one if it was left off. A planned day `before` already held stays as it was written.
fn timed(
    store: &mut Store,
    kind: &str,
    payload: Value,
    before: Option<&Value>,
    zone: Option<&TimeZone>,
) -> Result<Value> {
    let Value::Object(mut p) = payload else { return Ok(payload) };
    if kind == SCHEDULED {
        return Ok(Value::Object(times(store, p, before, zone)?));
    }
    if !TIMED.contains(&kind) {
        return Ok(Value::Object(p));
    }
    if kind == "observation" && !p.contains_key("modality") {
        p.insert("modality".into(), "self_reported".into());
    }
    if p.get("time").is_none_or(Value::is_null) {
        let start = store.now().stamp().map_err(|_| invalid("the clock is out of range"))?;
        p.insert("time".into(), json!({"start": start}));
        return Ok(Value::Object(p));
    }
    Ok(Value::Object(times(store, p, None, zone)?))
}

/// `fields` with a start and end left without an offset made local: in `zone`, else the home zone.
fn times(
    store: &Store,
    mut fields: Map<String, Value>,
    before: Option<&Value>,
    zone: Option<&TimeZone>,
) -> Result<Map<String, Value>> {
    let Some(Value::Object(t)) = fields.get("time") else { return Ok(fields) };
    let zone = zone.cloned().map_or_else(|| home_zone(store), |z| Ok(Some(z)))?;
    let mut out = Map::new();
    for (k, v) in t {
        let kept = before.is_some_and(|b| b["time"].get(k) == Some(v));
        let v = if !kept && (k == "start" || k == "end") { local(v, zone.as_ref())? } else { v.clone() };
        out.insert(k.clone(), v);
    }
    fields.insert("time".into(), Value::Object(out));
    Ok(fields)
}

/// The payload as a command writes it: times filled in, and held to the contract and the registry, except for
/// registry refusals `before` already held.
fn written(
    store: &mut Store,
    kind: &str,
    rid: &str,
    payload: Value,
    before: Option<&Value>,
    zone: Option<&TimeZone>,
) -> Result<Value> {
    let payload = timed(store, kind, payload, before, zone)?;
    let mut refused = store.contract.payload_errors(kind, &payload, Some(rid));
    refused.extend(too_large("", &payload));
    if let Some(before) = before.filter(|b| truthy(b)) {
        let held = [store.contract.refusals(kind, before), too_large("", before)].concat();
        refused.retain(|r| !held.contains(r));
    }
    if refused.is_empty() { Ok(payload) } else { Err(invalid(refused.join("; "))) }
}

/// Past this, 2^53, a whole number doesn't fit every reader, such as the iPhone app.
const LARGEST: f64 = 9_007_199_254_740_992.0;

/// A refusal for each number in `v` past `LARGEST`, with where it is.
fn too_large(at: &str, v: &Value) -> Vec<String> {
    match v {
        Value::Object(fields) => fields.iter().flat_map(|(k, v)| too_large(&format!("{at}/{k}"), v)).collect(),
        Value::Array(items) => items.iter().enumerate().flat_map(|(n, v)| too_large(&format!("{at}/{n}"), v)).collect(),
        Value::Number(n) if n.as_f64().is_some_and(|n| n.abs() > LARGEST) => vec![format!("{at}: {n} is too large")],
        _ => vec![],
    }
}

/// A record for `log` to create; without an id, it gets a new one.
#[derive(Debug, Clone)]
pub struct New {
    pub kind: String,
    pub id: Option<String>,
    pub payload: Value,
}

fn put(kind: &str, rid: &str, payload: Value, read: Option<&Value>) -> Change {
    Change {
        kind: kind.into(),
        id: rid.into(),
        op: "put".into(),
        payload: Some(payload),
        prev: from(read),
        ..Change::default()
    }
}

/// The `prev` of a write made from what `current` returned, none for a plan's day no one has written yet.
fn from(read: Option<&Value>) -> Option<Vec<String>> {
    Some(vec![read?["id"].as_str()?.into()])
}

fn one(mut written: Vec<Value>) -> Value {
    written.swap_remove(0)
}

/// What a plan or a planned session may name, and the table each is in.
const REFERENCED: [(&str, &str); 3] = [("activity", "activities"), ("location", "locations"), ("plan", "plans")];

/// The ids a plan or a planned session names, of each kind in `REFERENCED`.
fn named(p: &Value) -> [BTreeSet<&str>; 3] {
    let workouts = p["workouts"].as_array().into_iter().flatten();
    [
        live::efforts(p).filter_map(|e| e["activity_id"].as_str()).collect(),
        workouts.chain([p]).filter_map(|w| w["location_id"].as_str()).collect(),
        p["links"]["part_of"]
            .as_object()
            .filter(|l| l["kind"] == "plan")
            .and_then(|l| l["id"].as_str())
            .into_iter()
            .collect(),
    ]
}

/// The activities, locations and plan a plan or a planned session names must exist, or be written with it, or the app
/// can't show it. Those `before` already named are kept as they are.
fn check_references(store: &Store, changes: &[Change], before: Option<&Value>) -> Result<()> {
    let pending: BTreeSet<(&str, &str)> = changes.iter().map(|c| (c.kind.as_str(), c.id.as_str())).collect();
    let kept = before.map(named).unwrap_or_default();
    let mut wanted: [BTreeSet<&str>; 3] = Default::default();
    for p in changes.iter().filter(|c| PLANNED.contains(&c.kind.as_str())).filter_map(|c| c.payload.as_ref()) {
        for (w, found) in wanted.iter_mut().zip(named(p)) {
            w.extend(found);
        }
    }
    let mut errors = vec![];
    for (((kind, table), wanted), kept) in REFERENCED.into_iter().zip(wanted).zip(kept) {
        let ids: Vec<&str> =
            wanted.into_iter().filter(|i| !kept.contains(i) && !pending.contains(&(kind, *i))).collect();
        if ids.is_empty() {
            continue;
        }
        let known: Vec<String> = store
            .rows(&format!("SELECT id FROM {table}"), &[])?
            .into_iter()
            .filter_map(|mut r| match r.pop() {
                Some((_, rusqlite::types::Value::Text(id))) => Some(id),
                _ => None,
            })
            .collect();
        let names: Vec<&str> = known.iter().map(String::as_str).collect();
        for missing in ids.into_iter().filter(|i| !names.contains(i)) {
            let mut error = json!({"kind": kind, "id": query::shown(missing)});
            let close: Vec<&str> = query::closest(missing, &names).into_iter().take(3).collect();
            if !close.is_empty() {
                error["did_you_mean"] = json!(close);
            }
            errors.push(error);
        }
    }
    if errors.is_empty() {
        return Ok(());
    }
    Err(Error::Hinted("the plan names records that don't exist".into(), errors.into()))
}

/// What `log` writes for `records`, checked as `log` checks them: ids, times and a planned session's part ids filled
/// in, each payload held to the contract and the registry, then what planned sessions name, then that no id is in
/// use.
pub(crate) fn prepared(store: &mut Store, records: &[New]) -> Result<Vec<Change>> {
    let (mut changes, mut seen): (Vec<Change>, _) = (vec![], BTreeSet::new());
    let zone = records.iter().find(|r| r.kind == "setting" && r.id.as_deref() == Some("home_zone"));
    let zone = zone.and_then(|r| r.payload["value"].as_str()).and_then(time::zone);
    for (i, r) in records.iter().enumerate() {
        let at = |e| match e {
            Error::Invalid(m) if records.len() > 1 => invalid(format!("record {i}: {m}")),
            e => e,
        };
        authored(&r.kind).map_err(at)?;
        let rid = match r.id.as_deref().filter(|i| !i.is_empty()) {
            Some(rid) => rid.to_string(),
            None => store.new_record_id(&r.kind).map_err(at)?,
        };
        if !seen.insert((r.kind.clone(), rid.clone())) {
            return Err(invalid("one record twice in one log"));
        }
        if r.kind == "activity" {
            check_activity_id(&store.library, &rid).map_err(at)?;
        }
        if r.kind == SCHEDULED && plans::is_day(&rid) {
            return Err(at(invalid(format!("{rid} is an id of a plan's day; change the day with `edit`"))));
        }
        let payload = with_part_ids(&r.kind, &rid, r.payload.clone(), None);
        let payload = written(store, &r.kind, &rid, payload, None, zone.as_ref()).map_err(at)?;
        changes.push(Change { create: true, ..put(&r.kind, &rid, payload, None) });
    }
    check_references(store, &changes, None)?;
    for c in &changes {
        store.unused(&c.kind, &c.id)?;
    }
    let mut out = started(store, &changes)?;
    out.append(&mut changes);
    Ok(out)
}

/// The plan's days that `changes` start, each written as it stands, so later changes to the plan leave it as it was
/// asked for.
fn started(store: &Store, changes: &[Change]) -> Result<Vec<Change>> {
    let answered = |c: &Change| {
        let payload = c.payload.as_ref()?;
        let answers = payload["links"]["answers"].as_object().filter(|a| a["kind"] == SCHEDULED)?;
        let at = instant(&payload["time"]["start"]).ok().map(|micros| micros.div_euclid(1000));
        let location = payload["location_id"].as_str().map(String::from);
        Some((answers.get("id")?.as_str()?.to_string(), at, location))
    };
    let mut days: Vec<(String, Option<i64>, Option<String>)> = changes.iter().filter_map(answered).collect();
    days.sort();
    days.dedup_by(|b, a| a.0 == b.0);
    let mut out = vec![];
    for (id, at, location) in days {
        if let Some((current, payload)) = plans::to_start(store, &id, at, location)? {
            out.push(put(SCHEDULED, &id, payload, current.as_ref()));
        }
    }
    Ok(out)
}

/// Create records, all or none. An id already in use is refused, never overwritten.
pub fn log(store: &mut Store, actor: &Value, records: &[New]) -> Result<Vec<Value>> {
    let changes = prepared(store, records)?;
    store.write(actor, &changes)
}

fn overlay_id(store: &Store, effect: &str, target: &str) -> Result<String> {
    store.contract.derived("overlay", &json!([effect, "source_record", target])).map_err(|_| invalid("not JSON"))
}

/// An overlay's target: a source record there now, not erased or deleted by its source.
fn source_record(store: &Store, target: &str) -> Result<()> {
    if store.record("source_record", target)?.is_some_and(|f| f.erased) {
        return Err(Error::Conflict(format!("source_record {target} was erased")));
    }
    held(store, "source_record", target).map(drop)
}

fn overlay(
    store: &mut Store,
    actor: &Value,
    effect: &str,
    target: &str,
    body: Map<String, Value>,
    read: Option<&Value>,
) -> Result<Value> {
    let rid = overlay_id(store, effect, target)?;
    let mut payload = Map::new();
    payload.insert("effect".into(), effect.into());
    payload.insert("target".into(), json!({"kind": "source_record", "id": target}));
    payload.extend(body);
    let payload = Value::Object(payload);
    let refused = store.contract.refusals("overlay", &payload);
    if !refused.is_empty() {
        return Err(invalid(refused.join("; ")));
    }
    Ok(one(store.write(actor, &[put("overlay", &rid, payload, read)])?))
}

/// Use your values over a source record's, whatever it later revises. `fields` merge into earlier corrections; a
/// null takes one back.
pub fn correct(store: &mut Store, actor: &Value, target: &str, fields: &Map<String, Value>) -> Result<Value> {
    source_record(store, target)?;
    let found = store.current("overlay", &overlay_id(store, "correct", target)?)?;
    let before = found.as_ref().map_or(json!({}), |e| e["payload"]["fields"].clone());
    let Value::Object(merged) = merge_patch(&before, &Value::Object(fields.clone())) else {
        return Err(invalid("a correction isn't an object"));
    };
    let fields: Map<String, Value> = merged.into_iter().filter(|(_, v)| v != &json!({})).collect();
    if fields.is_empty() {
        return Err(invalid("nothing left to correct; remove the correction instead"));
    }
    let fields = times(store, fields, None, None)?;
    time_order(store, target, fields.get("time"))?;
    let mut body = Map::new();
    body.insert("fields".into(), Value::Object(fields));
    overlay(store, actor, "correct", target, body, found.as_ref())
}

/// Refuse a corrected start or end that, with the source's other end, runs backwards.
fn time_order(store: &Store, target: &str, time: Option<&Value>) -> Result<()> {
    let (Some(Value::Object(time)), Some(source)) = (time, store.current("source_record", target)?) else {
        return Ok(());
    };
    let Ok(mapped) = mappers::read(&source["payload"], |_, _| None) else { return Ok(()) };
    let mut merged = match mapped.session.as_ref().map(|s| s.as_object().map(|s| s.get("time"))) {
        None | Some(Some(None)) => Map::new(),
        Some(Some(Some(Value::Object(t)))) => t.clone(),
        _ => return Ok(()),
    };
    merged.extend(time.clone());
    let Some(end) = merged.get("end") else { return Ok(()) };
    let (Ok(end), Some(Ok(start))) = (instant(end), merged.get("start").map(instant)) else {
        return Ok(());
    };
    if end < start {
        return Err(invalid("the corrected time would end before it starts; correct both start and end"));
    }
    Ok(())
}

/// Leave a source record out of every read.
pub fn exclude(store: &mut Store, actor: &Value, target: &str, notes: Option<&str>) -> Result<Value> {
    source_record(store, target)?;
    let mut body = Map::new();
    if let Some(notes) = notes.filter(|n| !n.is_empty()) {
        body.insert("notes".into(), notes.into());
    }
    overlay(store, actor, "exclude", target, body, None)
}

/// Say a source record is the same thing as another record, so reads count it once.
pub fn same_as(store: &mut Store, actor: &Value, target: &str, kind: &str, rid: &str) -> Result<Value> {
    source_record(store, target)?;
    held(store, kind, rid)?;
    let mut body = Map::new();
    body.insert("with".into(), json!({"kind": kind, "id": rid}));
    overlay(store, actor, "same_as", target, body, None)
}

fn held(store: &Store, kind: &str, rid: &str) -> Result<Value> {
    store.current(kind, rid)?.ok_or_else(|| Error::NotFound(format!("no {kind} {rid}")))
}

/// Change a live record by a JSON merge patch over its current version. The new workouts, blocks and planned efforts of
/// a plan or a planned session keep their old ids as `replan` keeps them.
pub fn edit(store: &mut Store, actor: &Value, kind: &str, rid: &str, patch: &Value) -> Result<Value> {
    authored(kind)?;
    let found = if kind == SCHEDULED { plans::current(store, rid)? } else { store.current(kind, rid)? };
    let found = found.ok_or_else(|| Error::NotFound(format!("no {kind} {rid}")))?;
    let merged = merge_patch(&found["payload"], patch);
    if PLANNED.contains(&kind) {
        let change = planned(store, kind, rid, merged, Some(&found))?;
        return Ok(one(store.write(actor, &[change])?));
    }
    let payload = written(store, kind, rid, merged, Some(&found["payload"]), None)?;
    Ok(one(store.write(actor, &[put(kind, rid, payload, Some(&found))])?))
}

/// Add what a location `has` to its equipment and take out what it `lacks`. One that lists none has everything.
pub fn equipment_change(
    store: &mut Store,
    actor: &Value,
    location: &str,
    has: &[String],
    lacks: &[String],
) -> Result<Value> {
    if let Some(both) = has.iter().find(|h| lacks.contains(h)) {
        return Err(invalid(format!("{both} is in both has and lacks")));
    }
    let found = held(store, "location", location)?;
    let mut have: BTreeSet<String> = match found["payload"]["equipment"].as_array() {
        Some(listed) => listed.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
        None => every_equipment(store)?,
    };
    have.extend(has.iter().cloned());
    have.retain(|item| !lacks.contains(item));
    edit(store, actor, "location", location, &json!({"equipment": have}))
}

/// Write a planned session's new version. Blocks and planned efforts given without ids keep their old ids (see
/// `parts`), so efforts already logged against them stay linked.
pub fn replan(store: &mut Store, actor: &Value, rid: &str, payload: Value) -> Result<Value> {
    let current = plans::current(store, rid)?;
    let change = planned(store, SCHEDULED, rid, payload, current.as_ref())?;
    Ok(one(store.write(actor, &[change])?))
}

/// Write the next versions of plans and planned sessions together, for `reason`.
pub(crate) fn replan_from(
    store: &mut Store,
    actor: &Value,
    next: Vec<Next>,
    reason: Option<&str>,
) -> Result<Vec<Value>> {
    let mut changes: Vec<Change> = vec![];
    for Next { kind, id, made } in next {
        let ids: Vec<String> = made.iter().filter_map(|(from, _)| from["id"].as_str().map(String::from)).collect();
        let first = changes.len();
        for (from, payload) in made.into_iter().rev() {
            if changes[first..].iter().any(|c| c.payload.as_ref().is_some_and(|p| same(p, &payload))) {
                continue;
            }
            let prev = from["id"].as_str().map(|own| {
                let others = ids.iter().filter(|i| *i != own).cloned();
                std::iter::once(own.to_string()).chain(others).collect()
            });
            changes.push(Change {
                prev,
                reason: reason.map(String::from),
                ..planned(store, kind, &id, payload, Some(&from))?
            });
        }
        changes[first..].reverse();
    }
    store.write(actor, &changes)
}

/// A plan's or a planned session's version made from `current` (an event): parts keep their ids, and only what it names
/// that `current` didn't must exist.
fn planned(store: &mut Store, kind: &str, rid: &str, payload: Value, current: Option<&Value>) -> Result<Change> {
    let before = current.map(|e| &e["payload"]);
    let payload = with_part_ids(kind, rid, payload, before);
    let payload = written(store, kind, rid, payload, before, None)?;
    let change = put(kind, rid, payload, current);
    check_references(store, std::slice::from_ref(&change), before)?;
    Ok(change)
}

/// The payload with an id on each of its parts given without one: `before`'s for the same part, else a new one.
fn with_part_ids(kind: &str, rid: &str, payload: Value, before: Option<&Value>) -> Value {
    match kind {
        "plan" => workouts(rid, payload, before.and_then(|p| p["workouts"].as_array()).map_or(&[], Vec::as_slice)),
        SCHEDULED => parts(rid, payload, before.and_then(|p| p["blocks"].as_array()).map_or(&[], Vec::as_slice)),
        _ => payload,
    }
}

/// Ids for a plan's workouts given without them, and for their parts. A workout keeps the id of the one of its name in
/// `old`, else the one at its position if that name is gone, so a day already moved or done stays the workout's.
fn workouts(rid: &str, payload: Value, old: &[Value]) -> Value {
    let Value::Object(mut payload) = payload else { return payload };
    let Some(Value::Array(given)) = payload.get("workouts") else { return Value::Object(payload) };
    let taken: Vec<Value> = old.iter().map(|w| w["id"].clone()).collect();
    let mut kept: Vec<Value> = given.iter().filter_map(|w| w.get("id").cloned()).collect();
    let mut out: Vec<Value> = vec![];
    for (at, workout) in given.iter().enumerate() {
        let Some(fields) = workout.as_object() else { return Value::Object(payload) };
        let mut workout = workout.clone();
        if !fields.contains_key("id") {
            let free = |w: &&Value| !kept.contains(&w["id"]);
            let renamed = |w: &&Value| !given.iter().any(|g| g["name"] == w["name"]);
            let same = old.iter().find(|w| w["name"] == workout["name"] && free(w));
            let id = same.or_else(|| old.get(at).filter(|w| free(w) && renamed(w))).map(|w| w["id"].clone());
            let id = id.unwrap_or_else(|| {
                let new = (at..).map(|n| Value::from(format!("{rid}.{n}")));
                new.into_iter().find(|n| !taken.contains(n) && !kept.contains(n)).unwrap_or_default()
            });
            kept.push(id.clone());
            workout = with_id(id, fields);
        }
        let before = old.iter().find(|w| w["id"] == workout["id"]).and_then(|w| w["blocks"].as_array());
        let id = text(&workout["id"]);
        out.push(parts(&id, workout, before.map_or(&[], Vec::as_slice)));
    }
    payload.insert("workouts".into(), out.into());
    Value::Object(payload)
}

fn efforts(block: &Value) -> &[Value] {
    block.get("efforts").and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// Ids for blocks and planned efforts given without them. A block keeps the id at its position in `old`; a planned
/// effort keeps the one at its position if that's the same activity, else the first of that activity not kept yet,
/// so a moved or reordered exercise keeps its logged sets and they never move to another one.
fn parts(rid: &str, payload: Value, old: &[Value]) -> Value {
    let Value::Object(mut payload) = payload else { return payload };
    let Some(Value::Array(blocks)) = payload.get("blocks") else { return Value::Object(payload) };
    let readable = |b: &Value| b.as_object().is_some_and(|b| b.get("efforts").is_none_or(Value::is_array));
    if !blocks.iter().all(readable) {
        return Value::Object(payload);
    }
    let id = |e: &Value| e.get("id").cloned().unwrap_or(Value::Null);
    let activity = |e: &Value| e.get("activity_id").cloned();
    let olds: Vec<&Value> = old.iter().flat_map(efforts).collect();
    let taken: Vec<Value> = olds.iter().map(|e| id(e)).collect();
    let mut kept: Vec<Value> = blocks.iter().flat_map(efforts).filter(|e| e.get("id").is_some()).map(id).collect();
    let given: Vec<(usize, usize, &Value)> = (blocks.iter().enumerate())
        .flat_map(|(bi, b)| efforts(b).iter().enumerate().map(move |(ei, e)| (bi, ei, e)))
        .filter(|(_, _, e)| e.as_object().is_some_and(|e| !e.contains_key("id")))
        .collect();
    let mut ids = BTreeMap::new();
    for &(bi, ei, e) in &given {
        let prior = old.get(bi).and_then(|b| efforts(b).get(ei)).filter(|p| truthy(p));
        if let Some(prior) = prior.filter(|p| activity(p) == activity(e) && !kept.contains(&id(p))) {
            ids.insert((bi, ei), id(prior));
            kept.push(id(prior));
        }
    }
    for &(bi, ei, e) in &given {
        if ids.contains_key(&(bi, ei)) {
            continue;
        }
        let found = olds.iter().find(|o| activity(o) == activity(e) && !kept.contains(&id(o))).map(|o| id(o));
        let new = match found.filter(truthy) {
            Some(found) => found,
            None => unused(format!("{rid}.{bi}.{ei}"), &taken, &kept).into(),
        };
        kept.push(new.clone());
        ids.insert((bi, ei), new);
    }
    let out = blocks.iter().enumerate().map(|(bi, block)| {
        let efforts = efforts(block).iter().enumerate().map(|(ei, e)| match (ids.get(&(bi, ei)), e) {
            (Some(new), Value::Object(e)) => with_id(new.clone(), e),
            _ => e.clone(),
        });
        let own = old.get(bi).and_then(|b| b.get("id")).cloned().unwrap_or_else(|| format!("{rid}.{bi}").into());
        let Some(fields) = block.as_object() else { return block.clone() };
        let mut block = with_id(own, fields);
        if let Some(map) = block.as_object_mut() {
            map.insert("efforts".into(), Value::Array(efforts.collect()));
        }
        block
    });
    let out = Value::Array(out.collect());
    payload.insert("blocks".into(), out);
    Value::Object(payload)
}

/// The payload of a plan or a planned session without its exercises' notes.
pub(crate) fn without_notes(payload: &Value) -> Value {
    let mut out = payload.clone();
    efforts_mut(&mut out).for_each(|e| put_or_take(e, "notes", None));
    out
}

/// `{"id": id, **fields}`: the id first, unless `fields` gives its own.
fn with_id(id: Value, fields: &Map<String, Value>) -> Value {
    let mut out = Map::new();
    out.insert("id".into(), id);
    out.extend(fields.clone());
    Value::Object(out)
}

/// `base`, else `base.2`, `base.3` and on: the first that no id in `taken` or `kept` holds.
fn unused(base: String, taken: &[Value], kept: &[Value]) -> String {
    let held = |rid: &str| taken.iter().chain(kept).any(|t| t.as_str() == Some(rid));
    let name = |n: usize| if n == 1 { base.clone() } else { format!("{base}.{n}") };
    let ids = taken.len() + kept.len();
    (1..=ids).map(name).find(|rid| !held(rid)).unwrap_or_else(|| name(ids + 1))
}

pub fn remove(store: &mut Store, actor: &Value, kind: &str, rid: &str, reason: Option<&str>) -> Result<Value> {
    if !taken_back(kind) {
        return Err(invalid(format!("{kind} isn't removed by hand")));
    }
    let found = store.current(kind, rid)?;
    if found.is_none() && kind == SCHEDULED && plans::current(store, rid)?.is_some() {
        let skip = "nobody changed that day, so there's nothing to remove; to skip it, `edit` its status to skipped";
        return Err(invalid(skip));
    }
    let found = found.ok_or_else(|| Error::NotFound(format!("no {kind} {rid}")))?;
    let change =
        Change { op: "retract".into(), reason: reason.map(str::to_string), ..put(kind, rid, json!({}), Some(&found)) };
    Ok(one(store.write(actor, &[change])?))
}

fn erase_change(kind: &str, rid: &str) -> Change {
    Change { kind: kind.into(), id: rid.into(), op: "erase".into(), ..Change::default() }
}

/// Why a record whose id is needed again can't be erased.
pub(crate) fn never_erased(kind: &str, rid: &str) -> Option<String> {
    let what = match kind {
        "setting" => "setting",
        "activity" if !rid.starts_with("x.") => "library activity",
        _ => return None,
    };
    Some(format!("a {what} can't be erased, or it could never be set again; remove it instead"))
}

/// Destroy a record's content everywhere, with every overlay on it, and a session's efforts if asked. Can't be
/// undone.
pub fn erase(store: &mut Store, actor: &Value, kind: &str, rid: &str, with_efforts: bool) -> Result<Vec<Value>> {
    if let Some(why) = never_erased(kind, rid) {
        return Err(invalid(why));
    }
    if !erasable(kind) {
        return Err(invalid(format!("{kind} can't be erased on its own")));
    }
    if store.record(kind, rid)?.is_none() {
        return Err(Error::NotFound(format!("no {kind} {rid}")));
    }
    if with_efforts && kind != "session" {
        return Err(invalid("only a session has efforts to erase with it"));
    }
    let mut targets = vec![(kind.to_string(), rid.to_string())];
    if with_efforts {
        for e in linked(store, kind, rid, Some("part_of"))? {
            if e.0 == "effort" && in_session(store, &e, rid)? {
                targets.push(e);
            }
        }
    }
    let mut changes = vec![];
    for (k, r) in &targets {
        if store.record(k, r)?.is_some_and(|f| !f.erased) {
            changes.push(erase_change(k, r));
        }
        let mut stmt = store.conn().prepare(
            "SELECT DISTINCT record_id FROM events WHERE kind = 'overlay' AND json_extract(payload, '$.target.kind') \
             = ? AND json_extract(payload, '$.target.id') = ? ORDER BY record_id",
        )?;
        let overlays: Vec<String> = stmt.query_map([k, r], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?;
        for o in overlays {
            if store.record("overlay", &o)?.is_some_and(|f| !f.erased) {
                changes.push(erase_change("overlay", &o));
            }
        }
    }
    if changes.is_empty() {
        // erased again, it takes overlays written where the first erase wasn't seen
        return Err(Error::Conflict(format!("{kind} {rid} was already erased")));
    }
    store.write(actor, &changes)
}

/// Whether a set's current version is in the session; one since moved to another isn't.
fn in_session(store: &Store, effort: &(String, String), session: &str) -> Result<bool> {
    let found = store.current(&effort.0, &effort.1)?;
    let target = found.as_ref().map(|e| &e["payload"]["links"]["part_of"]);
    Ok(target.is_some_and(|t| t["kind"] == "session" && t["id"] == session))
}

/// Records not erased that any version links to this one, by any link or the one named.
pub(crate) fn linked(store: &Store, kind: &str, rid: &str, link: Option<&str>) -> Result<Vec<(String, String)>> {
    let mut stmt = store.conn().prepare(
        "SELECT e.kind, e.record_id, e.payload FROM events e JOIN records r ON r.kind = e.kind AND r.id = \
         e.record_id WHERE r.erased = 0 AND e.op = 'put' AND instr(e.payload, ?) > 0",
    )?;
    let rows =
        stmt.query_map([rid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?;
    let mut out = BTreeSet::new();
    for row in rows {
        let (k, r, payload) = row?;
        let payload: Value = serde_json::from_str(&payload).unwrap_or(Value::Null);
        let Some(links) = payload.get("links").and_then(Value::as_object) else { continue };
        for (name, target) in links {
            if link.is_none_or(|l| l == name) && target.is_object() && target["kind"] == kind && target["id"] == rid {
                out.insert((k.clone(), r.clone()));
            }
        }
    }
    Ok(out.into_iter().collect())
}

/// Take an event back by writing its record's previous version (a retract if it had none), or each of them for a
/// resolve. Only the record's one current version can be undone, so a later edit is never thrown away. An event
/// written in a batch is undone with the rest of its batch.
pub fn undo(store: &mut Store, actor: &Value, event_id: &str) -> Result<Vec<Value>> {
    let target = store.event(event_id)?.ok_or_else(|| Error::NotFound(format!("no event {event_id}")))?;
    let batch = match target.get("batch").filter(|b| truthy(b)) {
        Some(b) => store.batch(&text(b))?,
        None => vec![target],
    };
    let mut by_record: Vec<((String, String), Vec<Value>)> = vec![];
    for e in batch {
        let key = (text(&e["record"]["kind"]), text(&e["record"]["id"]));
        match by_record.iter_mut().find(|(k, _)| *k == key) {
            Some((_, events)) => events.push(e),
            None => by_record.push((key, vec![e])),
        }
    }
    let mut changes = vec![];
    for ((kind, rid), undone) in by_record {
        if let Some(e) = undone.iter().find(|e| !matches!(e["op"].as_str(), Some("put" | "retract"))) {
            return Err(invalid(format!("only a put or a retract can be undone, not {}", text(&e["op"]))));
        }
        if !taken_back(&kind) {
            return Err(invalid(format!("{kind} isn't undone by hand")));
        }
        let mut ids: Vec<String> = undone.iter().map(|e| text(&e["id"])).collect();
        ids.sort();
        let mut heads = store.record(&kind, &rid)?.map(|r| r.heads).unwrap_or_default();
        heads.sort();
        if heads != ids {
            return Err(Error::Conflict(format!("{kind} {rid} changed after {}; edit it instead", ids[0])));
        }
        let mut prevs: Vec<String> = vec![];
        for p in undone.iter().flat_map(|e| e["prev"].as_array().into_iter().flatten()) {
            if !prevs.contains(&text(p)) {
                prevs.push(text(p));
            }
        }
        let mut before = vec![];
        for p in &prevs {
            let Some(base) = store.event(p)? else {
                return Err(Error::Conflict(format!("can't undo {}: its previous version isn't here yet", ids[0])));
            };
            before.push(base);
        }
        // Undoing a resolve writes back each version it chose between, so the conflict shows again; undoing that
        // undo writes back the resolve.
        before.sort_by_key(|b| (text(&b["hlc"]), text(&b["id"])));
        let reverts = Some(Value::String(ids[0].clone()));
        let base =
            Change { kind: kind.clone(), id: rid.clone(), reverts, prev: Some(ids.clone()), ..Change::default() };
        if before.is_empty() {
            changes.push(Change { op: "retract".into(), ..base });
            continue;
        }
        for b in before {
            changes.push(if b["op"] == "retract" {
                Change { op: "retract".into(), ..base.clone() }
            } else {
                let kind_version = b["kind_version"].as_u64();
                Change { op: "put".into(), payload: Some(b["payload"].clone()), kind_version, ..base.clone() }
            });
        }
    }
    store.write(actor, &changes)
}

/// End a conflict: keep one version (its event id), "remove" the record, or write a combined payload. `seen` is
/// the versions the person was shown; a version that arrived since keeps the conflict open.
pub fn resolve(store: &mut Store, actor: &Value, kind: &str, rid: &str, choice: &Value, seen: &Value) -> Result<Value> {
    let found = store.conflicts(kind, rid)?.into_iter().next();
    let Some((_, versions)) = found else { return Err(Error::NotFound(format!("{kind} {rid} has no conflict"))) };
    let held: Vec<String> = store.history(kind, rid)?.iter().map(|e| text(&e["id"])).collect();
    let listed = seen.as_array().filter(|s| !s.is_empty());
    let ids: Option<BTreeSet<String>> = listed
        .and_then(|s| s.iter().map(|i| i.as_str().filter(|i| held.iter().any(|h| h == i)).map(String::from)).collect());
    let prev: Vec<String> =
        ids.ok_or_else(|| invalid(format!("seen must list versions of {kind} {rid}")))?.into_iter().collect();
    let change = match choice {
        Value::Object(_) if kind == "overlay" => {
            return Err(invalid("keep one version of an overlay or remove it; then correct it again"));
        }
        Value::Object(_) if PLANNED.contains(&kind) => {
            let current = plans::versions(store, kind, rid)?.pop();
            planned(store, kind, rid, choice.clone(), current.as_ref())?
        }
        Value::Object(_) => put(kind, rid, written(store, kind, rid, choice.clone(), None, None)?, None),
        Value::String(c) if c == "remove" => Change { op: "retract".into(), ..put(kind, rid, json!({}), None) },
        Value::String(c) => {
            let Some(picked) = versions.iter().find(|v| v["id"] == *c) else {
                return Err(invalid(format!("{c} is not a version of {kind} {rid}")));
            };
            if !prev.contains(c) {
                return Err(invalid(format!("{c} is not one of the versions you saw")));
            }
            if picked["op"] == "put" {
                Change {
                    kind_version: picked["kind_version"].as_u64(),
                    ..put(kind, rid, picked["payload"].clone(), None)
                }
            } else {
                Change { op: text(&picked["op"]), ..put(kind, rid, json!({}), None) }
            }
        }
        _ => return Err(invalid(format!("{} is not a version of {kind} {rid}", text(choice)))),
    };
    Ok(one(store.write(actor, &[Change { prev: Some(prev), ..change }])?))
}

/// Import your own activities, each with its id: added if new; one you already have is kept unless `replace`.
pub(crate) fn import_activities(store: &mut Store, actor: &Value, items: &[Value], replace: bool) -> Result<Value> {
    let mut seen = BTreeSet::new();
    for (i, item) in items.iter().enumerate() {
        let (rid, payload) = split_id(item);
        let errors = match rid {
            Some(rid) => store.contract.payload_errors("activity", &payload, Some(rid)),
            None => vec!["it needs an id".into()],
        };
        if !errors.is_empty() {
            return Err(Error::Hinted(format!("activity {i} is not valid"), errors.into()));
        }
        let rid = rid.unwrap_or_default();
        check_activity_id(&store.library, rid)?;
        if !seen.insert(rid) {
            return Err(invalid(format!("activity {i} repeats {rid}")));
        }
    }
    let (mut added, mut replaced, mut kept, mut changes) = (vec![], vec![], vec![], vec![]);
    for item in items {
        let (rid, payload) = split_id(item);
        let rid = rid.unwrap_or_default();
        let found = store.current("activity", rid)?;
        if found.as_ref().is_some_and(|f| !replace || same(&f["payload"], &payload)) {
            kept.push(rid);
            continue;
        }
        if found.is_some() {
            replaced.push(rid)
        } else {
            added.push(rid)
        }
        changes.push(Change { create: found.is_none(), ..put("activity", rid, payload, found.as_ref()) });
    }
    if !changes.is_empty() {
        store.write(actor, &changes)?;
    }
    Ok(json!({"added": added, "replaced": replaced, "kept": kept}))
}

fn split_id(item: &Value) -> (Option<&str>, Value) {
    let payload = item.as_object().map(|o| o.iter().filter(|(k, _)| *k != "id").map(|(k, v)| (k.clone(), v.clone())));
    (item["id"].as_str(), Value::Object(payload.into_iter().flatten().collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Options;
    use crate::time::Moment;

    #[test]
    fn a_write_made_from_an_older_read_is_a_conflict() {
        let scratch = crate::scratch::Scratch::new();
        let path = scratch.db();
        let open = || {
            let wall = Box::new(|| Moment { micros: 1_772_463_600_000_000, offset_minutes: -300 });
            Store::open(
                &path,
                Options {
                    device_id: Some("0193a0b0-0000-7000-8000-00000000aa01".into()),
                    wall,
                    ..Options::new().unwrap()
                },
            )
            .unwrap()
        };
        let (mut cli, mut host) = (open(), open());
        let me = json!({"kind": "human", "id": "me"});
        let paris =
            New { kind: "setting".into(), id: Some("home_zone".into()), payload: json!({"value": "Europe/Paris"}) };
        log(&mut cli, &me, &[paris]).unwrap();
        let read = cli.current("setting", "home_zone").unwrap();
        edit(&mut host, &me, "setting", "home_zone", &json!({"value": "Europe/Rome"})).unwrap();
        cli.write(&me, &[put("setting", "home_zone", json!({"value": "Europe/Oslo"}), read.as_ref())]).unwrap();
        assert_eq!(cli.conflicts("setting", "home_zone").unwrap()[0].1.len(), 2);
    }

    #[test]
    fn a_part_id_already_held_takes_the_next_free_suffix() {
        assert_eq!(unused("p".into(), &[], &[]), "p");
        assert_eq!(unused("p".into(), &[json!("p")], &[]), "p.2");
        assert_eq!(unused("p".into(), &[json!("p"), json!("p.2")], &[json!("q")]), "p.3");
    }

    #[test]
    fn a_record_logged_elsewhere_since_the_check_is_not_logged_again() {
        let scratch = crate::scratch::Scratch::new();
        let path = scratch.db();
        let open = || Store::open(&path, Options::new().unwrap()).unwrap();
        let (mut cli, mut host) = (open(), open());
        let me = json!({"kind": "human", "id": "me"});
        let gym = || New { kind: "location".into(), id: Some("gym".into()), payload: json!({"name": "Gym"}) };
        let changes = prepared(&mut cli, &[gym()]).unwrap();
        log(&mut host, &me, &[gym()]).unwrap();
        let err = cli.write(&me, &changes).unwrap_err();
        assert_eq!(err.to_string(), "location gym already exists");
    }

    #[test]
    fn the_rfc_7386_examples() {
        let cases = [
            (json!({"a": "b"}), json!({"a": "c"}), json!({"a": "c"})),
            (json!({"a": "b"}), json!({"b": "c"}), json!({"a": "b", "b": "c"})),
            (json!({"a": "b"}), json!({"a": null}), json!({})),
            (json!({"a": [{"b": "c"}]}), json!({"a": [1]}), json!({"a": [1]})),
            (json!(["a", "b"]), json!(["c", "d"]), json!(["c", "d"])),
            (json!({"a": "foo"}), json!(null), json!(null)),
            (json!({"e": null}), json!({"a": 1}), json!({"e": null, "a": 1})),
            (json!([1, 2]), json!({"a": "b", "c": null}), json!({"a": "b"})),
            (json!({}), json!({"a": {"bb": {"ccc": null}}}), json!({"a": {"bb": {}}})),
        ];
        for (target, patch, out) in cases {
            assert_eq!(merge_patch(&target, &patch), out);
        }
    }

    #[test]
    fn a_replanned_exercise_keeps_its_ids() {
        let old = json!([{"id": "p.0", "efforts": [{"id": "p.0.0", "activity_id": "row"},
                                                   {"id": "p.0.1", "activity_id": "plank"}]}]);
        let new = json!({"blocks": [{"efforts": [{"activity_id": "plank"}, {"activity_id": "row"},
                                                {"activity_id": "row"}]}]});
        let out = parts("p", new, old.as_array().unwrap());
        let ids: Vec<&Value> = out["blocks"][0]["efforts"].as_array().unwrap().iter().map(|e| &e["id"]).collect();
        assert_eq!(out["blocks"][0]["id"], "p.0");
        assert_eq!(ids, ["p.0.1", "p.0.0", "p.0.2"]);
    }

    #[test]
    fn a_plan_s_workouts_keep_their_ids_by_name_then_by_place() {
        let row = json!([{"efforts": [{"activity_id": "row"}]}]);
        let workout = |name: &str| json!({"name": name, "days": ["monday"], "blocks": row});
        let ids = |p: &Value| -> Vec<Value> {
            p["workouts"]
                .as_array()
                .unwrap()
                .iter()
                .map(|w| json!([w["id"], w["blocks"][0]["efforts"][0]["id"]]))
                .collect()
        };
        let old = workouts("p", json!({"workouts": [workout("Lower"), workout("Upper")]}), &[]);
        assert_eq!(ids(&old), [json!(["p.0", "p.0.0.0"]), json!(["p.1", "p.1.0.0"])]);
        let old = old["workouts"].as_array().unwrap();
        let new = json!({"workouts": [workout("Run"), workout("Upper"), workout("Lower")]});
        let new = ids(&workouts("p", new, old));
        assert_eq!(new, [json!(["p.2", "p.2.0.0"]), json!(["p.1", "p.1.0.0"]), json!(["p.0", "p.0.0.0"])]);
        let new = ids(&workouts("p", json!({"workouts": [workout("Legs"), workout("Upper")]}), old));
        assert_eq!(new[0], json!(["p.0", "p.0.0.0"]), "a new name in its place");
    }

    #[test]
    fn a_new_part_id_skips_ones_already_taken() {
        let old = json!([{"id": "p.0", "efforts": [{"id": "p.0.0", "activity_id": "row"}]}]);
        let new = json!({"blocks": [{"efforts": [{"activity_id": "plank"}]}]});
        let out = parts("p", new, old.as_array().unwrap());
        let ids: Vec<&Value> = out["blocks"][0]["efforts"].as_array().unwrap().iter().map(|e| &e["id"]).collect();
        assert_eq!(ids, ["p.0.0.2"]);
    }
}
