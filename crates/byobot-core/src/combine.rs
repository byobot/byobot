//! Changes two writers made at once to a plan or a planned session, combined part by part: a block, an exercise, a target. What
//! only one of them changed stands, so your note and your agent's new weight both do. Where both changed one part in
//! different ways it stays a conflict, except an exercise's note: the rest combines, and the record keeps a version
//! for each note until you pick one. A plan's day takes in the plan's changes the same way, though there its own stand.
//! A location's equipment combines item by item.
//!
//! The server does it as it takes a phone's events, so the phone gets what they come to with the answer.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde_json::{Map, Value, json};

use crate::canonical::same;
use crate::contract::text;
use crate::error::Result;
use crate::live::{efforts, efforts_mut, put_or_take};
use crate::older::as_now;
use crate::plans;
use crate::store::{Change, Store};
use crate::writes::{PLANNED, without_notes};

const LOCATION: &str = "location";
const REASON: &str = "changes made at once, combined";

fn byobot() -> Value {
    json!({"kind": "agent", "id": "byobot"})
}

/// Whether byobot wrote this version by combining others.
pub(crate) fn wrote(event: &Value) -> bool {
    event["actor"] == byobot() && event["reason"] == REASON
}

/// The current versions of a plan or a planned session, the one that shows last, when they say the same but for their
/// exercises' notes; None while they differ in more.
pub(crate) fn versions(store: &Store, kind: &str, id: &str) -> Result<Option<Vec<Value>>> {
    let held = plans::versions(store, kind, id)?;
    let rest = |e: &Value| without_notes(&e["payload"]);
    let agree = held.iter().all(|e| e["op"] == "put") && held.windows(2).all(|w| same(&rest(&w[0]), &rest(&w[1])));
    Ok(agree.then_some(held))
}

/// The next version of a plan or a planned session, made from the one that shows; or, while notes for an exercise differ,
/// one for each version it has, so each keeps its note.
pub(crate) struct Next {
    pub kind: &'static str,
    pub id: String,
    /// The version each was made from, and what it says now.
    pub made: Vec<(Value, Value)>,
}

impl Next {
    /// `payload` is what `current` comes to. The notes of the efforts `noted` are as it has them in every version.
    pub(crate) fn new(
        store: &Store,
        kind: &'static str,
        id: String,
        current: Value,
        payload: Value,
        noted: &[String],
    ) -> Result<Next> {
        let versions = versions(store, kind, &id)?.filter(|v| !v.is_empty()).unwrap_or_else(|| vec![current.clone()]);
        let before = notes(&current["payload"]);
        let made = versions.into_iter().map(|version| {
            let theirs = notes(&version["payload"]);
            let mut out = payload.clone();
            for e in efforts_mut(&mut out) {
                let id = text(&e["id"]);
                let kept = !noted.contains(&id) && before.get(&id) == Some(&e["notes"]);
                if let Some(note) = theirs.get(&id).filter(|_| kept) {
                    put_or_take(e, "notes", Some(note.clone()).filter(|n| !n.is_null()));
                }
            }
            (version, out)
        });
        Ok(Next { kind, id, made: made.collect() })
    }

    pub(crate) fn changes_nothing(&self) -> bool {
        self.made.iter().all(|(version, payload)| same(&version["payload"], payload))
    }
}

/// The exercises two writers gave different notes at once, by planned effort: each note, who wrote it and when. None
/// unless the record's versions differ in notes alone.
pub(crate) fn differing_notes(store: &Store, kind: &str, id: &str) -> Result<Option<BTreeMap<String, Vec<Value>>>> {
    let Some(versions) = versions(store, kind, id)?.filter(|v| v.len() > 1) else { return Ok(None) };
    let versions: Vec<_> = versions.iter().map(|v| notes(&v["payload"])).collect();
    let mut out: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut history = store.history(kind, id)?;
    history.sort_by_key(|e| (text(&e["hlc"]), text(&e["id"])));
    for (effort, note) in versions.iter().flatten().filter(|(_, note)| !note.is_null()) {
        let said = out.entry(effort.clone()).or_default();
        let first = history.iter().find(|e| notes(&e["payload"]).get(effort) == Some(note));
        if let Some(e) = first.filter(|_| !said.iter().any(|s| s["notes"] == *note)) {
            said.push(json!({"notes": note, "by": e["actor"], "at": e["ts"]}));
        }
    }
    out.retain(|_, said| said.len() > 1);
    Ok(Some(out))
}

