//! What each source's records say, read from their raw payloads. Mappers are pure: the same raw always reads the
//! same, so changing one and rebuilding gives history the new answer.
//!
//! A raw payload missing a key a mapper needs, or holding a value of the wrong type, can't be read.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde_json::{Map, Value, json};

use crate::contract::{Contract, Read, Unreadable, instant, moment, text, truthy};

/// What a revision reads as: observations, a session, and the (source_type, source_id) of records it reads.
#[derive(Debug, Default, PartialEq)]
pub struct Mapped {
    pub observations: Vec<Value>,
    pub session: Option<Value>,
    pub related: Vec<(String, String)>,
}

const STAGES: [(&str, &str); 4] = [
    ("total_light_sleep_time_milli", "sleep_light_duration"),
    ("total_slow_wave_sleep_time_milli", "sleep_deep_duration"),
    ("total_rem_sleep_time_milli", "sleep_rem_duration"),
    ("total_awake_time_milli", "sleep_awake_duration"),
];
const SLEEP_SCORES: [(&str, &str, &str); 2] = [
    ("sleep_performance_percentage", "whoop_sleep_performance", "%"),
    ("respiratory_rate", "respiratory_rate", "/min"),
];
const RECOVERY: [(&str, &str, &str); 5] = [
    ("recovery_score", "whoop_recovery_score", "%"),
    ("resting_heart_rate", "resting_heart_rate", "/min"),
    ("hrv_rmssd_milli", "hrv_rmssd", "ms"),
    ("spo2_percentage", "oxygen_saturation", "%"),
    ("skin_temp_celsius", "skin_temperature", "Cel"),
];
const WORKOUT_SCORES: [(&str, &str, Option<&str>); 5] = [
    ("average_heart_rate", "heart_rate", Some("/min")),
    ("max_heart_rate", "heart_rate_max", Some("/min")),
    ("distance_meter", "distance", Some("m")),
    ("kilojoule", "active_energy", Some("kJ")),
    ("strain", "whoop_strain", None),
];
const SPORTS: [(&str, &str); 7] = [
    ("weightlifting_msk", "strength training"),
    ("strength-trainer", "strength training"),
    ("hiit", "HIIT"),
    ("hiking-rucking", "hiking"),
    ("track-field", "track and field"),
    ("f45-training", "F45 training"),
    ("barrys", "Barry's"),
];
/// HealthKit units as the registry spells them.
const UNITS: [(&str, Option<&str>); 5] = [
    ("count/min", Some("/min")),
    ("degC", Some("Cel")),
    ("ml/kg*min", Some("mL/(kg.min)")),
    ("mmHg", Some("mm[Hg]")),
    ("count", None),
];
/// HealthKit activity types whose words alone don't read well. Others become their words: crossTraining -> cross
/// training.
const HEALTH_ACTIVITIES: [(&str, &str); 6] = [
    ("traditionalStrengthTraining", "strength training"),
    ("functionalStrengthTraining", "functional strength training"),
    ("highIntensityIntervalTraining", "HIIT"),
    ("mixedCardio", "cardio"),
    ("stairClimbing", "stairs"),
    ("other", "workout"),
];
const HEALTH_TOTALS: [(&str, &str, &str); 4] = [
    ("distance_m", "distance", "m"),
    ("heart_rate_avg_bpm", "heart_rate", "/min"),
    ("heart_rate_max_bpm", "heart_rate_max", "/min"),
    ("energy_kcal", "active_energy", "kcal"),
];

