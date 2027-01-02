//! The workout in progress: the session being done now and the planned session it carries out. Changes made to the
//! plan once the session started are the workout's changes; the plan as it stood then is what they change from. The
//! same changes can be made to a planned session before its workout starts.

use std::collections::{BTreeMap, BTreeSet};

use rusqlite::types::Value as SqlValue;
use serde_json::{Map, Value, json};

use crate::combine::{self, Next};
use crate::contract::{text, truthy};
use crate::error::{Error, Result, invalid};
use crate::hlc::Reading;
use crate::plans::{self, DAY};
use crate::reads::objects;
use crate::review;
use crate::store::{Store, order_key};
use crate::writes;

const NONE: &str = "no workout is in progress";

struct Live {
    session: Map<String, Value>,
    plan_id: Option<String>,
    started: (Reading, String),
}

fn live(store: &Store) -> Result<Live> {
    let sql = "SELECT id, name, location_id, started_at, planned_session_id FROM sessions \
               WHERE status = 'in_progress' ORDER BY start_ms DESC, id LIMIT 1";
    let mut found = objects(store, sql, &[])?;
    let Some(mut session) = found.pop() else { return Err(Error::NotFound(NONE.into())) };
    let plan_id = session.remove("planned_session_id").filter(truthy).map(|p| text(&p));
    let id = text(&session["id"]);
    let started = store.history("session", &id)?.first().map(order_key).unwrap_or((Reading::new(0, 0), id));
    Ok(Live { session, plan_id, started })
}

/// What a `workout` command changes: a planned session or a plan's day, a workout of a plan, or without either the
/// workout in progress.
#[derive(Clone, Copy, Default)]
pub struct Which<'a> {
    pub planned_session: Option<&'a str>,
    pub plan: Option<&'a str>,
    pub workout: Option<&'a str>,
}

struct Target {
    kind: &'static str,
    id: String,
    /// The version the change is made from.
    current: Value,
    /// The workout changed, in a plan.
    workout: Option<String>,
    /// How many sets of each planned effort are logged.
    done: BTreeMap<String, i64>,
    started: bool,
    /// What to call it when a change is refused.
    called: String,
}

impl Target {
    /// What holds the blocks in `payload`, a version of the record changed.
    fn holder<'a>(&self, payload: &'a Value) -> &'a Value {
        let Some(workout) = &self.workout else { return payload };
        let found = payload["workouts"].as_array().into_iter().flatten().find(|w| w["id"] == workout.as_str());
        found.unwrap_or(&Value::Null)
    }

    fn body(&self) -> Value {
        self.holder(&self.current["payload"]).clone()
    }

    /// The record's next version, with `body` for the workout as it was. The efforts `noted` got a new note.
    fn next(self, store: &Store, body: Value, noted: &[String]) -> Result<Next> {
        let payload = match &self.workout {
            None => body,
            Some(workout) => {
                let mut payload = self.current["payload"].clone();
                for w in items_mut(&mut payload, "workouts").filter(|w| w["id"] == workout.as_str()) {
                    *w = body.clone();
                }
                payload
            }
        };
        Next::new(store, self.kind, self.id, self.current, payload, noted)
    }
}

fn target(store: &Store, which: Which) -> Result<Target> {
    match which {
        Which { planned_session, plan: None, workout: None } => planned(store, planned_session),
        Which { planned_session: None, plan: Some(plan), workout: Some(workout) } => in_plan(store, plan, workout),
        _ => Err(invalid("give planned_session, or plan and workout together, or none of them")),
    }
}

fn settled(store: &Store, kind: &str, id: &str) -> Result<()> {
    if combine::versions(store, kind, id)?.is_none() {
        return Err(Error::Conflict(format!("{kind} {id} has a conflict; `resolve` it first")));
    }
    Ok(())
}

fn in_plan(store: &Store, plan: &str, workout: &str) -> Result<Target> {
    settled(store, "plan", plan)?;
    let current = store.current("plan", plan)?.ok_or_else(|| Error::NotFound(format!("no plan {plan}")))?;
    let target = Target {
        kind: "plan",
        id: plan.into(),
        current,
        workout: Some(workout.into()),
        done: BTreeMap::new(),
        started: false,
        called: format!("workout {workout}"),
    };
    if target.holder(&target.current["payload"]).is_null() {
        return Err(Error::NotFound(format!("plan {plan} has no workout {workout}")));
    }
    Ok(target)
}

