//! The plan you follow laid out on dates. Nothing is written for a day until it is started or differs from the plan,
//! so a change to the plan reaches every day not started yet, and an odd week leaves the plan as it is.
//!
//! A day's id is made from its plan, its workout and its date, so two devices that write the same day write one record.
//! Its record names the workout it is a day of. A day moved to another date keeps its id.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use jiff::Span;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use rusqlite::types::Value as SqlValue;
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::combine;
use crate::contract::text;
use crate::error::{Error, Result, invalid};
use crate::hlc::Reading;
use crate::ids;
use crate::live::{efforts_mut, put_or_take};
use crate::older::as_now;
use crate::reads::objects;
use crate::review;
use crate::store::{Store, order_key};
use crate::time;
use crate::weights::{Occasion, Weights};
use crate::writes::{self, New};

pub(crate) const DAY: &str = "planned_session";
const FOLLOWED: &str = "followed_plans";
const WEEKDAYS: [&str; 7] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];
/// How far from today, or from the day it's now on, a day's own date is looked for.
const REACH: i64 = 400;

/// Whether `id` is a plan's day's: the only UUIDv5 a planned session has.
pub(crate) fn is_day(id: &str) -> bool {
    Uuid::parse_str(id).is_ok_and(|id| id.get_version_num() == 5)
}

fn day_id(plan: &str, workout: &str, date: Date) -> Result<String> {
    let plan = Uuid::parse_str(plan).map_err(|_| invalid(format!("{plan} isn't a UUID")))?;
    ids::derived(&plan, &json!([workout, date.to_string()])).map_err(|_| invalid("not JSON"))
}

pub(crate) fn plus(date: Date, days: i64) -> Date {
    date.checked_add(Span::new().days(days)).unwrap_or(date)
}

pub(crate) fn monday(date: Date) -> Date {
    plus(date, -i64::from(date.weekday().to_monday_zero_offset()))
}

/// Which plan is followed from a date on, until the next entry; none is a break.
#[derive(Clone, PartialEq)]
struct Followed {
    from: Date,
    plan: Option<String>,
}

fn followed(store: &Store) -> Result<Vec<Followed>> {
    let found = store.current("setting", FOLLOWED)?;
    let entries = found.as_ref().and_then(|e| e["payload"]["value"].as_array()).into_iter().flatten();
    let entry = |e: &Value| {
        Some(Followed { from: time::date(e["from"].as_str()?)?, plan: e["plan_id"].as_str().map(String::from) })
    };
    let mut out: Vec<Followed> = entries.filter_map(entry).collect();
    out.sort_by_key(|e| e.from);
    Ok(out)
}

/// Where the plan puts a workout.
#[derive(Clone)]
pub(crate) struct Slot {
    pub id: String,
    pub plan: String,
    pub date: Date,
    /// The workout's place in its plan.
    at: usize,
    workout: Value,
}

/// A workout to do on a day: one a plan puts there, or a planned session of its own.
pub(crate) struct Day {
    pub id: String,
    /// Where its plan put it, for a plan's day.
    pub slot: Option<Slot>,
    /// Its record's current version, if one was written.
    pub event: Option<Value>,
    /// What it says now. A day not started has the plan's changes since it was written, under its own.
    pub payload: Value,
    /// The session that carries it out, none for sets logged without one, and when it started.
    pub started: Option<(Option<String>, i64)>,
}

impl Day {
    pub(crate) fn date(&self) -> &str {
        self.payload["time"]["start"].as_str().and_then(|s| s.get(..10)).unwrap_or_default()
    }

    /// Where the day comes from and who did it, on `out`.
    pub(crate) fn placed(&self, out: &mut Value) {
        if let Some(slot) = &self.slot {
            out["plan_id"] = slot.plan.as_str().into();
            out["workout_id"] = slot.workout["id"].clone();
            let date = slot.date.to_string();
            if date != self.date() {
                out["moved_from"] = date.into();
            }
            if self.event.is_some() && self.started.is_none() {
                out["changed"] = true.into();
            }
        }
        if let Some((Some(session), _)) = &self.started {
            out["session_id"] = session.as_str().into();
        }
    }

