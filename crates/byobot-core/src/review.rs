//! A digest of recent training and recovery, so an agent can coach without writing SQL.

use std::collections::{BTreeMap, BTreeSet};

use jiff::Span;
use jiff::civil::Date;
use serde_json::{Map, Value, json};

use crate::error::{Result, invalid};
use crate::reads::{metrics, objects, workout_items, workout_metrics};
use crate::repeat;
use crate::store::{Store, text};
use crate::time;
use crate::writes::here;

/// 45 s, 1 min 30 s, 38 min, 1 h 12 min. Seconds only show under ten minutes.
pub fn readable_seconds(seconds: f64) -> String {
    let s = seconds.round() as i64;
    if s < 60 {
        return format!("{s} s");
    }
    if s < 600 {
        return if s % 60 == 0 { format!("{} min", s / 60) } else { format!("{} min {} s", s / 60, s % 60) };
    }
    let m = (seconds / 60.0).round() as i64;
    match (m / 60, m % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// A number as it reads: to two decimals, and whole numbers without a fraction.
fn number(v: &Value) -> String {
    match v.as_f64() {
        Some(f) => ((f * 100.0).round() / 100.0).to_string(),
        None => v.as_str().map_or_else(|| v.to_string(), String::from),
    }
}

/// Each metric (as `reads::metrics` gives them) as one short value, its unit written in.
fn compact(metrics: Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for (code, m) in metrics {
        let bound = |k: &str| m.get(k).map_or_else(String::new, number);
        let value = match m.get("value") {
            Some(v) => v.clone(),
            None => format!("{}-{}", bound("min"), bound("max")).into(),
        };
        let shown = match (m["unit"].as_str(), value.as_f64()) {
            (Some("s"), Some(s)) => readable_seconds(s).into(),
            (Some(unit), _) => format!("{} {unit}", number(&value)).into(),
            (None, _) => value,
        };
        out.insert(code, shown);
    }
    out
}

type Shown = (&'static str, Option<&'static str>, f64);

// Code, the unit a review shows it in, as the registry spells units, and the factor from the code's own unit.
const RECOVERY: [Shown; 10] = [
    ("whoop_recovery_score", Some("%"), 1.0),
    ("hrv_rmssd", Some("ms"), 1.0),
    ("hrv_sdnn", Some("ms"), 1.0),
    ("resting_heart_rate", Some("/min"), 1.0),
    ("whoop_sleep_performance", Some("%"), 1.0),
    ("whoop_strain", None, 1.0),
    ("skin_temperature", Some("Cel"), 1.0),
    ("sleeping_wrist_temperature", Some("Cel"), 1.0),
    ("respiratory_rate", Some("/min"), 1.0),
    ("oxygen_saturation", Some("%"), 1.0),
];
const BODY: [Shown; 7] = [
    ("body_mass", Some("kg"), 1.0),
    ("body_fat_percentage", Some("%"), 1.0),
    ("lean_body_mass", Some("kg"), 1.0),
    ("vo2_max", Some("mL/(kg.min)"), 1.0),
    ("body_mass_index", Some("kg/m2"), 1.0),
    ("waist_circumference", Some("cm"), 100.0),
    ("height", Some("cm"), 100.0),
];
const ACTIVITY: [Shown; 12] = [
    ("step_count", None, 1.0),
    ("distance_walking_running", Some("km"), 0.001),
    ("distance_cycling", Some("km"), 0.001),
    ("distance_swimming", Some("km"), 0.001),
    ("flights_climbed", None, 1.0),
    ("active_energy", Some("kcal"), 1.0),
    ("basal_energy", Some("kcal"), 1.0),
    ("exercise_time", Some("min"), 1.0 / 60.0),
    ("stand_time", Some("min"), 1.0 / 60.0),
    ("heart_rate", Some("/min"), 1.0),
    ("walking_heart_rate_average", Some("/min"), 1.0),
    ("heart_rate_recovery_one_minute", Some("/min"), 1.0),
];
const MOBILITY: [Shown; 8] = [
    ("walking_speed", Some("km/h"), 3.6),
    ("walking_step_length", Some("cm"), 100.0),
    ("walking_double_support_percentage", Some("%"), 1.0),
    ("walking_asymmetry_percentage", Some("%"), 1.0),
    ("walking_steadiness", Some("%"), 1.0),
    ("six_minute_walk_test_distance", Some("m"), 1.0),
    ("stair_ascent_speed", Some("km/h"), 3.6),
    ("stair_descent_speed", Some("km/h"), 3.6),
];
const VITALS: [Shown; 4] = [
    ("blood_pressure_systolic", Some("mm[Hg]"), 1.0),
    ("blood_pressure_diastolic", Some("mm[Hg]"), 1.0),
    ("blood_glucose", Some("mg/dL"), 1.0),
    ("body_temperature", Some("Cel"), 1.0),
];
/// Time asleep in a night, from its stages, shown in hours.
const ASLEEP: Shown = ("asleep", Some("h"), 1.0 / 3600.0);

fn groups() -> impl Iterator<Item = &'static Shown> {
    RECOVERY.iter().chain(&BODY).chain(&ACTIVITY).chain(&MOBILITY).chain(&VITALS).chain([&ASLEEP])
}

/// Each day's value by code, from the daily view: each from one source, yours first.
fn daily(store: &Store, first: &str, last: &str) -> Result<BTreeMap<String, BTreeMap<&'static str, f64>>> {
    let sql = "SELECT date, code, value FROM daily WHERE date >= ? AND date <= ? AND value IS NOT NULL";
    let mut days: BTreeMap<String, BTreeMap<&str, f64>> = BTreeMap::new();
    for r in objects(store, sql, &[text(first), text(last)])? {
        if let (Some(&(code, _, factor)), Some(v)) = (groups().find(|g| r["code"] == g.0), r["value"].as_f64()) {
            days.entry(r["date"].as_str().unwrap_or_default().into()).or_default().insert(code, v * factor);
        }
    }
    Ok(days)
}