fn planned(store: &Store, planned_session: Option<&str>) -> Result<Target> {
    let live = match live(store) {
        Err(Error::NotFound(_)) if planned_session.is_some() => None,
        found => Some(found?).filter(|live| planned_session.is_none_or(|id| live.plan_id.as_deref() == Some(id))),
    };
    let started = live.is_some();
    let (id, done, called) = match live {
        Some(live) => {
            let done = sets_done(&logged(store, "session_id", text(&live.session["id"]))?);
            let id = live.plan_id.ok_or_else(|| invalid("the workout in progress has no plan to change"))?;
            (id, done, "the workout in progress".to_string())
        }
        None => {
            let id = planned_session.unwrap_or_default().to_string();
            let sql = "SELECT id FROM sessions WHERE planned_session_id = ? AND status = 'completed'";
            if !objects(store, sql, &[SqlValue::Text(id.clone())])?.is_empty() {
                return Err(invalid(format!("the workout of planned_session {id} is done")));
            }
            let done = sets_done(&logged(store, "planned_session_id", id.clone())?);
            (id.clone(), done, format!("planned_session {id}"))
        }
    };
    settled(store, DAY, &id)?;
    let current = plans::current(store, &id)?.ok_or_else(|| Error::NotFound(format!("no planned_session {id}")))?;
    Ok(Target { kind: DAY, id, current, workout: None, done, started, called })
}

/// The plan's events in clock order: the version the workout started from, then each change since.
fn changes(store: &Store, live: &Live, rid: &str) -> Result<(Option<Value>, Vec<Value>)> {
    let mut history = store.history(DAY, rid)?;
    history.sort_by_key(order_key);
    let (before, after): (Vec<Value>, Vec<Value>) = history.into_iter().partition(|e| order_key(e) < live.started);
    let base = before.into_iter().last().or_else(|| after.first().cloned());
    Ok((base, after))
}

/// Every block of a planned session, or of a plan's workouts.
fn blocks(payload: &Value) -> impl Iterator<Item = &Value> {
    let holders = payload["workouts"].as_array().into_iter().flatten().chain([payload]);
    holders.flat_map(|h| h["blocks"].as_array().into_iter().flatten())
}

pub(crate) fn efforts(payload: &Value) -> impl Iterator<Item = &Value> {
    blocks(payload).flat_map(|b| b["efforts"].as_array().into_iter().flatten())
}

fn order(payload: &Value) -> Vec<(String, Vec<String>)> {
    let blocks = payload["blocks"].as_array().into_iter().flatten();
    blocks
        .map(|b| (text(&b["id"]), b["efforts"].as_array().into_iter().flatten().map(|e| text(&e["id"])).collect()))
        .collect()
}

fn activities(payload: &Value) -> BTreeMap<String, String> {
    efforts(payload).map(|e| (text(&e["id"]), text(&e["activity_id"]))).collect()
}

/// What one change did: the exercises it swapped, the targets and notes it changed, whether it moved any, and whether
/// it changed anything else.
fn summary(store: &Store, event: &Value) -> Result<Value> {
    let prev = event["prev"].as_array().and_then(|p| p.first()).map(text);
    let before = match prev {
        Some(p) => store.event(&p)?.map(|e| e["payload"].clone()).unwrap_or(Value::Null),
        None => Value::Null,
    };
    let after = &event["payload"];
    let (was, now) = (activities(&before), activities(after));
    let swapped: Vec<Value> = now
        .iter()
        .filter_map(|(id, to)| was.get(id).filter(|from| *from != to).map(|from| (id, from, to)))
        .map(|(id, from, to)| json!({"effort": id, "from": from, "to": to}))
        .collect();
    let added: Vec<Value> = now
        .iter()
        .filter(|(id, _)| !was.contains_key(*id))
        .map(|(id, activity)| json!({"effort": id, "activity_id": activity}))
        .collect();
    let removed: Vec<Value> = was
        .iter()
        .filter(|(id, _)| !now.contains_key(*id))
        .map(|(id, activity)| json!({"effort": id, "activity_id": activity}))
        .collect();
    let same = added.is_empty() && removed.is_empty();
    let moved = same && order(&before) != order(after);
    let swaps = swaps_taken(&before, after);
    let targeted = targeted(&swaps, after);
    let rest = |payload: &Value| writes::without_notes(&without_order(payload));
    let edited = same && rest(&targets_taken(&swaps, after)) != rest(after);
    let (said, says) = (combine::notes(&swaps), combine::notes(after));
    let noted: Vec<&String> =
        says.iter().filter(|(id, n)| said.get(*id).is_some_and(|was| was != *n)).map(|(id, _)| id).collect();
    let mut out = json!({"event_id": event["id"], "at": event["ts"], "by": event["actor"],
        "device_id": event["device_id"], "swapped": swapped, "targeted": targeted, "added": added,
        "removed": removed, "moved": moved, "noted": noted, "edited": edited});
    if let Some(reason) = event.get("reason").filter(|r| truthy(r)) {
        out["reason"] = reason.clone();
    }
    Ok(out)
}