/// What a revision reads as; empty for a source or type this build has no mapper for, whose raw is still kept.
/// `related` gives the current raw of another record of the same source, by (source_type, source_id).
pub fn read(payload: &Value, related: impl Fn(&str, &str) -> Option<Value>) -> Read<Mapped> {
    let raw = &payload["raw"];
    match (payload["source"].as_str(), payload["source_type"].as_str()) {
        (Some("whoop"), Some("sleep")) => whoop_sleep(raw),
        (Some("whoop"), Some("recovery")) => whoop_recovery(raw, &related),
        (Some("whoop"), Some("cycle")) => whoop_cycle(raw),
        (Some("whoop"), Some("workout")) => whoop_workout(raw),
        (Some("apple_health"), Some("quantity_sample" | "category_sample")) => {
            Ok(Mapped { observations: observation(raw)?.into_iter().collect(), ..Mapped::default() })
        }
        (Some("apple_health"), Some("workout")) => health_workout(raw),
        _ => Ok(Mapped::default()),
    }
}

/// When a revision was made, by its own source's account; "" when the source doesn't say.
pub fn revised(payload: &Value) -> String {
    let raw = &payload["raw"];
    let stamp = match (payload["source"].as_str(), payload["source_type"].as_str()) {
        (Some("whoop"), Some("sleep" | "recovery" | "cycle" | "workout")) => {
            raw.as_object().map(|_| &raw["updated_at"])
        }
        (Some("apple_health"), Some("quantity_sample" | "category_sample" | "workout")) => sample_revised(raw),
        _ => None,
    };
    stamp.filter(|v| truthy(v)).map(text).unwrap_or_default()
}

fn sample_revised(raw: &Value) -> Option<&Value> {
    let raw = raw.as_object()?;
    let inner = raw.get("raw").filter(|v| truthy(v));
    let from_inner = match inner {
        None => None,
        Some(v) => v.as_object()?.get("modified_at"),
    };
    Some(from_inner.filter(|v| truthy(v)).or_else(|| raw.get("modified_at")).unwrap_or(&Value::Null))
}

/// `raw` without the time it was revised, to tell a new revision from the same one sent again.
pub fn unstamped(raw: &Value) -> Value {
    let Some(raw) = raw.as_object() else { return raw.clone() };
    let mut out: Map<String, Value> = raw
        .iter()
        .filter(|(k, _)| *k != "updated_at" && *k != "modified_at")
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    if let Some(Value::Object(inner)) = out.get_mut("raw") {
        inner.remove("modified_at");
    }
    Value::Object(out)
}

/// A health sample with `at` as its revision time, for a changed one sent again without a time of its own.
pub fn stamped(mut payload: Value, at: &str) -> Value {
    let sample = payload["source"] == "apple_health"
        && matches!(payload["source_type"].as_str(), Some("quantity_sample" | "category_sample" | "workout"));
    if let (true, Some(raw)) = (sample, payload.get_mut("raw").and_then(Value::as_object_mut)) {
        raw.insert("modified_at".into(), at.into());
    }
    payload
}

/// A revision's place in the order its source made them: by revision time, as microseconds since the epoch, then
/// by id, which every device derives alike, so every device picks the same one. Revisions without a time go first.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RevisionOrder<'a> {
    pub micros: Option<i64>,
    pub id: &'a str,
}

