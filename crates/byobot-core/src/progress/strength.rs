//! Strength: the sets each muscle gets a week, each exercise's best set now against then, and the lifting you did.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::{
    IS_CARDIO, Lookback, RECENT, Row, WORKING, date, day_of, in_the_past_year, names, place, round, string, within,
};
use crate::error::{Error, Result};
use crate::reads::objects;
use crate::store::{Store, text};

const IS_MOBILITY: &str =
    "EXISTS (SELECT 1 FROM activities a, json_each(a.tags) t WHERE a.id = e.activity_id AND t.value = 'mobility')";

/// What makes one set better than another, by the first of these it has.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum By {
    Load,
    Assistance,
    Reps,
    Duration,
    Distance,
}

impl By {
    fn code(self) -> &'static str {
        match self {
            By::Load => "load",
            By::Assistance => "assistance",
            By::Reps => "reps",
            By::Duration => "duration",
            By::Distance => "distance",
        }
    }

    /// Weights compare only within one gym.
    fn at_one_gym(self) -> bool {
        matches!(self, By::Load | By::Assistance)
    }
}

/// A working set.
struct Set {
    activity: String,
    session: String,
    location: Value,
    day: i64,
    /// Each metric's value, unit and value in its code's own unit.
    metrics: BTreeMap<String, (f64, Value, f64)>,
}

impl Set {
    fn own(&self, code: &str) -> Option<f64> {
        self.metrics.get(code).map(|m| m.2).filter(|v| *v > 0.0)
    }

    fn by(&self) -> Option<By> {
        [By::Load, By::Assistance, By::Reps, By::Duration, By::Distance]
            .into_iter()
            .find(|by| self.own(by.code()).is_some())
    }

    /// Higher is better: a weight by the most it says you could lift once.
    fn score(&self, by: By) -> f64 {
        let v = self.own(by.code()).unwrap_or_default();
        let once = 1.0 + self.own("reps").unwrap_or_default() / 30.0;
        match by {
            By::Load => v * once,
            By::Assistance => -v / once,
            By::Reps | By::Duration | By::Distance => v,
        }
    }

    fn shown(&self) -> Value {
        let codes = ["load", "assistance", "reps", "duration", "distance"];
        let metric = |code: &&str| {
            let (value, unit, _) = self.metrics.get(*code)?;
            let mut m = json!({"value": value});
            if !unit.is_null() {
                m["unit"] = unit.clone();
            }
            Some((code.to_string(), m))
        };
        Value::Object(codes.iter().filter_map(metric).collect())
    }

    /// How this set differs from `then`: in weight, or in reps where the weight is the same or says the opposite.
    fn change(&self, then: &Set, by: By) -> Value {
        let gain = self.score(by) - then.score(by);
        let better = if gain.abs() < 1e-6 { Value::Null } else { (gain > 0.0).into() };
        let differ = |code: &str| {
            let (value, unit, own) = self.metrics.get(code)?;
            let factor = if *value == 0.0 { 1.0 } else { own / value };
            let was = then.own(code).unwrap_or_default() / factor;
            Some((code.to_string(), round(value - was), unit.clone()))
        };
        let toward = if by == By::Assistance { -gain } else { gain };
        let weight = differ(by.code()).filter(|(_, d, _)| *d != 0.0 && (*d > 0.0) == (toward > 0.0));
        let reps = || by.at_one_gym().then(|| differ("reps")).flatten();
        let Some((code, by, unit)) = weight.or_else(reps).or_else(|| differ(by.code())) else { return Value::Null };
        let mut out = json!({"code": code, "by": by, "better": better});
        if !unit.is_null() {
            out["unit"] = unit;
        }
        out
    }
}