pub(crate) fn efforts_mut(payload: &mut Value) -> impl Iterator<Item = &mut Value> {
    let holders: Vec<&mut Value> =
        if payload.get("workouts").is_some() { items_mut(payload, "workouts").collect() } else { vec![payload] };
    let blocks = holders.into_iter().flat_map(|h| items_mut(h, "blocks"));
    blocks.flat_map(|b| b.get_mut("efforts").and_then(Value::as_array_mut).into_iter().flatten())
}

fn items_mut<'a>(holder: &'a mut Value, key: &str) -> impl Iterator<Item = &'a mut Value> {
    holder.get_mut(key).and_then(Value::as_array_mut).into_iter().flatten()
}

/// `before` with each effort `after` swapped as `after` has it, activity and targets.
fn swaps_taken(before: &Value, after: &Value) -> Value {
    let swapped: BTreeMap<String, &Value> = efforts(after).map(|e| (text(&e["id"]), e)).collect();
    let mut out = before.clone();
    for e in efforts_mut(&mut out) {
        if let Some(new) = swapped.get(&text(&e["id"])).filter(|n| n["activity_id"] != e["activity_id"]) {
            *e = (*new).clone();
        }
    }
    out
}

fn rounds(block: &Value) -> i64 {
    block["rounds"].as_i64().unwrap_or(1)
}

fn is_warmup(effort: &Value) -> bool {
    effort["warmup"] == true
}

/// Every block and planned effort by id.
fn parts(payload: &Value) -> BTreeMap<String, &Value> {
    let blocks = payload["blocks"].as_array().into_iter().flatten();
    blocks.chain(efforts(payload)).map(|p| (text(&p["id"]), p)).collect()
}

/// Each block and effort in `after` whose targets, rounds or place as a warmup differ from `before`, with each one's from
/// and to.
fn targeted(before: &Value, after: &Value) -> Vec<Value> {
    let was = parts(before);
    let blocks = after["blocks"].as_array().into_iter().flatten();
    let in_order = blocks.flat_map(|b| std::iter::once(b).chain(b["efforts"].as_array().into_iter().flatten()));
    let mut out = vec![];
    for now in in_order {
        let id = text(&now["id"]);
        let Some(then) = was.get(&id) else { continue };
        let mut part = json!({"id": id});
        let (from, to) = (&then["metrics"], &now["metrics"]);
        let codes = [from, to].into_iter().filter_map(Value::as_object).flat_map(Map::keys);
        let diff: Map<String, Value> = codes
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter(|code| from.get(*code) != to.get(*code))
            .map(|code| (code.clone(), json!({"from": from.get(code), "to": to.get(code)})))
            .collect();
        if !diff.is_empty() {
            part["targets"] = diff.into();
        }
        if rounds(then) != rounds(now) {
            part["rounds"] = json!({"from": rounds(then), "to": rounds(now)});
        }
        if is_warmup(then) != is_warmup(now) {
            part["warmup"] = json!({"from": is_warmup(then), "to": is_warmup(now)});
        }
        if part.as_object().is_some_and(|p| p.len() > 1) {
            out.push(part);
        }
    }
    out
}

/// `before` with the targets, rounds and warmups of each block and effort as `after` has them.
fn targets_taken(before: &Value, after: &Value) -> Value {
    let now = parts(after);
    let mut out = before.clone();
    let take = |part: &mut Value, keys: &[&str]| {
        let Some(new) = now.get(&text(&part["id"])) else { return };
        let Some(part) = part.as_object_mut() else { return };
        for key in keys {
            match new.get(*key) {
                Some(v) => part.insert((*key).into(), v.clone()),
                None => part.remove(*key),
            };
        }
    };
    for b in out.get_mut("blocks").and_then(Value::as_array_mut).into_iter().flatten() {
        take(b, &["rounds", "metrics"]);
        for e in b.get_mut("efforts").and_then(Value::as_array_mut).into_iter().flatten() {
            take(e, &["metrics", "warmup"]);
        }
    }
    out
}

/// Blocks and efforts sorted by id, so two payloads that differ only in order compare equal.
fn without_order(payload: &Value) -> Value {
    let mut out = payload.clone();
    if let Some(blocks) = out.get_mut("blocks").and_then(Value::as_array_mut) {
        for b in blocks.iter_mut() {
            if let Some(efforts) = b.get_mut("efforts").and_then(Value::as_array_mut) {
                efforts.sort_by_key(|e| text(&e["id"]));
            }
        }
        blocks.sort_by_key(|b| text(&b["id"]));
    }
    out
}