    /// As `Store::current` gives a record, though the event has no id when none was written.
    pub(crate) fn current(&self) -> Value {
        let mut event =
            self.event.clone().unwrap_or_else(|| json!({"id": null, "record": {"kind": DAY, "id": self.id}}));
        event["payload"] = self.payload.clone();
        event
    }
}

pub(crate) struct Calendar<'a> {
    store: &'a Store,
    zone: Option<TimeZone>,
    followed: Vec<Followed>,
    versions: RefCell<BTreeMap<String, Rc<Vec<Value>>>>,
}

impl<'a> Calendar<'a> {
    pub(crate) fn new(store: &'a Store) -> Result<Calendar<'a>> {
        Ok(Calendar { store, zone: writes::zone(store)?, followed: followed(store)?, versions: RefCell::default() })
    }

    /// Midnight as `date` starts, where the person is.
    fn midnight(&self, date: Date) -> Result<String> {
        let out_of_range = || invalid(format!("{date} is out of range"));
        let at = time::local(&format!("{date}T00:00:00"), self.zone.as_ref()).map_err(|_| out_of_range())?;
        at.ok_or_else(out_of_range)
    }

    /// The versions of `plan` in clock order.
    fn versions(&self, plan: &str) -> Result<Rc<Vec<Value>>> {
        if let Some(held) = self.versions.borrow().get(plan) {
            return Ok(held.clone());
        }
        let mut history = self.store.history("plan", plan)?;
        history.sort_by_cached_key(order_key);
        let history = Rc::new(history.into_iter().map(as_now).collect::<Vec<_>>());
        self.versions.borrow_mut().insert(plan.into(), history.clone());
        Ok(history)
    }

    /// `plan` as it stood just before `at` in clock order.
    fn plan_before(&self, plan: &str, at: &(Reading, String)) -> Result<Option<Value>> {
        let versions = self.versions(plan)?;
        let last = versions.iter().rev().find(|e| order_key(e) < *at);
        Ok(last.filter(|e| e["op"] == "put" && e["erased_by"].is_null()).map(|e| e["payload"].clone()))
    }

    /// `plan` as it stood when `date` ended: today and later, as it is now.
    pub(crate) fn plan_on(&self, plan: &str, date: Date) -> Result<Option<Value>> {
        self.plan_before(plan, &self.end_of(date)?)
    }

    fn end_of(&self, date: Date) -> Result<(Reading, String)> {
        let end = self.midnight(plus(date, 1))?;
        let end = time::parse(&end).and_then(time::Written::moment).map_or(0, time::Moment::millis);
        Ok((Reading::new(u64::try_from(end).unwrap_or(0), 0), String::new()))
    }

    /// The plan followed on `date`, if any.
    pub(crate) fn followed_on(&self, date: Date) -> Option<&str> {
        self.followed.iter().rev().find(|e| e.from <= date)?.plan.as_deref()
    }

    /// The workouts the plan followed on `date` puts there. One without exercises isn't put anywhere.
    fn slots(&self, date: Date) -> Result<Vec<Slot>> {
        let Some(plan) = self.followed_on(date) else { return Ok(vec![]) };
        let Some(payload) = self.plan_on(plan, date)? else { return Ok(vec![]) };
        let weekday = WEEKDAYS[date.weekday().to_monday_zero_offset() as usize];
        let on = |w: &Value| {
            let days = w["days"].as_array().is_some_and(|days| days.iter().any(|d| d == weekday));
            days && w["blocks"].as_array().is_some_and(|b| !b.is_empty())
        };
        let workouts = payload["workouts"].as_array().into_iter().flatten().enumerate().filter(|(_, w)| on(w));
        workouts
            .map(|(at, workout)| {
                let id = day_id(plan, &text(&workout["id"]), date)?;
                Ok(Slot { id, plan: plan.into(), date, at, workout: workout.clone() })
            })
            .collect()
    }

    /// A planned session for `workout` on `date`, as its plan has it.
    fn laid_out(&self, plan: &str, workout: &Value, date: Date) -> Result<Value> {
        let mut payload = json!({
            "time": {"start": self.midnight(date)?, "end": self.midnight(plus(date, 1))?},
            "links": {"part_of": {"kind": "plan", "id": plan, "part": workout["id"]}},
        });
        for key in ["name", "location_id", "blocks", "notes"] {
            put_or_take(&mut payload, key, workout.get(key).cloned());
        }
        Ok(payload)
    }

    /// `event`, a version of a plan's day not started, with what changed in the plan since. Where both changed a part
    /// the day's own stands.
    pub(crate) fn caught_up(&self, mut event: Value, date: Date) -> Result<Value> {
        let part_of = &event["payload"]["links"]["part_of"];
        let (plan, workout) = (text(&part_of["id"]), part_of["part"].clone());
        let laid = |payload: Option<Value>| {
            let workouts = payload.as_ref().and_then(|p| p["workouts"].as_array()).into_iter().flatten();
            let found = workouts.into_iter().find(|w| w["id"] == workout);
            found.map(|w| self.laid_out(&plan, w, date)).transpose()
        };
        let written = order_key(&event);
        let then = laid(self.plan_before(&plan, &written)?)?;
        let now = laid(self.plan_before(&plan, &self.end_of(date)?.max(written))?)?;
        if let (Some(then), Some(now)) = (then, now) {
            event["payload"] = combine::rebased(&then, &now, &event["payload"]);
        }
        Ok(event)
    }

    /// The date the plan put the day `event` is a version of.
    fn own_date(&self, id: &str, event: &Value) -> Result<Option<Date>> {
        let part_of = &event["payload"]["links"]["part_of"];
        let (Some(plan), Some(workout)) = (part_of["id"].as_str(), part_of["part"].as_str()) else { return Ok(None) };
        let on = event["payload"]["time"]["start"].as_str().and_then(|s| time::date(s.get(..10)?));
        let Some(on) = on.filter(|_| is_day(id)) else { return Ok(None) };
        for days in (0..=REACH).flat_map(|n| [n, -n]) {
            let date = plus(on, days);
            if day_id(plan, workout, date)? == id {
                return Ok(Some(date));
            }
        }
        Ok(None)
    }

    /// Fill in the weights of `day` in `payload`, and say for each planned effort where its weight is from.
    pub(crate) fn weigh(&self, weights: &Weights, day: &Day, payload: &mut Value) -> Result<BTreeMap<String, Value>> {
        let Some(on) = time::date(day.date()) else { return Ok(BTreeMap::new()) };
        let part_of = &day.payload["links"]["part_of"];
        let plan = match part_of["id"].as_str().filter(|_| part_of["kind"] == "plan") {
            Some(plan) => self.plan_on(plan, on)?,
            None => None,
        };
        let location = day.payload["location_id"].as_str();
        let repeat = plan.is_some_and(|p| p["weights"] == "repeat");
        weights.fill(payload, &Occasion { on, before: day.started.as_ref().map(|(_, at)| *at), location, repeat })
    }

    /// The session or, without one, the first set that carries out the day `id`.
    fn started(&self, id: &str) -> Result<Option<(Option<String>, i64)>> {
        let sql = "SELECT id, start_ms FROM sessions WHERE planned_session_id = ?1 UNION ALL \
                   SELECT NULL, min(start_ms) FROM efforts WHERE planned_session_id = ?1 HAVING count(*) > 0 LIMIT 1";
        let found = objects(self.store, sql, &[SqlValue::Text(id.into())])?.pop();
        Ok(found.map(|r| (r["id"].as_str().map(String::from), r["start_ms"].as_i64().unwrap_or_default())))
    }

    /// The day or planned session `id`, whether or not a record was written for it.
    pub(crate) fn day(&self, id: &str) -> Result<Option<Day>> {
        if let Some(event) = self.store.current(DAY, id)? {
            return self.written(id, event).map(Some);
        }
        if !is_day(id) || self.store.record(DAY, id)?.is_some_and(|r| r.erased) {
            return Ok(None);
        }
        let today = writes::today(self.store)?;
        for days in (0..=REACH).flat_map(|n| [n, -n]) {
            if let Some(slot) = self.slots(plus(today, days))?.into_iter().find(|s| s.id == id) {
                return self.unwritten(slot).map(Some);
            }
        }
        Ok(None)
    }

    fn written(&self, id: &str, event: Value) -> Result<Day> {
        let started = self.started(id)?;
        let date = self.own_date(id, &event)?;
        let slot = match date {
            Some(date) => self.slots(date)?.into_iter().find(|s| s.id == id),
            None => None,
        };
        let payload = match date.filter(|_| started.is_none()) {
            Some(date) => self.caught_up(event.clone(), date)?["payload"].take(),
            None => event["payload"].clone(),
        };
        Ok(Day { id: id.into(), slot, event: Some(event), payload, started })
    }

    fn unwritten(&self, slot: Slot) -> Result<Day> {
        let payload = self.laid_out(&slot.plan, &slot.workout, slot.date)?;
        Ok(Day { id: slot.id.clone(), started: self.started(&slot.id)?, slot: Some(slot), event: None, payload })
    }

    /// Every workout planned from `first` to `last`, in order. A plan's day someone changed goes when its plan no longer
    /// has it, unless it was started.
    pub(crate) fn days(&self, first: Date, last: Date) -> Result<Vec<Day>> {
        let mut out = vec![];
        let mut date = first;
        while date <= last {
            for slot in self.slots(date)? {
                if self.store.record(DAY, &slot.id)?.is_none_or(|r| !r.live && !r.erased) {
                    out.push(self.unwritten(slot)?);
                }
            }
            date = plus(date, 1);
        }
        out.extend(self.records(first, last)?);
        Self::sort(&mut out);
        Ok(out)
    }

    /// The planned sessions that have a record, from `first` to `last`.
    fn records(&self, first: Date, last: Date) -> Result<Vec<Day>> {
        let mut out = vec![];
        let sql = "SELECT id FROM planned_sessions WHERE local_date >= ? AND local_date <= ?";
        for r in objects(self.store, sql, &[SqlValue::Text(first.to_string()), SqlValue::Text(last.to_string())])? {
            let id = text(&r["id"]);
            let Some(event) = self.store.current(DAY, &id)? else { continue };
            let day = self.written(&id, event)?;
            if !is_day(&id) || day.slot.is_some() || day.started.is_some() {
                out.push(day);
            }
        }
        Ok(out)
    }

    /// The planned sessions after `date` that have a record, in order.
    pub(crate) fn written_after(&self, date: Date) -> Result<Vec<Day>> {
        let mut out = self.records(plus(date, 1), Date::MAX)?;
        Self::sort(&mut out);
        Ok(out)
    }

    fn sort(days: &mut [Day]) {
        let start = |d: &Day| d.payload["time"]["start"].as_str().and_then(time::parse).and_then(time::Written::moment);
        days.sort_by_cached_key(|d| {
            let at = d.slot.as_ref().map_or(usize::MAX, |s| s.at);
            (d.date().to_string(), start(d).map(time::Moment::millis), at, d.id.clone())
        });
    }
}

/// `plan` as it stood when `event` was written.
pub(crate) fn plan_before(store: &Store, plan: &str, event: &Value) -> Result<Option<Value>> {
    Calendar::new(store)?.plan_before(plan, &order_key(event))
}

/// The planned session `id` as it stands, written or not, as `Store::current` gives a record.
pub(crate) fn current(store: &Store, id: &str) -> Result<Option<Value>> {
    Ok(Calendar::new(store)?.day(id)?.map(|d| d.current()))
}

/// The current versions of a plan or a planned session. Those of a plan's day not started have the plan's changes since.
pub(crate) fn versions(store: &Store, kind: &str, id: &str) -> Result<Vec<Value>> {
    let heads = store.record(kind, id)?.map(|r| r.heads).unwrap_or_default();
    let held: Vec<Value> = heads.iter().filter_map(|h| store.event(h).transpose()).collect::<Result<_>>()?;
    let held: Vec<Value> = held.into_iter().map(as_now).collect();
    if kind != DAY || !is_day(id) {
        return Ok(held);
    }
    let calendar = Calendar::new(store)?;
    if calendar.started(id)?.is_some() {
        return Ok(held);
    }
    let caught_up = |e: Value| match calendar.own_date(id, &e)? {
        Some(date) => calendar.caught_up(e, date),
        None => Ok(e),
    };
    held.into_iter().map(caught_up).collect()
}

/// What a plan's day in conflict was first written from: the day as the plan has it now, with its versions in `history`
/// brought up to the same plan. None for a day started, and for any other record.
pub(crate) fn laid_out_first(store: &Store, kind: &str, id: &str, history: &mut [Value]) -> Result<Option<Value>> {
    if kind != DAY || !is_day(id) {
        return Ok(None);
    }
    let calendar = Calendar::new(store)?;
    let Some(slot) = calendar.day(id)?.filter(|d| d.started.is_none()).and_then(|d| d.slot) else { return Ok(None) };
    for e in history.iter_mut().filter(|e| e["op"] == "put") {
        *e = calendar.caught_up(e.take(), slot.date)?;
    }
    calendar.laid_out(&slot.plan, &slot.workout, slot.date).map(Some)
}

/// The day `id` as it stands now, to be written as it starts at `location` with the weights for there; none if it isn't
/// a plan's or was started before.
pub(crate) fn to_start(
    store: &Store,
    id: &str,
    before: Option<i64>,
    location: Option<String>,
) -> Result<Option<(Option<Value>, Value)>> {
    let calendar = Calendar::new(store)?;
    let Some(mut day) = calendar.day(id)?.filter(|d| is_day(id) && d.started.is_none()) else { return Ok(None) };
    if let Some(location) = location {
        day.payload["location_id"] = location.into();
    }
    let mut payload = day.payload.clone();
    day.started = before.map(|at| (None, at));
    calendar.weigh(&Weights::new(store)?, &day, &mut payload)?;
    Ok(Some((day.event, payload)))
}

/// The planned session `id` with each exercise's name, weight and last time, as it's read.
pub(crate) fn read(store: &Store, id: &str) -> Result<Option<Value>> {
    let calendar = Calendar::new(store)?;
    let Some(day) = calendar.day(id)? else { return Ok(None) };
    let mut payload = day.payload.clone();
    let said = calendar.weigh(&Weights::new(store)?, &day, &mut payload)?;
    name_efforts(&mut payload, &names(store)?, said);
    Ok(Some(payload))
}

fn write_followed(store: &mut Store, actor: &Value, entries: Vec<Followed>) -> Result<Vec<Value>> {
    let mut kept: Vec<Followed> = vec![];
    for e in entries {
        if kept.last().map_or(e.plan.is_some(), |last| last.plan != e.plan) {
            kept.push(e);
        }
    }
    let value: Vec<Value> = kept
        .into_iter()
        .map(|e| {
            let mut entry = Map::from_iter([("from".to_string(), e.from.to_string().into())]);
            entry.extend(e.plan.map(|p| ("plan_id".to_string(), p.into())));
            entry.into()
        })
        .collect();
    let Some(found) = store.current("setting", FOLLOWED)? else {
        let setting = New { kind: "setting".into(), id: Some(FOLLOWED.into()), payload: json!({"value": value}) };
        return writes::log(store, actor, &[setting]);
    };
    if found["payload"]["value"] == json!(value) {
        return Err(invalid("that's what you follow already"));
    }
    Ok(vec![writes::edit(store, actor, "setting", FOLLOWED, &json!({"value": value}))?])
}

fn given(date: Option<&str>, name: &str) -> Result<Option<Date>> {
    let read = |d: &str| {
        time::date(d).ok_or_else(|| invalid(format!("{name} must be a date such as 2026-11-23, not {}", json!(d))))
    };
    date.map(read).transpose()
}

/// Follow `plan` from a date on, today if none is given, or up to `until`, after which what was followed goes on.
pub(crate) fn follow(
    store: &mut Store,
    actor: &Value,
    plan: &str,
    from: Option<&str>,
    until: Option<&str>,
) -> Result<Vec<Value>> {
    if store.current("plan", plan)?.is_none() {
        return Err(Error::NotFound(format!("no plan {plan}")));
    }
    let from = given(from, "from")?.map_or_else(|| writes::today(store), Ok)?;
    let until = given(until, "until")?;
    if until.is_some_and(|until| until < from) {
        return Err(invalid("until is before from"));
    }
    let was = followed(store)?;
    let mut entries: Vec<Followed> = was.iter().filter(|e| e.from < from).cloned().collect();
    entries.push(Followed { from, plan: Some(plan.into()) });
    if let Some(until) = until {
        let after = plus(until, 1);
        let then = was.iter().rev().find(|e| e.from <= after).and_then(|e| e.plan.clone());
        entries.push(Followed { from: after, plan: then });
        entries.extend(was.into_iter().filter(|e| e.from > after));
    }
    write_followed(store, actor, entries)
}

/// Follow no plan from a date on, today if none is given.
pub(crate) fn stop(store: &mut Store, actor: &Value, from: Option<&str>) -> Result<Vec<Value>> {
    let from = given(from, "from")?.map_or_else(|| writes::today(store), Ok)?;
    if followed_from(store, from)?.is_empty() {
        return Err(invalid(format!("no plan is followed from {from} on")));
    }
    let mut entries: Vec<Followed> = followed(store)?.into_iter().filter(|e| e.from < from).collect();
    entries.push(Followed { from, plan: None });
    write_followed(store, actor, entries)
}

/// The plan followed today and its weeks, from the Monday of `from`'s: each day with its exercises.
pub(crate) fn now(store: &Store, from: Option<&str>, weeks: i64) -> Result<Value> {
    let today = writes::today(store)?;
    let first = monday(given(from, "from")?.unwrap_or(today));
    let last = plus(first, weeks * 7 - 1);
    let calendar = Calendar::new(store)?;
    let plan = match calendar.followed_on(today) {
        Some(plan) => store.current("plan", plan)?.map(|e| (plan.to_string(), e["payload"].clone())),
        None => None,
    };
    let names = names(store)?;
    let plan = plan.map(|(id, mut payload)| {
        name_efforts(&mut payload, &names, BTreeMap::new());
        let mut out = Map::from_iter([("id".to_string(), id.into())]);
        out.extend(payload.as_object().cloned().unwrap_or_default());
        Value::Object(out)
    });
    let followed: Vec<Value> = calendar
        .followed
        .iter()
        .map(|e| {
            let name = e.plan.as_deref().map(|p| review::plan(store, p)).transpose()?.flatten();
            Ok(json!({"from": e.from.to_string(), "plan_id": e.plan, "name": name.map(|p| p["name"].clone())}))
        })
        .collect::<Result<_>>()?;
    let weights = Weights::new(store)?;
    let days = calendar.days(first, last)?.into_iter().map(|d| shown(&calendar, &weights, &d, &names));
    let days: Vec<Value> = days.collect::<Result<_>>()?;
    Ok(json!({"today": today.to_string(), "from": first.to_string(), "to": last.to_string(), "plan": plan,
        "followed": followed, "days": days}))
}

/// Each activity's name by its id.
pub(crate) fn names(store: &Store) -> Result<BTreeMap<String, Value>> {
    let rows = objects(store, "SELECT id, name FROM activities", &[])?;
    Ok(rows.into_iter().map(|r| (text(&r["id"]), r["name"].clone())).collect())
}

/// Each planned effort with its exercise's name and what's said of its weight.
fn name_efforts(payload: &mut Value, names: &BTreeMap<String, Value>, mut weights: BTreeMap<String, Value>) {
    for e in efforts_mut(payload) {
        e["name"] = names.get(&text(&e["activity_id"])).cloned().unwrap_or_default();
        put_or_take(e, "weight", weights.remove(&text(&e["id"])));
    }
}

fn shown(calendar: &Calendar, weights: &Weights, day: &Day, names: &BTreeMap<String, Value>) -> Result<Value> {
    let mut out = json!({"id": day.id, "local_date": day.date()});
    day.placed(&mut out);
    let mut payload = day.payload.clone();
    let said = calendar.weigh(weights, day, &mut payload)?;
    name_efforts(&mut payload, names, said);
    if let (Some(out), Value::Object(payload)) = (out.as_object_mut(), payload) {
        out.extend(payload);
    }
    Ok(out)
}

/// The ids of the plans followed at any time from `date` on, the one followed then first.
pub(crate) fn followed_from(store: &Store, date: Date) -> Result<Vec<String>> {
    let calendar = Calendar::new(store)?;
    let now = calendar.followed_on(date).map(String::from);
    let later = calendar.followed.iter().filter(|e| e.from > date).filter_map(|e| e.plan.clone());
    let mut seen = BTreeSet::new();
    Ok(now.into_iter().chain(later).filter(|p| seen.insert(p.clone())).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_week_starts_on_its_monday() {
        let days = ["2026-11-16", "2026-11-18", "2026-11-22", "2026-11-23"];
        let mondays = days.map(|d| monday(time::date(d).unwrap()).to_string());
        assert_eq!(mondays, ["2026-11-16", "2026-11-16", "2026-11-16", "2026-11-23"]);
    }
}