/// Each planned effort's note, null where it has none, by its id.
pub(crate) fn notes(payload: &Value) -> BTreeMap<String, Value> {
    efforts(payload).map(|e| (text(&e["id"]), e["notes"].clone())).collect()
}

/// Combine what can be of the plans, planned sessions and locations `events` changed. One that can't be written, as when
/// the disk is full or it grows too long, stays a conflict for the person.
pub(crate) fn catch_up(store: &mut Store, events: &[Value]) {
    let records = events.iter().map(|e| (text(&e["record"]["kind"]), text(&e["record"]["id"])));
    let combines = |kind: &str| PLANNED.contains(&kind) || kind == LOCATION;
    for (kind, id) in records.filter(|(kind, _)| combines(kind)).collect::<BTreeSet<_>>() {
        settle(store, &kind, id).ok();
    }
}

fn settle(store: &mut Store, kind: &str, id: String) -> Result<()> {
    let Some(record) = store.record(kind, &id)?.filter(|r| r.conflict) else { return Ok(()) };
    let mut history: Vec<Value> = store.history(kind, &id)?.into_iter().map(as_now).collect();
    let laid_out = plans::laid_out_first(store, kind, &id, &mut history)?;
    let Some(payloads) = combined(&history, &record.heads, laid_out.as_ref()) else { return Ok(()) };
    let change = |payload| Change {
        kind: kind.into(),
        id: id.clone(),
        op: "put".into(),
        payload: Some(payload),
        prev: Some(record.heads.clone()),
        reason: Some(REASON.into()),
        ..Change::default()
    };
    store.write(&byobot(), &payloads.into_iter().map(change).collect::<Vec<_>>()).map(drop)
}

/// What the versions `heads` in a record's `history` come to: one payload, or one for each note both changed. None when
/// they can't be combined any further. Versions made from none here were made from `first`, if there is one.
fn combined(history: &[Value], heads: &[String], first: Option<&Value>) -> Option<Vec<Value>> {
    let held: BTreeMap<String, &Value> = history.iter().map(|e| (text(&e["id"]), e)).collect();
    let payload = |id: &String| held.get(id).filter(|e| e["op"] == "put").map(|e| &e["payload"]);
    let now: Vec<Option<&Value>> = heads.iter().map(|h| payload(h).map(Some)).collect::<Option<_>>()?;
    let mut bases: Vec<Option<&Value>> =
        shared(&held, heads).iter().map(|b| payload(b).map(Some)).collect::<Option<_>>()?;
    if bases.is_empty() {
        bases.push(Some(first?));
    }
    let mut out: Vec<Value> = vec![];
    for own in 0..now.len() {
        let made = part(Shape::Record, &bases, &now, Own { at: own, stands: false }).ok()??;
        if !unique_ids(&made) {
            return None;
        }
        if !out.iter().any(|o| same(o, &made)) {
            out.push(made);
        }
    }
    let nothing_new = out.iter().all(|o| now.iter().flatten().any(|n| same(o, n)));
    (out.len() < now.len() || !nothing_new).then_some(out)
}

/// The latest versions that every one of `heads` was made from.
fn shared(held: &BTreeMap<String, &Value>, heads: &[String]) -> Vec<String> {
    let before = |from: &str| {
        let (mut seen, mut stack) = (HashSet::new(), vec![from.to_string()]);
        while let Some(id) = stack.pop() {
            for prev in held.get(&id).into_iter().flat_map(|e| e["prev"].as_array().into_iter().flatten()) {
                if seen.insert(text(prev)) {
                    stack.push(text(prev));
                }
            }
        }
        seen
    };
    let mut all: Vec<HashSet<String>> = heads.iter().map(|h| before(h)).collect();
    let mut common = all.pop().unwrap_or_default();
    common.retain(|id| all.iter().all(|seen| seen.contains(id)));
    let older: HashSet<String> = common.iter().flat_map(|id| before(id)).collect();
    let mut latest: Vec<String> = common.into_iter().filter(|id| !older.contains(id)).collect();
    latest.sort();
    latest
}