/// How many sets of each planned effort are logged where `column` is `id`, by the activity they were done with.
fn logged(store: &Store, column: &'static str, id: String) -> Result<BTreeMap<String, BTreeMap<String, i64>>> {
    let sql = format!(
        "SELECT planned_effort_id, activity_id, count(*) AS sets FROM efforts \
         WHERE {column} = ? AND planned_effort_id IS NOT NULL GROUP BY planned_effort_id, activity_id"
    );
    let mut out: BTreeMap<String, BTreeMap<String, i64>> = BTreeMap::new();
    for r in objects(store, &sql, &[SqlValue::Text(id)])? {
        let sets = r["sets"].as_i64().unwrap_or_default();
        out.entry(text(&r["planned_effort_id"])).or_default().insert(text(&r["activity_id"]), sets);
    }
    Ok(out)
}

/// How many sets of each planned effort are logged, whatever they were done with.
fn sets_done(logged: &BTreeMap<String, BTreeMap<String, i64>>) -> BTreeMap<String, i64> {
    logged.iter().map(|(id, by_activity)| (id.clone(), by_activity.values().sum())).collect()
}

/// The workout in progress, its plan in order with what's done and what to do next, what the plan had for it, and
/// every change made since it started.
pub fn now(store: &Store) -> Result<Value> {
    let live = live(store)?;
    let session_id = text(&live.session["id"]);
    let mut out = json!({"session": live.session});
    let Some(rid) = live.plan_id.clone() else { return Ok(out) };
    let Some(mut plan) = plans::read(store, &rid)? else { return Ok(out) };
    let (base, after) = changes(store, &live, &rid)?;
    let planned = base.as_ref().map(|b| activities(&b["payload"])).unwrap_or_default();
    let mut logged = logged(store, "session_id", session_id)?;
    let mut differing = combine::differing_notes(store, DAY, &rid)?.unwrap_or_default();
    for e in efforts_mut(&mut plan) {
        let (id, activity) = (text(&e["id"]), text(&e["activity_id"]));
        let mut sets = logged.remove(&id).unwrap_or_default();
        e["sets_logged"] = sets.values().sum::<i64>().into();
        sets.remove(&activity);
        if !sets.is_empty() {
            e["sets_logged_as"] = json!(sets);
        }
        if let Some(own) = planned.get(&id).filter(|own| **own != activity) {
            e["planned_activity_id"] = own.clone().into();
        }
        if let Some(notes) = differing.remove(&id) {
            e["differing_notes"] = notes.into();
        }
    }
    let mut batches = BTreeSet::new();
    let written = after
        .iter()
        .filter(|e| !combine::wrote(e))
        .filter(|e| e["batch"].is_null() || batches.insert(text(&e["batch"])));
    let changes = written.map(|e| summary(store, e)).collect::<Result<Vec<_>>>()?;
    if let Some(whole) =
        plan["links"]["part_of"]["id"].as_str().map(|id| review::plan(store, id)).transpose()?.flatten()
    {
        out["plan"] = whole;
    }
    if let Some(then) = base.map(|b| as_planned(store, &b)).transpose()?.flatten() {
        out["in_plan"] = then;
    }
    out["planned_session"] = json!({"id": rid, "name": plan["name"], "blocks": plan["blocks"]});
    out["changes"] = changes.into();
    if store.record("planned_session", &rid)?.is_some_and(|r| r.conflict) {
        out["conflict"] = true.into();
    }
    Ok(out)
}

/// Targets that say how hard an activity is, so they mean nothing for another.
const OF_ITS_ACTIVITY: [&str; 4] = ["load", "pace", "power", "incline"];