fn by_day(days: &BTreeMap<String, BTreeMap<&str, f64>>, shown: &[Shown]) -> Vec<Value> {
    let mut out = vec![];
    for (date, values) in days {
        let mut row = Map::new();
        for (code, v) in values {
            if let Some((_, unit, _)) = shown.iter().find(|s| s.0 == *code) {
                let mut value = Map::from_iter([("value".to_string(), json!((v * 10.0).round() / 10.0))]);
                if let Some(unit) = unit {
                    value.insert("unit".into(), (*unit).into());
                }
                row.insert((*code).into(), value.into());
            }
        }
        if !row.is_empty() {
            row.insert("date".into(), date.as_str().into());
            out.push(row.into());
        }
    }
    out
}

/// The Monday a day's week starts on.
fn monday(day: &str) -> String {
    let monday =
        time::date(day).and_then(|d| d.checked_sub(Span::new().days(d.weekday().to_monday_zero_offset())).ok());
    monday.map(|d| d.to_string()).unwrap_or_default()
}

type Weekly = BTreeMap<String, BTreeMap<String, (u64, u64)>>;
/// (activity, location) and the sets done there each day.
type Occasion = ((Value, Value), BTreeMap<String, Vec<Value>>);

/// Each activity's sets by location, most often done first, and the sets each muscle got each week.
fn exercises(store: &Store, first: &str, last: &str) -> Result<(Vec<Value>, Weekly)> {
    let mut targets: BTreeMap<String, Value> = BTreeMap::new();
    for r in objects(store, "SELECT id, targets FROM activities", &[])? {
        let t = r["targets"].as_str().and_then(|t| serde_json::from_str(t).ok()).unwrap_or(json!({}));
        targets.insert(r["id"].as_str().unwrap_or_default().into(), t);
    }
    let sql = "SELECT e.id, e.activity_id, e.local_date, e.side, coalesce(e.location_id, s.location_id) AS location_id \
               FROM efforts e LEFT JOIN sessions s ON s.id = e.session_id \
               WHERE e.warmup IS NULL AND e.local_date >= ? AND e.local_date <= ? ORDER BY e.start_ms, e.id";
    let mut occasions: Vec<Occasion> = vec![];
    let mut weekly = Weekly::new();
    for e in objects(store, sql, &[text(first), text(last)])? {
        let day = e["local_date"].as_str().unwrap_or_default().to_string();
        let key = (e["activity_id"].clone(), e["location_id"].clone());
        let at = match occasions.iter().position(|(k, _)| *k == key) {
            Some(at) => at,
            None => {
                occasions.push((key, BTreeMap::new()));
                occasions.len() - 1
            }
        };
        let mut entry = compact(metrics(store, "effort", e["id"].as_str().unwrap_or_default(), "")?);
        if !e["side"].is_null() {
            entry.insert("side".into(), e["side"].clone());
        }
        occasions[at].1.entry(day.clone()).or_default().push(entry.into());
        let worked = &targets.get(e["activity_id"].as_str().unwrap_or_default()).cloned().unwrap_or_default();
        let week = weekly.entry(monday(&day)).or_default();
        for (role, main) in [("main", true), ("synergists", false)] {
            for muscle in worked[role].as_array().into_iter().flatten().filter_map(Value::as_str) {
                let count = week.entry(muscle.into()).or_default();
                if main { count.0 += 1 } else { count.1 += 1 }
            }
        }
    }
    occasions.sort_by_key(|(_, days)| std::cmp::Reverse(days.len()));
    let exercises = occasions
        .into_iter()
        .map(|((activity, location), days)| {
            let done = days.len();
            let recent: Vec<Value> =
                days.into_iter().rev().take(2).rev().map(|(date, sets)| json!({"date": date, "sets": sets})).collect();
            json!({"activity_id": activity, "location_id": location, "days_done": done, "recent": recent})
        })
        .collect();
    Ok((exercises, weekly))
}