/// `own`, made from `then`, with what changed from `then` to `now` since. Where both changed a part `own`'s stands.
pub(crate) fn rebased(then: &Value, now: &Value, own: &Value) -> Value {
    let made = part(Shape::Record, &[Some(then)], &[Some(own), Some(now)], Own { at: 0, stands: true });
    made.ok().flatten().filter(unique_ids).unwrap_or_else(|| own.clone())
}

fn unique_ids(payload: &Value) -> bool {
    let mut seen = HashSet::new();
    efforts(payload).all(|e| seen.insert(text(&e["id"])))
}

/// Both changed one part, in different ways.
struct Clash;

/// What a part comes to, none when it's gone.
type Combined = std::result::Result<Option<Value>, Clash>;

/// Which of the versions is one's own: a note they each rewrote is as it has it, and so is every part when it stands.
#[derive(Clone, Copy)]
struct Own {
    at: usize,
    stands: bool,
}

/// What a part of a record is made of.
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    /// The whole of it, or a plan's workout.
    Record,
    /// What a location has, where no list is everything.
    Equipment,
    /// Workouts, blocks or efforts, each known by its id.
    List,
    Block,
    Effort,
    Targets,
    Note,
    /// One value, such as a target or a day.
    Whole,
}

impl Shape {
    fn of(self, key: &str) -> Shape {
        match (self, key) {
            (Shape::Record, "workouts" | "blocks") | (Shape::Block, "efforts") => Shape::List,
            (Shape::Block | Shape::Effort, "metrics") => Shape::Targets,
            (Shape::Effort, "notes") => Shape::Note,
            (Shape::Record, "equipment") => Shape::Equipment,
            _ => Shape::Whole,
        }
    }
}

type Held<'a> = Option<&'a Value>;

fn among(values: &[Held], v: Held) -> bool {
    values.iter().any(|b| match (b, v) {
        (Some(b), Some(v)) => same(b, v),
        (None, None) => true,
        _ => false,
    })
}

/// What one part comes to: what the versions `now` that changed it say, `bases` being what they were made from. Each may
/// lack it.
fn part(shape: Shape, bases: &[Held], now: &[Held], own: Own) -> Combined {
    let mut changed: Vec<Held> = vec![];
    for v in now.iter().filter(|v| !among(bases, **v)) {
        if !among(&changed, *v) {
            changed.push(*v);
        }
    }
    match changed[..] {
        [] if now.iter().all(|v| among(&now[..1], *v)) => return Ok(now[0].cloned()),
        [one] => return Ok(one.cloned()),
        _ => {}
    }
    let swapped =
        |vs: &[Held]| vs.windows(2).any(|w| w[0].map(|e| &e["activity_id"]) != w[1].map(|e| &e["activity_id"]));
    let whole = shape == Shape::Whole || shape == Shape::Effort && swapped(now);
    match shape {
        _ if own.stands && (whole || now.iter().any(Option::is_none)) => Ok(now[own.at].cloned()),
        _ if whole => Err(Clash),
        Shape::Note => {
            let written = changed.iter().copied().flatten().next();
            Ok(now[own.at].filter(|n| written.is_none() || !among(bases, Some(n))).or(written).cloned())
        }
        Shape::List => list(bases, now, own),
        Shape::Equipment => equipment(bases, now),
        _ => fields(shape, bases, now, own),
    }
}