/// Do `to` in place of the planned effort `effort`, or of every effort in the block `effort` names when they are all
/// one activity. Sets already logged keep the activity they were done with; the rest are done as `to`. Targets are
/// `targets` if given; else swapping back to an activity the effort had before brings back its last targets, and any
/// other swap keeps them but those that belong to the activity. So does its note.
pub fn swap(
    store: &mut Store,
    actor: &Value,
    which: Which,
    effort: &str,
    to: &str,
    targets: Option<&Value>,
    reason: Option<&str>,
) -> Result<Vec<Value>> {
    let target = target(store, which)?;
    let mut history = store.history(target.kind, &target.id)?;
    history.sort_by_key(order_key);
    let mut payload = target.body();
    let block = payload["blocks"].as_array().into_iter().flatten().find(|b| text(&b["id"]) == effort);
    let ids: Vec<String> = match block {
        Some(block) => {
            let parts: Vec<&Value> = block["efforts"].as_array().into_iter().flatten().collect();
            let kinds: BTreeSet<String> = parts.iter().map(|e| text(&e["activity_id"])).collect();
            if kinds.len() > 1 {
                return Err(invalid(format!("{effort} is a superset: swap one of its exercises")));
            }
            parts.iter().map(|e| text(&e["id"])).collect()
        }
        None => vec![effort.to_string()],
    };
    for id in &ids {
        let Some(e) = efforts_mut(&mut payload).find(|e| text(&e["id"]) == *id) else {
            return Err(Error::NotFound(format!("{} has no planned effort {effort}", target.called)));
        };
        if text(&e["activity_id"]) == to && targets.is_none() {
            return Err(invalid(format!("{effort} is already {to}")));
        }
        e["activity_id"] = to.into();
        let same = |e: &&Value| text(&e["id"]) == *id && text(&e["activity_id"]) == to;
        let back = history.iter().rev().find_map(|event| efforts(target.holder(&event["payload"])).find(same));
        let metrics = match (targets, back) {
            (Some(t), _) => Some(t.clone()),
            (None, Some(o)) => o.get("metrics").cloned(),
            (None, None) => e.get("metrics").cloned().map(|mut m| {
                if let Some(m) = m.as_object_mut() {
                    m.retain(|code, _| !OF_ITS_ACTIVITY.contains(&code.as_str()));
                }
                m
            }),
        };
        put_or_take(e, "metrics", metrics.filter(|m| m.as_object().is_some_and(|m| !m.is_empty())));
        put_or_take(e, "notes", back.and_then(|o| o.get("notes")).cloned());
    }
    let next = target.next(store, payload, &[])?;
    writes::replan_from(store, actor, vec![next], reason)
}

/// Move what `id` names to `position`, counting from 1: a block, with every exercise in it, among the blocks; an
/// exercise in a superset within its block; an exercise alone in its block moves with its block.
pub fn move_to(
    store: &mut Store,
    actor: &Value,
    which: Which,
    id: &str,
    position: i64,
    reason: Option<&str>,
) -> Result<Vec<Value>> {
    let target = target(store, which)?;
    let mut payload = target.body();
    let Some(blocks) = payload.get_mut("blocks").and_then(Value::as_array_mut) else {
        return Err(invalid("the plan has no blocks"));
    };
    let alone = |b: &Value| b["efforts"].as_array().is_some_and(|e| e.len() == 1 && text(&e[0]["id"]) == id);
    let block = blocks.iter().position(|b| text(&b["id"]) == id || alone(b));
    let (list, at) = match block {
        Some(at) => (blocks, at),
        None => {
            let found = blocks.iter_mut().find_map(|b| {
                let list = b.get_mut("efforts").and_then(Value::as_array_mut)?;
                let at = list.iter().position(|x| text(&x["id"]) == id)?;
                Some((list, at))
            });
            found.ok_or_else(|| Error::NotFound(format!("{} has no block or exercise {id}", target.called)))?
        }
    };
    let to = usize::try_from(position - 1).ok().filter(|to| *to < list.len());
    let Some(to) = to else { return Err(invalid(format!("position runs from 1 to {}", list.len()))) };
    if to == at {
        return Err(invalid(format!("{id} is already at {position}")));
    }
    let moved = list.remove(at);
    list.insert(to, moved);
    let next = target.next(store, payload, &[])?;
    writes::replan_from(store, actor, vec![next], reason)
}

/// `part` with `value` at `key`, or without the key.
pub(crate) fn put_or_take(part: &mut Value, key: &str, value: Option<Value>) {
    let Some(part) = part.as_object_mut() else { return };
    match value {
        Some(v) => part.insert(key.into(), v),
        None => part.shift_remove(key),
    };
}

/// The ids of the planned efforts of `activity`, by each place it comes up: blocks in a row of it alone are one, as the
/// app's pages have them, unless it's cardio, where each block is a step of its own.
fn places(payload: &Value, activity: &str, cardio: bool) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = vec![];
    let mut joins = false;
    for block in payload["blocks"].as_array().into_iter().flatten() {
        let efforts = block["efforts"].as_array().map(Vec::as_slice).unwrap_or_default();
        let its: Vec<String> =
            efforts.iter().filter(|e| text(&e["activity_id"]) == activity).map(|e| text(&e["id"])).collect();
        let alone = !cardio && its.len() == efforts.len();
        match out.last_mut().filter(|_| joins && alone) {
            _ if its.is_empty() => {}
            Some(place) => place.extend(its),
            None => out.push(its),
        }
        joins = alone;
    }
    out
}