/// Every working set that isn't cardio up to today, in the order done.
fn sets(store: &Store, today: i64, activity: Option<&str>) -> Result<Vec<Set>> {
    let one = if activity.is_some() { "e.activity_id = ?2" } else { "?2 IS NULL" };
    let sql = format!(
        "SELECT e.id, e.activity_id, e.session_id, coalesce(e.location_id, s.location_id) AS location_id, \
         e.local_date, m.code, m.value, m.unit, m.std_value FROM efforts e LEFT JOIN sessions s ON s.id = e.session_id \
         LEFT JOIN metrics m ON m.owner_kind = 'effort' AND m.owner_id = e.id AND m.part_id = '' AND m.value IS NOT NULL \
         WHERE {WORKING} AND NOT {IS_CARDIO} AND e.local_date <= ?1 AND {one} ORDER BY e.start_ms, e.id"
    );
    let args = [text(&date(today)?), activity.map_or(rusqlite::types::Value::Null, text)];
    let mut out: Vec<(String, Set)> = vec![];
    for r in objects(store, &sql, &args)? {
        let id = string(&r, "id");
        if out.last().is_none_or(|(last, _)| *last != id) {
            let session = r["session_id"].as_str().unwrap_or(&id).to_string();
            let set = Set {
                activity: string(&r, "activity_id"),
                session,
                location: r["location_id"].clone(),
                day: day_of(&r),
                metrics: BTreeMap::new(),
            };
            out.push((id, set));
        }
        if let (Some((_, set)), Some(code), Some(value)) = (out.last_mut(), r["code"].as_str(), r["value"].as_f64()) {
            set.metrics.insert(code.into(), (value, r["unit"].clone(), r["std_value"].as_f64().unwrap_or(value)));
        }
    }
    Ok(out.into_iter().map(|(_, set)| set).collect())
}

fn best<'a>(sets: &[&'a Set], by: By, window: (i64, i64)) -> Option<&'a Set> {
    let mut best: Option<&Set> = None;
    for set in sets.iter().filter(|s| within(s.day, window)) {
        if best.is_none_or(|b| set.score(by) >= b.score(by)) {
            best = Some(set);
        }
    }
    best
}

/// One exercise over the lookback: its best set now and how it differs from the best then, at the gym you last did it.
fn exercise(sets: &[&Set], over: Lookback, newest: i64) -> Option<Value> {
    let last = sets.last()?;
    let recent = (last.day - RECENT, last.day);
    let by = sets.iter().filter(|s| within(s.day, recent)).filter_map(|s| s.by()).min()?;
    let like: Vec<&Set> = sets
        .iter()
        .copied()
        .filter(|s| s.by() == Some(by) && (!by.at_one_gym() || s.location == last.location))
        .collect();
    let days: Vec<i64> = like.iter().map(|s| s.day).collect();
    let current = last.day > newest - RECENT;
    let now = best(&like, by, over.now(&days).unwrap_or(recent)).or_else(|| best(sets, by, recent))?;
    let once = days.first() == days.last();
    let then = over.now(&days).filter(|_| current && !once).and_then(|_| over.then(&days));
    let change = then.and_then(|then| best(&like, by, then)).map_or(Value::Null, |then| now.change(then, by));
    Some(json!({
        "activity_id": last.activity,
        "location_id": now.location,
        "workouts": in_the_past_year(sets.iter().map(|s| (s.day, s.session.clone())), over.today),
        "last_on": date(last.day).ok()?,
        "current": current,
        "first_time": sets.iter().all(|s| s.session == last.session),
        "best": now.shown(),
        "change": change,
    }))
}