impl<'a> RevisionOrder<'a> {
    pub fn of(event: &'a Value) -> RevisionOrder<'a> {
        let micros = instant(&Value::String(revised(&event["payload"]))).ok();
        RevisionOrder { micros, id: event["id"].as_str().unwrap_or_default() }
    }
}

// -- WHOOP ----------------------------------------------------------------------

fn whoop_sleep(raw: &Value) -> Read<Mapped> {
    let offset = get(raw, "timezone_offset")?;
    let (start, end) = (at(need(raw, "start")?, offset)?, at(need(raw, "end")?, offset)?);
    let mut found = vec![quantity("sleep_stage", json!("in_bed"), None, &start, Some(&end))];
    let score = scored(raw)?;
    let stages = dict(entry(score, "stage_summary"))?;
    for (key, code) in STAGES {
        let v = entry(stages, key);
        if !v.is_null() {
            found.push(quantity(code, thousandth(v)?, Some("s"), &start, Some(&end)));
        }
    }
    for (key, code, unit) in SLEEP_SCORES {
        let v = entry(score, key);
        if !v.is_null() {
            found.push(quantity(code, v.clone(), Some(unit), &end, None));
        }
    }
    Ok(Mapped { observations: found, ..Mapped::default() })
}

/// Dated when you woke, as in the WHOOP app: the end of its sleep.
fn whoop_recovery(raw: &Value, related: &impl Fn(&str, &str) -> Option<Value>) -> Read<Mapped> {
    let score = scored(raw)?;
    let sleep_id = get(raw, "sleep_id")?;
    let sleep = if sleep_id.is_null() { None } else { related("sleep", &text(sleep_id)).filter(truthy) };
    let woke = match sleep {
        Some(sleep) => at(need(&sleep, "end")?, get(&sleep, "timezone_offset")?)?,
        None => at(need(raw, "created_at")?, &Value::Null)?,
    };
    let observations = RECOVERY
        .iter()
        .filter(|(key, ..)| !entry(score, key).is_null())
        .map(|(key, code, unit)| quantity(code, entry(score, key).clone(), Some(unit), &woke, None))
        .collect();
    let related = if sleep_id.is_null() { vec![] } else { vec![("sleep".to_string(), text(sleep_id))] };
    Ok(Mapped { observations, related, ..Mapped::default() })
}

fn whoop_cycle(raw: &Value) -> Read<Mapped> {
    let strain = entry(scored(raw)?, "strain");
    if strain.is_null() {
        return Ok(Mapped::default());
    }
    let start = at(need(raw, "start")?, get(raw, "timezone_offset")?)?;
    Ok(Mapped { observations: vec![quantity("whoop_strain", strain.clone(), None, &start, None)], ..Mapped::default() })
}

fn whoop_workout(raw: &Value) -> Read<Mapped> {
    let offset = get(raw, "timezone_offset")?;
    let (start, end) = (at(need(raw, "start")?, offset)?, at(need(raw, "end")?, offset)?);
    let mut metrics = Map::new();
    metrics.insert("duration".into(), json!({"value": seconds(&json!(start), &json!(end))?, "unit": "s"}));
    let score = scored(raw)?;
    for (key, code, unit) in WORKOUT_SCORES {
        let v = entry(score, key);
        if !v.is_null() {
            metrics.insert(code.into(), measure(v, unit));
        }
    }
    let sport = get(raw, "sport_name")?;
    let sport = if truthy(sport) { sport.as_str().ok_or(Unreadable)? } else { "workout" };
    let name = lookup(&SPORTS, sport).map_or_else(|| words(sport), String::from);
    Ok(Mapped {
        session: Some(json!({"name": name, "time": {"start": start, "end": end}, "metrics": metrics})),
        ..Mapped::default()
    })
}

/// "weightlifting_msk" -> "weightlifting msk": each run of `_` and `-` a space.
fn words(sport: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in sport.chars() {
        if c == '_' || c == '-' {
            gap = true;
            continue;
        }
        if std::mem::take(&mut gap) {
            out.push(' ');
        }
        out.push(c);
    }
    if gap {
        out.push(' ');
    }
    out
}

// -- samples: Apple Health -------------------------------------------------------

/// Each HealthKit sample type's registry code.
fn codes() -> &'static HashMap<String, String> {
    static CODES: OnceLock<HashMap<String, String>> = OnceLock::new();
    CODES.get_or_init(|| {
        let codes = Contract::shipped().registry()["codes"].as_object().into_iter().flatten();
        codes.filter_map(|(code, spec)| Some((spec.get("healthkit")?.as_str()?.to_string(), code.clone()))).collect()
    })
}