/// A change to an exercise's note, at one of the places it comes up.
struct Note<'a> {
    activity: String,
    cardio: bool,
    place: usize,
    /// What it was: more than one while two writers' notes differ, and null for none.
    from: Vec<Value>,
    to: Option<&'a str>,
}

impl<'a> Note<'a> {
    /// `id`'s note, in the `payload` of a record of `kind` or a workout of it.
    fn new(store: &Store, (kind, record): (&str, &str), payload: &Value, id: &str, to: &'a str) -> Result<Note<'a>> {
        let activity = activities(payload).remove(id).unwrap_or_default();
        let sql = "SELECT 1 FROM activities, json_each(tags) WHERE activities.id = ? AND json_each.value = 'cardio'";
        let cardio = !objects(store, sql, &[SqlValue::Text(activity.clone())])?.is_empty();
        let place = places(payload, &activity, cardio).iter().position(|p| p.iter().any(|e| e == id));
        let versions = combine::versions(store, kind, record)?.unwrap_or_default();
        let mut from: Vec<Value> = versions.iter().filter_map(|v| combine::notes(&v["payload"]).remove(id)).collect();
        if from.is_empty() {
            from.extend(combine::notes(payload).remove(id));
        }
        let to = Some(to).filter(|t| !t.trim().is_empty());
        Ok(Note { activity, cardio, place: place.unwrap_or_default(), from, to })
    }

    /// `payload` with the note on each set there that had the one before, and those sets.
    fn on(&self, payload: Value) -> (Value, Vec<String>) {
        let mut place = places(&payload, &self.activity, self.cardio).into_iter().nth(self.place).unwrap_or_default();
        let before = combine::notes(&payload);
        place.retain(|id| before.get(id).is_some_and(|n| self.from.contains(n)));
        let mut out = payload;
        for e in efforts_mut(&mut out).filter(|e| place.contains(&text(&e["id"]))) {
            put_or_take(e, "notes", self.to.map(Value::from));
        }
        (out, place)
    }
}

/// What to change in a block or planned effort.
#[derive(Default)]
pub struct Change<'a> {
    /// Each one given replaces that target, a null removes it, and the rest stay. A block's are per round.
    pub targets: Option<&'a Map<String, Value>>,
    /// The block's, named by itself or by an exercise alone in it. They never go below the sets already logged.
    pub rounds: Option<i64>,
    /// Whether it's a warmup, on each effort of a block.
    pub warmup: Option<bool>,
    /// The exercise's, so it goes on each of its sets that had the same one, here and in the plan this is a day of. An
    /// empty one takes it out.
    pub notes: Option<&'a str>,
}

/// Change `id`, a block or planned effort.
pub fn change(
    store: &mut Store,
    actor: &Value,
    which: Which,
    id: &str,
    Change { targets, rounds, warmup, notes }: Change,
    reason: Option<&str>,
) -> Result<Vec<Value>> {
    if targets.is_none() && rounds.is_none() && warmup.is_none() && notes.is_none() {
        return Err(invalid("give targets, rounds, warmup or notes"));
    }
    let target = target(store, which)?;
    let mut payload = target.body();
    let mut blocks = payload.get_mut("blocks").and_then(Value::as_array_mut).into_iter().flatten();
    let holds = |b: &Value| b["efforts"].as_array().is_some_and(|e| e.iter().any(|e| text(&e["id"]) == id));
    let Some(block) = blocks.find(|b| text(&b["id"]) == id || holds(b)) else {
        return Err(Error::NotFound(format!("{} has no block or exercise {id}", target.called)));
    };
    let block_id = text(&block["id"]);
    let members: Vec<String> = block["efforts"].as_array().into_iter().flatten().map(|e| text(&e["id"])).collect();
    if let Some(rounds) = rounds {
        if block_id != id && members.len() > 1 {
            return Err(invalid(format!("{id} is in a superset: change {block_id} to set the rounds of all of it")));
        }
        let most = members.iter().filter_map(|m| target.done.get(m)).copied().max().unwrap_or_default();
        if rounds < most {
            return Err(invalid(format!("{most} sets of {block_id} are done, so it needs at least {most} rounds")));
        }
        block["rounds"] = rounds.into();
    }
    if let Some(warmup) = warmup {
        for effort in items_mut(block, "efforts").filter(|e| block_id == id || text(&e["id"]) == id) {
            put_or_take(effort, "warmup", warmup.then_some(true.into()));
        }
    }
    if notes.is_some() && block_id == id && members.len() > 1 {
        return Err(invalid(format!("{id} has several exercises or sets: give the note to one of them")));
    }
    if let Some(targets) = targets {
        let part = if block_id == id {
            Some(block)
        } else {
            let mut efforts = block.get_mut("efforts").and_then(Value::as_array_mut).into_iter().flatten();
            efforts.find(|e| text(&e["id"]) == id)
        };
        let Some(part) = part.and_then(Value::as_object_mut) else {
            return Err(invalid(format!("{id} has no targets")));
        };
        let mut metrics = part.get("metrics").and_then(Value::as_object).cloned().unwrap_or_default();
        for (code, target) in targets {
            if target.is_null() {
                metrics.remove(code);
            } else {
                metrics.insert(code.clone(), target.clone());
            }
        }
        if metrics.is_empty() {
            part.remove("metrics");
        } else {
            part.insert("metrics".into(), metrics.into());
        }
    }
    let part = members.first().filter(|_| block_id == id).map_or(id, String::as_str);
    let note = notes.map(|to| Note::new(store, (target.kind, &target.id), &payload, part, to)).transpose()?;
    let (payload, noted) = note.as_ref().map_or((payload.clone(), vec![]), |n| n.on(payload));
    let lasting = note.as_ref().map(|note| in_its_plan(store, &target, note)).transpose()?.flatten();
    let unwritten = target.current["id"].is_null();
    let next = target.next(store, payload, &noted)?;
    if next.changes_nothing() {
        return Err(invalid(format!("that changes nothing in {id}")));
    }
    let mut all = vec![];
    let only_noted = targets.is_none() && rounds.is_none() && warmup.is_none();
    let in_plan = lasting.as_ref().is_some_and(|(_, there)| noted.iter().all(|n| there.contains(n)));
    all.extend(lasting.map(|(plan, _)| plan));
    if !(unwritten && only_noted && in_plan) {
        all.push(next);
    }
    writes::replan_from(store, actor, all, reason)
}