fn workouts(store: &Store, first: &str, last: &str) -> Result<Vec<Value>> {
    let sql = "SELECT * FROM workouts WHERE local_date >= ? AND local_date <= ? ORDER BY start_ms, id";
    let mut out = vec![];
    for o in objects(store, sql, &[text(first), text(last)])? {
        let items = workout_items(store, o["id"].as_str().unwrap_or_default())?;
        let mine = items.iter().find(|i| i["kind"] == "session").and_then(|i| i["id"].as_str());
        let mut entry =
            Map::from_iter([("date".to_string(), o["local_date"].clone()), ("name".into(), o["name"].clone())]);
        if let Some(session) = mine {
            let sql = "SELECT location_id, planned_session_id FROM sessions WHERE id = ?";
            entry.extend(objects(store, sql, &[text(session)])?.into_iter().flatten());
            let sets = objects(
                store,
                "SELECT count(*) AS n FROM efforts WHERE session_id = ? AND warmup IS NULL",
                &[text(session)],
            )?;
            entry.insert("sets".into(), sets[0]["n"].clone());
        }
        let found = compact(workout_metrics(store, o["id"].as_str().unwrap_or_default())?);
        if !found.is_empty() {
            entry.insert("metrics".into(), found.into());
        }
        let sources: BTreeSet<&str> = items.iter().filter_map(|i| i["source"].as_str()).collect();
        if !sources.is_empty() {
            entry.insert("sources".into(), json!(sources));
        }
        out.push(entry.into());
    }
    Ok(out)
}

/// How many planned sessions before `last` were done, and the planned sessions from `first` on.
fn adherence(store: &Store, first: &str, last: &str) -> Result<(Value, Vec<Map<String, Value>>)> {
    let sql = "SELECT planned_session_id AS p FROM sessions WHERE planned_session_id IS NOT NULL \
               UNION SELECT planned_session_id FROM efforts WHERE planned_session_id IS NOT NULL";
    let done: BTreeSet<String> =
        objects(store, sql, &[])?.into_iter().filter_map(|r| r["p"].as_str().map(String::from)).collect();
    let sql = "SELECT id, local_date, started_at, ended_at, name, plan_id, location_id, status FROM planned_sessions \
               WHERE local_date >= ? ORDER BY start_ms, id";
    let planned = objects(store, sql, &[text(first)])?;
    let past: Vec<&Map<String, Value>> = planned
        .iter()
        .filter(|p| {
            p["local_date"].as_str() < Some(last)
                && !["skipped", "cancelled"].contains(&p["status"].as_str().unwrap_or_default())
        })
        .collect();
    let missed: Vec<Value> = past
        .iter()
        .filter(|p| !p["id"].as_str().is_some_and(|id| done.contains(id)))
        .map(|p| json!({"id": p["id"], "local_date": p["local_date"], "name": p["name"]}))
        .collect();
    let adherence = json!({"planned": past.len(), "done": past.len() - missed.len(), "missed": missed});
    Ok((adherence, planned))
}

/// Each plan that runs on or after `first`, newest first, with the goal and notes the last writer left the next.
fn plans(store: &Store, first: &str) -> Result<Vec<Value>> {
    let sql = "SELECT id FROM plans WHERE ends_on IS NULL OR ends_on >= ? ORDER BY starts_on DESC, id";
    let ids = objects(store, sql, &[text(first)])?;
    ids.iter().filter_map(|r| plan(store, r["id"].as_str().unwrap_or_default()).transpose()).collect()
}

/// The plan `id` as written, with its id, if there is one.
pub(crate) fn plan(store: &Store, id: &str) -> Result<Option<Value>> {
    Ok(store.current("plan", id)?.map(|e| {
        let mut out = json!({"id": id});
        for key in ["name", "goal", "starts_on", "ends_on", "notes"] {
            if let Some(v) = e["payload"].get(key) {
                out[key] = v.clone();
            }
        }
        out
    }))
}