/// Working sets a week by muscle: one for each muscle a set mainly works and a half for each it helps.
fn sets_per_week(store: &Store, over: Lookback) -> Result<Value> {
    let sql = format!(
        "SELECT m.value AS muscle, sum(r.sets) AS sets FROM efforts e JOIN activities a ON a.id = e.activity_id \
         JOIN (SELECT 'main' AS role, 1.0 AS sets UNION ALL SELECT 'synergists', 0.5) r \
         JOIN json_each(a.targets, '$.' || r.role) m \
         WHERE {WORKING} AND NOT {IS_CARDIO} AND e.local_date BETWEEN ? AND ? GROUP BY muscle"
    );
    let counted = objects(store, &sql, &[text(&date(over.before() + 1)?), text(&date(over.today)?)])?;
    let sql = format!("SELECT min(e.local_date) AS local_date FROM efforts e WHERE {WORKING} AND NOT {IS_CARDIO}");
    let weeks = over.weeks_since(objects(store, &sql, &[])?.first().map_or(over.today, day_of));
    let of = |r: &Row| (string(r, "muscle"), round(r["sets"].as_f64().unwrap_or_default() / weeks).into());
    Ok(Value::Object(counted.iter().map(of).collect()))
}

/// The sessions with lifts in the lookback, newest first, each with its working sets.
fn lifted(store: &Store, over: Lookback) -> Result<Vec<Value>> {
    let sql = format!(
        "SELECT s.id AS session_id, s.name, s.started_at, s.ended_at, count(*) AS sets \
         FROM sessions s JOIN efforts e ON e.session_id = s.id \
         WHERE {WORKING} AND NOT {IS_CARDIO} AND s.status IS NOT 'in_progress' AND s.local_date BETWEEN ? AND ? \
         GROUP BY s.id ORDER BY s.start_ms DESC, s.id"
    );
    let found = objects(store, &sql, &[text(&date(over.before() + 1)?), text(&date(over.today)?)])?;
    Ok(found.into_iter().map(Value::Object).collect())
}

/// Strength over the last `days`, or with `activity` that one exercise and each workout's best set.
pub(crate) fn strength(store: &mut Store, days: i64, activity: Option<&str>) -> Result<Value> {
    let over = Lookback::of(store, days)?;
    let mut out = over.bounds()?;
    let names = names(store)?;
    if let Some(id) = activity
        && !names.contains_key(id)
    {
        return Err(Error::NotFound(format!("no activity {id}")));
    }
    let all = sets(store, over.today, activity)?;
    let newest = all.last().map_or(over.today, |s| s.day);
    if activity.is_some() {
        let sets: Vec<&Set> = all.iter().collect();
        out.insert("exercise".into(), exercise(&sets, over, newest).unwrap_or_default());
        let mut times: Vec<(String, Vec<&Set>)> = vec![];
        for set in all.iter().filter(|s| over.holds(s.day)) {
            match times.last_mut() {
                Some((session, sets)) if *session == set.session => sets.push(set),
                _ => times.push((set.session.clone(), vec![set])),
            }
        }
        let shown = times.iter().filter_map(|(_, sets)| {
            let by = sets.iter().filter_map(|s| s.by()).min()?;
            let top = best(sets, by, (i64::MIN, i64::MAX))?;
            Some(json!({"on": date(top.day).ok()?, "location_id": top.location, "sets": sets.len(), "best": top.shown()}))
        });
        out.insert("times".into(), shown.collect());
        return Ok(out.into());
    }
    let drills = format!("SELECT DISTINCT e.activity_id FROM efforts e WHERE {IS_MOBILITY}");
    let drills: Vec<String> = objects(store, &drills, &[])?.iter().map(|r| string(r, "activity_id")).collect();
    let mut by_activity: BTreeMap<&str, Vec<&Set>> = BTreeMap::new();
    for set in all.iter().filter(|s| !drills.contains(&s.activity)) {
        by_activity.entry(&set.activity).or_default().push(set);
    }
    let mut exercises: Vec<Value> = by_activity.values().filter_map(|s| exercise(s, over, newest)).collect();
    exercises.sort_by_cached_key(|e| place(e, &names));
    out.insert("sets_per_week".into(), sets_per_week(store, over)?);
    out.insert("exercises".into(), exercises.into());
    out.insert("workouts".into(), lifted(store, over)?.into());
    Ok(out.into())
}