/// A sample's observation payload, or None for a type that isn't one.
fn observation(sample: &Value) -> Read<Option<Value>> {
    let Some(code) = hashable(need(sample, "type")?)?.and_then(|t| codes().get(t)) else { return Ok(None) };
    let value = match need(sample, "value")? {
        Value::String(s) => Value::String(snake(s)), // asleepREM -> asleep_rem
        v => v.clone(),
    };
    let given = get(sample, "unit")?;
    let unit = match hashable(given)? {
        Some(u) => UNITS.iter().find(|(k, _)| *k == u).map_or(Some(given.clone()), |(_, v)| v.map(Value::from)),
        None => Some(given.clone()),
    };
    let start = need(sample, "start")?;
    let end = sample.as_object().and_then(|o| o.get("end")).unwrap_or(start);
    let mut out = json!({"code": code, "value": value, "time": {"start": start, "end": end}});
    if let Some(unit) = unit.filter(truthy) {
        out["unit"] = unit;
    }
    Ok(Some(out))
}

fn health_workout(raw: &Value) -> Read<Mapped> {
    let start = need(raw, "start")?;
    let end = raw.as_object().and_then(|o| o.get("end")).unwrap_or(start);
    let totals = dict(get(raw, "raw")?)?;
    let given = entry(totals, "duration_s");
    let duration = if given.is_number() { given.clone() } else { seconds(start, end)? };
    let mut metrics = Map::new();
    metrics.insert("duration".into(), json!({"value": duration, "unit": "s"}));
    for (key, code, unit) in HEALTH_TOTALS {
        let v = entry(totals, key);
        if v.is_number() {
            metrics.insert(code.into(), json!({"value": v, "unit": unit}));
        }
    }
    let kind = get(raw, "value")?;
    let kind = if truthy(kind) { text(kind) } else { "other".into() };
    let name = lookup(&HEALTH_ACTIVITIES, &kind).map_or_else(|| spaced(&kind).to_lowercase(), String::from);
    Ok(Mapped {
        session: Some(json!({"name": name, "time": {"start": start, "end": end}, "metrics": metrics})),
        ..Mapped::default()
    })
}

/// Each run of capitals after the first character starts a new word: asleepREM -> asleep_rem.
fn snake(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        let continues_a_run = i > 1 && chars[i - 1].is_ascii_uppercase();
        if i > 0 && c.is_ascii_uppercase() && !continues_a_run {
            out.push('_');
        }
        out.push(c);
    }
    out.to_lowercase()
}

/// A space between a lowercase letter or digit and a capital: crossTraining -> cross Training.
fn spaced(s: &str) -> String {
    let mut out = String::new();
    let mut previous: Option<char> = None;
    for c in s.chars() {
        if c.is_ascii_uppercase() && previous.is_some_and(|p| p.is_ascii_lowercase() || p.is_ascii_digit()) {
            out.push(' ');
        }
        out.push(c);
        previous = Some(c);
    }
    out
}

// -- reading raw payloads --------------------------------------------------------

/// `ts` as an instant written in `offset` (such as -05:00), so its local date is the source's.
fn at(ts: &Value, offset: &Value) -> Read<String> {
    let mut m = moment(ts)?;
    if truthy(offset) {
        if let Some(minutes) = offset_minutes(offset.as_str().ok_or(Unreadable)?) {
            if minutes.abs() >= 24 * 60 {
                return Err(Unreadable);
            }
            m.offset_minutes = minutes;
        }
    }
    Ok(m.stamp())
}

/// `[+-]HH:MM`, in minutes; the minutes may run past 59.
fn offset_minutes(s: &str) -> Option<i32> {
    let b = s.as_bytes();
    let shaped = b.len() == 6 && matches!(b[0], b'+' | b'-') && b[3] == b':';
    if !shaped || ![1, 2, 4, 5].iter().all(|&i| b[i].is_ascii_digit()) {
        return None;
    }
    let minutes = s[1..3].parse::<i32>().ok()? * 60 + s[4..6].parse::<i32>().ok()?;
    Some(if b[0] == b'-' { -minutes } else { minutes })
}

fn seconds(start: &Value, end: &Value) -> Read<Value> {
    Ok(json!((moment(end)?.micros - moment(start)?.micros) as f64 / 1e6))
}

/// `v / 1000`.
fn thousandth(v: &Value) -> Read<Value> {
    Ok(json!(v.as_f64().ok_or(Unreadable)? / 1000.0))
}