/// The blocks of `planned`, a planned session's current event, each target as one short value.
fn blocks(planned: &Value) -> Vec<Value> {
    let short = |part: &Value, keys: &[&str]| {
        let mut out: Map<String, Value> =
            keys.iter().filter_map(|k| Some((k.to_string(), part.get(k)?.clone()))).collect();
        if let Some(Value::Object(metrics)) = part.get("metrics") {
            out.insert("metrics".into(), compact(metrics.clone()).into());
        }
        out
    };
    let blocks = planned["payload"]["blocks"].as_array().into_iter().flatten().map(|b| {
        let efforts = b["efforts"].as_array().into_iter().flatten();
        let efforts: Vec<_> = efforts.map(|e| short(e, &["id", "activity_id", "side", "warmup", "notes"])).collect();
        let mut block = short(b, &["id", "rounds"]);
        block.insert("efforts".into(), json!(efforts));
        block.into()
    });
    blocks.collect()
}

/// The planned sessions from `today` on, with what's in those of its two weeks. One that byobot repeated from the week
/// before, and nobody has changed since but for a note, is marked `repeated`.
fn upcoming(store: &Store, planned: Vec<Map<String, Value>>, today: Date) -> Result<Vec<Value>> {
    let detailed = today.checked_add(Span::new().weeks(2)).unwrap_or(today).to_string();
    let today = today.to_string();
    let mut out = vec![];
    for mut p in planned.into_iter().filter(|p| p["local_date"].as_str() >= Some(today.as_str())) {
        let id = p["id"].as_str().unwrap_or_default();
        let planned = store.current("planned_session", id)?.unwrap_or_default();
        if repeat::untouched(store, id, &planned)? {
            p.insert("repeated".into(), true.into());
        }
        if p["local_date"].as_str() < Some(detailed.as_str()) {
            p.insert("blocks".into(), blocks(&planned).into());
        }
        out.push(p.into());
    }
    Ok(out)
}

/// The `weeks` up to `until` (a date; today if None).
pub(crate) fn review(store: &mut Store, weeks: u32, until: Option<&str>) -> Result<Value> {
    let last = match until {
        Some(day) => time::date(day)
            .ok_or_else(|| invalid(format!("until must be a date such as 2026-11-23, not {}", Value::from(day))))?,
        None => here(store)?.date().ok_or_else(|| invalid("the clock is out of range"))?,
    };
    let first = Span::new()
        .try_weeks(weeks)
        .and_then(|w| last.checked_sub(w))
        .map_err(|_| invalid("until is too early for so many weeks"))?;
    let (first, today, last) = (first.to_string(), last, last.to_string());
    let (exercises, weekly) = exercises(store, &first, &last)?;
    let (adherence, planned) = adherence(store, &first, &last)?;
    let days = daily(store, &first, &last)?;
    let weekly: Map<String, Value> = weekly
        .into_iter()
        .map(|(week, muscles)| {
            let m = muscles.into_iter().map(|(muscle, (main, syn))| (muscle, json!({"main": main, "synergist": syn})));
            (week, Value::Object(m.collect()))
        })
        .collect();
    let recovery: Vec<Shown> = RECOVERY.into_iter().chain([ASLEEP]).collect();
    Ok(json!({
        "from": first,
        "to": last,
        "plans": plans(store, &first)?,
        "workouts": workouts(store, &first, &last)?,
        "plan_adherence": adherence,
        "exercises": exercises,
        "weekly_sets_per_muscle": weekly,
        "recovery": by_day(&days, &recovery),
        "body": by_day(&days, &BODY),
        "activity": by_day(&days, &ACTIVITY),
        "mobility": by_day(&days, &MOBILITY),
        "vitals": by_day(&days, &VITALS),
        "upcoming": upcoming(store, planned, today)?,
    }))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn a_number_reads_to_two_decimals() {
        let read = [json!(1_824.224_000_1), json!(68.75), json!(60.0), json!(5)].map(|v| super::number(&v));
        assert_eq!(read, ["1824.22", "68.75", "60", "5"]);
    }

    #[test]
    fn a_week_starts_on_its_monday() {
        let days = ["2026-11-16", "2026-11-18", "2026-11-22", "2026-11-23"].map(super::monday);
        assert_eq!(days, ["2026-11-16", "2026-11-16", "2026-11-16", "2026-11-23"]);
    }
}