/// The next version of the plan `day` is of, with `note` on the exercise there too, since a note is for every week, and
/// the sets it went on.
fn in_its_plan(store: &Store, day: &Target, note: &Note) -> Result<Option<(Next, Vec<String>)>> {
    let Some((plan, workout)) = part_of(&day.current["payload"]).filter(|_| day.kind == DAY) else { return Ok(None) };
    let Ok(plan) = in_plan(store, &plan, &workout) else { return Ok(None) };
    let (body, noted) = note.on(plan.body());
    let next = plan.next(store, body, &noted)?;
    Ok(Some((next, noted)).filter(|(n, _)| !n.changes_nothing()))
}

/// The plan a planned session is a day of, and its workout there.
fn part_of(payload: &Value) -> Option<(String, String)> {
    let part_of = payload["links"]["part_of"].as_object().filter(|l| l["kind"] == "plan")?;
    Some((part_of.get("id")?.as_str()?.into(), part_of.get("part")?.as_str()?.into()))
}

/// Add `activity` to the workout: as a set at `at` among the efforts of block `to`, or as an exercise in
/// a block of its own at `at` among the blocks, with `rounds` sets. Left out, `at` is the end.
#[allow(clippy::too_many_arguments)]
pub fn add(
    store: &mut Store,
    actor: &Value,
    which: Which,
    activity: &str,
    to: Option<&str>,
    at: Option<i64>,
    targets: Option<&Value>,
    warmup: bool,
    rounds: Option<i64>,
    reason: Option<&str>,
) -> Result<Vec<Value>> {
    let target = target(store, which)?;
    let mut effort = json!({"id": crate::ids::uuid7(), "activity_id": activity});
    if let Some(t) = targets.filter(|t| t.as_object().is_some_and(|m| !m.is_empty())) {
        effort["metrics"] = t.clone();
    }
    if warmup {
        effort["warmup"] = true.into();
    }
    let mut payload = target.body();
    let Some(blocks) = payload.get_mut("blocks").and_then(Value::as_array_mut) else {
        return Err(invalid("the plan has no blocks"));
    };
    let (list, item) = match to {
        Some(to) => {
            if rounds.is_some() {
                return Err(invalid(format!("a set added to {to} takes its rounds; change {to} for more")));
            }
            let block = blocks.iter_mut().find(|b| text(&b["id"]) == to);
            let Some(block) = block else {
                return Err(Error::NotFound(format!("{} has no block {to}", target.called)));
            };
            (
                block
                    .get_mut("efforts")
                    .and_then(Value::as_array_mut)
                    .ok_or_else(|| invalid("a block with no efforts"))?,
                effort,
            )
        }
        None => {
            let mut block = json!({"id": crate::ids::uuid7(), "efforts": [effort]});
            if let Some(rounds) = rounds.filter(|r| *r > 1) {
                block["rounds"] = rounds.into();
            }
            (blocks, block)
        }
    };
    let at = match at {
        None => list.len(),
        Some(at) => usize::try_from(at - 1)
            .ok()
            .filter(|at| *at <= list.len())
            .ok_or_else(|| invalid(format!("position runs from 1 to {}", list.len() + 1)))?,
    };
    list.insert(at, item);
    let next = target.next(store, payload, &[])?;
    writes::replan_from(store, actor, vec![next], reason)
}