fn quantity(code: &str, value: Value, unit: Option<&str>, start: &str, end: Option<&str>) -> Value {
    let mut time = json!({"start": start});
    if let Some(end) = end.filter(|e| *e != start) {
        time["end"] = end.into();
    }
    let mut out = json!({"code": code, "value": value, "time": time});
    if let Some(unit) = unit {
        out["unit"] = unit.into();
    }
    out
}

fn measure(value: &Value, unit: Option<&str>) -> Value {
    match unit {
        Some(unit) => json!({"value": value, "unit": unit}),
        None => json!({"value": value}),
    }
}

/// The score of a scored WHOOP record.
fn scored(raw: &Value) -> Read<Option<&Map<String, Value>>> {
    if get(raw, "score_state")? == "SCORED" { dict(get(raw, "score")?) } else { Ok(None) }
}

/// An object, or none if the value is empty.
pub(crate) fn dict(v: &Value) -> Read<Option<&Map<String, Value>>> {
    if truthy(v) { v.as_object().map(Some).ok_or(Unreadable) } else { Ok(None) }
}

fn entry<'a>(map: Option<&'a Map<String, Value>>, key: &str) -> &'a Value {
    map.and_then(|m| m.get(key)).unwrap_or(&Value::Null)
}

/// The value at `key` of an object, null if it has none.
pub(crate) fn get<'a>(raw: &'a Value, key: &str) -> Read<&'a Value> {
    Ok(raw.as_object().ok_or(Unreadable)?.get(key).unwrap_or(&Value::Null))
}

/// The value at `key` of an object, which must have it.
pub(crate) fn need<'a>(raw: &'a Value, key: &str) -> Read<&'a Value> {
    raw.as_object().ok_or(Unreadable)?.get(key).ok_or(Unreadable)
}

/// A value as a lookup key: its text if a string, none for another scalar. A list or object can't be one.
pub(crate) fn hashable(v: &Value) -> Read<Option<&str>> {
    match v {
        Value::Array(_) | Value::Object(_) => Err(Unreadable),
        _ => Ok(v.as_str()),
    }
}