/// An object, each of its fields a part of its own.
fn fields(shape: Shape, bases: &[Held], now: &[Held], own: Own) -> Combined {
    let now: Vec<&Map<String, Value>> =
        now.iter().map(|v| v.and_then(Value::as_object)).collect::<Option<_>>().ok_or(Clash)?;
    let mut out = Map::new();
    let keys = now.iter().flat_map(|m| m.keys());
    for key in keys.collect::<BTreeSet<_>>() {
        let was: Vec<Held> = bases.iter().map(|b| b.and_then(|b| b.get(key))).collect();
        let is: Vec<Held> = now.iter().map(|n| n.get(key)).collect();
        if let Some(v) = part(shape.of(key), &was, &is, own)? {
            out.insert(key.clone(), v);
        }
    }
    Ok(Some(out.into()))
}

/// Each item is there unless a version took it out, and also when one added it. A version that went back to everything
/// has no items to combine.
fn equipment(bases: &[Held], now: &[Held]) -> Combined {
    let lists: Vec<&Vec<Value>> =
        now.iter().map(|v| v.and_then(Value::as_array)).collect::<Option<_>>().ok_or(Clash)?;
    let has = |list: &Held, item: &str| list.is_none_or(|l| l.as_array().is_some_and(|l| l.iter().any(|i| i == item)));
    let listed = lists.into_iter().flatten().filter_map(Value::as_str);
    let stays = |item: &&str| {
        let was = bases.iter().any(|b| has(b, item));
        if was { now.iter().all(|n| has(n, item)) } else { now.iter().any(|n| has(n, item)) }
    };
    Ok(Some(listed.collect::<BTreeSet<_>>().into_iter().filter(stays).collect()))
}

/// The ids in a list of workouts, blocks or efforts, in order.
fn ids(list: Held<'_>) -> Option<Vec<&str>> {
    list?.as_array()?.iter().map(|i| i["id"].as_str()).collect()
}

fn with_id<'a>(list: Held<'a>, id: &str) -> Held<'a> {
    list?.as_array()?.iter().find(|i| i["id"] == id)
}

/// Workouts, blocks or efforts by id. One a version added goes after what it followed there, or last if it was last. One it took
/// out goes, and an order only one version changed stands.
fn list(bases: &[Held], now: &[Held], own: Own) -> Combined {
    let orders: Vec<Vec<&str>> = now.iter().map(|v| ids(*v)).collect::<Option<_>>().ok_or(Clash)?;
    let mut made: BTreeMap<&str, Value> = BTreeMap::new();
    for id in orders.iter().flatten().copied().collect::<BTreeSet<_>>() {
        let was: Vec<Held> = bases.iter().map(|b| with_id(*b, id)).collect();
        let is: Vec<Held> = now.iter().map(|n| with_id(*n, id)).collect();
        let holds = |key: &str| is.iter().flatten().any(|v| v.get(key).is_some());
        let shape = if holds("blocks") {
            Shape::Record
        } else if holds("efforts") {
            Shape::Block
        } else {
            Shape::Effort
        };
        if let Some(v) = part(shape, &was, &is, own)? {
            made.insert(id, v);
        }
    }
    let shared = |id: &&str| made.contains_key(id) && orders.iter().all(|o| o.contains(id));
    let order = |o: &[&str]| json!(o.iter().copied().filter(|id| shared(id)).collect::<Vec<_>>());
    let was: Vec<Value> = bases.iter().filter_map(|b| ids(*b)).map(|o| order(&o)).collect();
    let is: Vec<Value> = orders.iter().map(|o| order(o)).collect();
    let (was, is): (Vec<Held>, Vec<Held>) = (was.iter().map(Some).collect(), is.iter().map(Some).collect());
    let agreed = part(Shape::Whole, &was, &is, own)?.unwrap_or_default();
    let mut placed: Vec<&str> = agreed.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    for theirs in &orders {
        let mut at = 0;
        for (i, id) in theirs.iter().enumerate().filter(|(_, id)| made.contains_key(*id)) {
            let there = placed.iter().position(|p| p == id).unwrap_or_else(|| {
                let last = !theirs[i..].iter().any(|next| placed.contains(next));
                let to = if last { placed.len() } else { at };
                placed.insert(to, id);
                to
            });
            at = there + 1;
        }
    }
    Ok(Some(placed.iter().filter_map(|id| made.remove(id)).collect()))
}