/// Take `id`, a block or a planned effort with no sets logged, out of the workout. A block left with no efforts goes
/// too.
pub fn remove(store: &mut Store, actor: &Value, which: Which, id: &str, reason: Option<&str>) -> Result<Vec<Value>> {
    let target = target(store, which)?;
    let mut payload = target.body();
    let Some(blocks) = payload.get_mut("blocks").and_then(Value::as_array_mut) else {
        return Err(invalid("the plan has no blocks"));
    };
    let holds = |b: &Value| b["efforts"].as_array().is_some_and(|e| e.iter().any(|e| text(&e["id"]) == id));
    let Some(at) = blocks.iter().position(|b| text(&b["id"]) == id || holds(b)) else {
        return Err(Error::NotFound(format!("{} has no block or exercise {id}", target.called)));
    };
    let whole = text(&blocks[at]["id"]) == id;
    let efforts = blocks[at].get_mut("efforts").and_then(Value::as_array_mut).into_iter().flatten();
    let going: Vec<String> = efforts.filter(|e| whole || text(&e["id"]) == id).map(|e| text(&e["id"])).collect();
    if let Some(sets) = going.iter().find_map(|e| target.done.get(e)) {
        let sets = if *sets == 1 { "a set".to_string() } else { format!("{sets} sets") };
        return Err(invalid(format!("{id} has {sets} logged; only what isn't done yet comes out")));
    }
    if let Some(list) = blocks[at].get_mut("efforts").and_then(Value::as_array_mut) {
        list.retain(|e| !going.contains(&text(&e["id"])));
    }
    if blocks[at]["efforts"].as_array().is_none_or(Vec::is_empty) {
        blocks.remove(at);
    }
    if blocks.is_empty() && target.kind == DAY {
        return Err(invalid("a workout keeps at least one exercise"));
    }
    let next = target.next(store, payload, &[])?;
    writes::replan_from(store, actor, vec![next], reason)
}

/// Change the plan to do the workout in progress, or a day not done yet, as it now stands: what was changed there is
/// changed in the plan's workout, less its weights, which are set week to week.
pub fn keep(
    store: &mut Store,
    actor: &Value,
    planned_session: Option<&str>,
    reason: Option<&str>,
) -> Result<Vec<Value>> {
    let day = planned(store, planned_session)?;
    let name = text(&day.current["payload"]["name"]);
    let (plan, workout) = part_of(&day.current["payload"])
        .ok_or_else(|| invalid(format!("{name} isn't a workout of a plan, so there's no plan to change")))?;
    let plan = in_plan(store, &plan, &workout)?;
    let mut body = plan.body();
    let mut own = json!({"blocks": day.current["payload"]["blocks"]});
    without_weights(store, &mut own);
    let base = if day.started { changes(store, &live(store)?, &day.id)?.0 } else { None };
    let then = base.map(|base| as_planned(store, &base)).transpose()?.flatten();
    let blocks = match then {
        Some(then) => combine::rebased(&then, &json!({"blocks": body["blocks"]}), &own)["blocks"].take(),
        None => own["blocks"].take(),
    };
    body["blocks"] = blocks;
    let next = plan.next(store, body, &[])?;
    if next.changes_nothing() {
        return Err(invalid(format!("the plan already has {name} that way")));
    }
    writes::replan_from(store, actor, vec![next], reason)
}

/// The blocks the plan had for a day when `written`, a version of it, was.
fn as_planned(store: &Store, written: &Value) -> Result<Option<Value>> {
    let Some((plan, workout)) = part_of(&written["payload"]) else { return Ok(None) };
    let then = plans::plan_before(store, &plan, written)?.unwrap_or_default();
    let found = then["workouts"].as_array().into_iter().flatten().find(|w| w["id"] == workout.as_str());
    Ok(found.map(|w| json!({"blocks": w["blocks"]})))
}

/// Take out the targets a plan can't have, such as a weight.
fn without_weights(store: &Store, payload: &mut Value) {
    let keep = |part: &mut Value| {
        let Some(metrics) = part.get_mut("metrics").and_then(Value::as_object_mut) else { return };
        metrics.retain(|code, _| store.contract.goes_on(code, "plan"));
        if metrics.is_empty() {
            put_or_take(part, "metrics", None);
        }
    };
    items_mut(payload, "blocks").for_each(keep);
    efforts_mut(payload).for_each(keep);
}