fn lookup<'a>(table: &[(&str, &'a str)], key: &str) -> Option<&'a str> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unstamped_drops_only_the_revision_times() {
        let raw = json!({"id": 1, "updated_at": "a", "modified_at": "b", "raw": {"modified_at": "c", "x": 2}});
        assert_eq!(unstamped(&raw), json!({"id": 1, "raw": {"x": 2}}));
        assert_eq!(unstamped(&json!(5)), json!(5));
    }

    #[test]
    fn only_a_health_sample_is_stamped() {
        let payload =
            |source: &str, source_type: &str| json!({"source": source, "source_type": source_type, "raw": {}});
        let at = "2026-03-02T15:00:00Z";
        assert_eq!(stamped(payload("apple_health", "workout"), at)["raw"], json!({"modified_at": at}));
        for (source, source_type) in [("whoop", "workout"), ("apple_health", "characteristic")] {
            assert_eq!(stamped(payload(source, source_type), at), payload(source, source_type));
        }
    }

    #[test]
    fn a_whoop_sleep_reads_only_the_stages_and_scores_it_has() {
        let raw = json!({
            "start": "2026-03-02T04:00:00Z", "end": "2026-03-02T12:00:00Z", "timezone_offset": "-05:00",
            "score_state": "SCORED",
            "score": {"stage_summary": {"total_rem_sleep_time_milli": 5_400_000}, "sleep_performance_percentage": 91},
        });
        let mapped = read(&json!({"source": "whoop", "source_type": "sleep", "raw": raw}), |_, _| None).unwrap();
        let read: Vec<(&Value, &Value)> = mapped.observations.iter().map(|o| (&o["code"], &o["value"])).collect();
        assert_eq!(
            read,
            [
                (&json!("sleep_stage"), &json!("in_bed")),
                (&json!("sleep_rem_duration"), &json!(5400.0)),
                (&json!("whoop_sleep_performance"), &json!(91))
            ]
        );
    }

    #[test]
    fn a_whoop_recovery_is_dated_when_its_sleep_ended() {
        let raw = |sleep_id: Value| {
            let score = json!({"recovery_score": 64, "hrv_rmssd_milli": null});
            json!({"source": "whoop", "source_type": "recovery", "raw": {
                "sleep_id": sleep_id, "created_at": "2026-03-02T13:00:00Z", "score_state": "SCORED", "score": score,
            }})
        };
        let sleep = json!({"end": "2026-03-02T12:00:00Z", "timezone_offset": "-05:00"});
        let mapped = read(&raw(json!("s1")), |t, id| (t == "sleep" && id == "s1").then(|| sleep.clone())).unwrap();
        assert_eq!(mapped.related, [("sleep".to_string(), "s1".to_string())]);
        assert_eq!(mapped.observations.len(), 1);
        assert_eq!(mapped.observations[0]["time"]["start"], "2026-03-02T07:00:00.000-05:00");
        let mapped = read(&raw(Value::Null), |_, _| None).unwrap();
        assert!(mapped.related.is_empty());
        assert_eq!(mapped.observations[0]["time"]["start"], "2026-03-02T13:00:00.000Z");
    }

    #[test]
    fn words_make_each_run_of_underscores_and_dashes_a_space() {
        assert_eq!(words("weightlifting_msk"), "weightlifting msk");
        assert_eq!(words("_a-_b-"), " a b ");
    }

    #[test]
    fn snake_and_spaced_split_health_words_at_capitals() {
        let snaked = ["asleepREM", "inBed", "ABc", "aBCd", "Élan"].map(snake);
        assert_eq!(snaked, ["asleep_rem", "in_bed", "a_bc", "a_bcd", "élan"]);
        assert_eq!(["crossTraining", "x9Yz", "ABc"].map(spaced), ["cross Training", "x9 Yz", "ABc"]);
    }

    fn reads(source: &str, source_type: &str, raw: Value) -> Mapped {
        read(&json!({"source": source, "source_type": source_type, "raw": raw}), |_, _| None).unwrap()
    }

    #[test]
    fn a_whoop_workout_is_a_session_named_for_its_sport() {
        let raw = |sport: Value| {
            let score = json!({"average_heart_rate": 140, "kilojoule": null, "strain": 8.2});
            json!({"start": "2026-03-02T12:00:00Z", "end": "2026-03-02T13:30:00Z", "timezone_offset": "-05:00",
                   "sport_name": sport, "score_state": "SCORED", "score": score})
        };
        let session = reads("whoop", "workout", raw(json!("barrys"))).session.unwrap();
        assert_eq!(
            session,
            json!({"name": "Barry's",
                   "time": {"start": "2026-03-02T07:00:00.000-05:00", "end": "2026-03-02T08:30:00.000-05:00"},
                   "metrics": {"duration": {"value": 5400.0, "unit": "s"}, "heart_rate": {"value": 140, "unit": "/min"},
                               "whoop_strain": {"value": 8.2}}})
        );
        let names = [json!("rowing_machine"), json!(""), Value::Null]
            .map(|s| reads("whoop", "workout", raw(s)).session.unwrap()["name"].clone());
        assert_eq!(names, [json!("rowing machine"), json!("workout"), json!("workout")]);
    }

    #[test]
    fn a_whoop_cycle_reads_its_strain_once_scored() {
        let raw = |state: &str| {
            json!({"start": "2026-03-02T09:00:00Z", "timezone_offset": "+01:00", "score_state": state,
                   "score": {"strain": 11.5}})
        };
        let strain = json!({"code": "whoop_strain", "value": 11.5, "time": {"start": "2026-03-02T10:00:00.000+01:00"}});
        assert_eq!(reads("whoop", "cycle", raw("SCORED")).observations, [strain]);
        assert_eq!(reads("whoop", "cycle", raw("PENDING_SCORE")), Mapped::default());
    }

    #[test]
    fn a_time_takes_its_sources_offset_when_it_has_a_sane_one() {
        let ts = json!("2026-03-02T12:00:00Z");
        let offsets = ["-05:90", "+00:00", "bad", ""].map(|o| at(&ts, &json!(o)).unwrap());
        let utc = "2026-03-02T12:00:00.000Z";
        assert_eq!(offsets, ["2026-03-02T05:30:00.000-06:30", utc, utc, utc]);
        for odd in ["x05:00", "+-5:00", "+05:00x"] {
            assert_eq!(at(&ts, &json!(odd)).unwrap(), utc, "{odd}");
        }
        assert!(at(&ts, &json!("+24:00")).is_err());
        assert!(at(&ts, &json!(5)).is_err());
    }

    #[test]
    fn a_health_sample_reads_as_an_observation_in_registry_units() {
        let sample = |t: &str, value: Value, unit: &str| json!({"type": t, "value": value, "unit": unit, "start": "2026-03-02T12:00:00Z"});
        let read = |s: Value| reads("apple_health", "quantity_sample", s).observations;
        let time = json!({"start": "2026-03-02T12:00:00Z", "end": "2026-03-02T12:00:00Z"});
        let heart = read(sample("HKQuantityTypeIdentifierHeartRate", json!(60), "count/min"));
        assert_eq!(heart, [json!({"code": "heart_rate", "value": 60, "unit": "/min", "time": time})]);
        assert_eq!(read(sample("HKQuantityTypeIdentifierBodyMass", json!(80), "kg"))[0]["unit"], "kg");
        assert_eq!(read(sample("HKQuantityTypeIdentifierStepCount", json!(9), "count"))[0].get("unit"), None);
        let stage = sample("HKCategoryTypeIdentifierSleepAnalysis", json!("asleepREM"), "");
        assert_eq!(reads("apple_health", "category_sample", stage).observations[0]["value"], "asleep_rem");
        assert!(read(sample("HKQuantityTypeIdentifierNope", json!(9), "count")).is_empty());
        let listed =
            json!({"type": ["HKQuantityTypeIdentifierHeartRate"], "value": 60, "start": "2026-03-02T12:00:00Z"});
        let source = json!({"source": "apple_health", "source_type": "quantity_sample", "raw": listed});
        assert!(super::read(&source, |_, _| None).is_err());
    }

    #[test]
    fn a_health_workout_is_a_session_with_its_totals() {
        let raw = |value: Value, totals: Value| json!({"value": value, "start": "2026-03-02T12:00:00Z", "end": "2026-03-02T13:00:00Z", "raw": totals});
        let session = |r: Value| reads("apple_health", "workout", r).session.unwrap();
        let totals = json!({"duration_s": 3000, "distance_m": 5000, "energy_kcal": "lots"});
        assert_eq!(
            session(raw(json!("traditionalStrengthTraining"), totals)),
            json!({"name": "strength training",
                   "time": {"start": "2026-03-02T12:00:00Z", "end": "2026-03-02T13:00:00Z"},
                   "metrics": {"duration": {"value": 3000, "unit": "s"}, "distance": {"value": 5000, "unit": "m"}}})
        );
        assert_eq!(
            session(raw(json!("crossTraining"), json!({})))["metrics"],
            json!({"duration": {"value": 3600.0, "unit": "s"}})
        );
        assert_eq!(session(raw(Value::Null, Value::Null))["name"], "workout");
        assert_eq!(session(raw(json!("crossTraining"), Value::Null))["name"], "cross training");
    }

    #[test]
    fn a_quantity_ending_as_it_starts_has_no_end() {
        assert_eq!(quantity("x", json!(1), None, "a", Some("a"))["time"], json!({"start": "a"}));
        assert_eq!(quantity("x", json!(1), None, "a", Some("b"))["time"], json!({"start": "a", "end": "b"}));
    }
}
