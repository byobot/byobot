//! The analysis views, read as an agent reads them: through `query`.

use byobot_core::store::Store;
use byobot_core::writes::{self, New};
use byobot_core::{query, sources};
use serde_json::{Value, json};

use crate::world::{Scratch, at};

fn open(d: &Scratch) -> Store {
    d.open("a", at(1_772_000_000_000_000, 0))
}

fn me() -> Value {
    json!({"kind": "human", "id": "me"})
}

fn lift(activity: &str, start: &str, reps: i64, kg: Option<f64>, rpe: Option<f64>, location: &str) -> New {
    let mut metrics = json!({"reps": {"value": reps}});
    if let Some(kg) = kg {
        metrics["load"] = json!({"value": kg, "unit": "kg"});
    }
    if let Some(rpe) = rpe {
        metrics["rpe"] = json!({"value": rpe});
    }
    let payload =
        json!({"activity_id": activity, "location_id": location, "time": {"start": start}, "metrics": metrics});
    New { kind: "effort".into(), id: None, payload }
}

fn warmup(mut set: New) -> New {
    set.payload["warmup"] = true.into();
    set
}

/// A store with sets of one row, one of them a warmup.
fn fixture() -> Scratch {
    let d = Scratch::new();
    let mut s = open(&d);
    let row = New {
        kind: "activity".into(),
        id: Some("x.row".into()),
        payload: json!({"name": "Row", "targets": {"main": ["lats"], "synergists": ["biceps", "rear_delts"]}}),
    };
    writes::log(
        &mut s,
        &me(),
        &[
            row,
            warmup(lift("x.row", "2026-03-04T09:55:00-05:00", 10, Some(20.0), None, "example_gym")),
            lift("x.row", "2026-03-04T10:00:00-05:00", 8, Some(60.0), Some(7.0), "example_gym"),
            lift("x.row", "2026-03-04T10:05:00-05:00", 6, Some(70.0), Some(9.0), "example_gym"),
            lift("x.row", "2026-03-04T10:10:00-05:00", 20, None, None, "example_gym"),
            lift("x.row", "2026-03-06T10:00:00-05:00", 5, Some(80.0), None, "home"),
            lift("x.row", "2026-03-09T10:00:00-05:00", 8, Some(62.0), None, "example_gym"),
        ],
    )
    .unwrap();
    d
}

fn rows(d: &Scratch, sql: &str) -> Value {
    query::query(d.0.join("a.db"), sql, 1000, 10.0).unwrap()["rows"].clone()
}

/// Equal as an agent reads them: 6 and 6.0 are one number.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y)),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

fn assert_rows(got: Value, want: Value) {
    assert!(same(&got, &want), "got {got}\nwant {want}");
}

#[test]
fn exercise_progress_is_one_row_per_activity_location_and_day() {
    let f = fixture();
    assert_rows(
        rows(&f, "SELECT * FROM exercise_progress WHERE local_date = '2026-03-04'"),
        json!([{"local_date": "2026-03-04", "activity_id": "x.row", "activity_name": "Row", "location_id": "example_gym",
            "sets": 3, "total_reps": 34, "max_reps": 20, "max_load_kg": 70.0, "volume_kg": 900.0,
            "max_e1rm_kg": 84.0, "avg_rpe": 8.0}]),
    );
    assert_rows(
        rows(&f, "SELECT location_id FROM exercise_progress ORDER BY local_date"),
        json!([{"location_id": "example_gym"}, {"location_id": "home"}, {"location_id": "example_gym"}]),
    );
}

#[test]
fn a_warmup_is_a_strength_set_left_out_of_totals() {
    let f = fixture();
    assert_rows(
        rows(&f, "SELECT reps, warmup FROM strength_sets WHERE local_date = '2026-03-04' ORDER BY started_at LIMIT 2"),
        json!([{"reps": 10, "warmup": 1}, {"reps": 8, "warmup": null}]),
    );
}

#[test]
fn volume_counts_both_of_a_pair_and_both_sides() {
    let d = Scratch::new();
    let mut s = open(&d);
    let set = |activity: &str, side: Option<&str>| {
        let mut set = lift(activity, "2026-03-04T10:00:00-05:00", 10, Some(20.0), None, "example_gym");
        if let Some(side) = side {
            set.payload["side"] = side.into();
        }
        set
    };
    let sets = [
        set("barbell_back_squat", None),
        set("dumbbell_bench_press", None),
        set("goblet_squat", None),
        set("dumbbell_one_arm_row", None),
        set("dumbbell_one_arm_row", Some("left")),
        set("cable_one_arm_curl", Some("both")),
        set("bulgarian_split_squat", None),
    ];
    writes::log(&mut s, &me(), &sets).unwrap();
    let by = "SELECT activity_id, side, load_kg, volume_kg FROM strength_sets ORDER BY activity_id, side";
    let row = |activity: &str, side: Option<&str>, kg: f64| json!({"activity_id": activity, "side": side, "load_kg": 20.0, "volume_kg": kg});
    assert_rows(
        rows(&d, by),
        json!([
            row("barbell_back_squat", None, 200.0),
            row("bulgarian_split_squat", None, 800.0),
            row("cable_one_arm_curl", Some("both"), 400.0),
            row("dumbbell_bench_press", None, 400.0),
            row("dumbbell_one_arm_row", None, 400.0),
            row("dumbbell_one_arm_row", Some("left"), 200.0),
            row("goblet_squat", None, 200.0),
        ]),
    );
    assert_rows(rows(&d, "SELECT sum(volume_kg) AS kg FROM exercise_progress"), json!([{"kg": 2600.0}]));
    let pecs = "SELECT main_volume_kg AS kg FROM weekly_volume_by_muscle WHERE muscle = 'pecs'";
    assert_rows(rows(&d, pecs), json!([{"kg": 400.0}]));
}

#[test]
fn weekly_volume_counts_each_set_for_every_muscle_it_works() {
    let f = fixture();
    let week = |start: &str, muscle: &str, main: i64, synergist: i64, kg: Option<f64>| {
        json!({"week_start": start, "muscle": muscle, "main_sets": main, "synergist_sets": synergist,
            "main_volume_kg": kg})
    };
    assert_rows(
        rows(&f, "SELECT * FROM weekly_volume_by_muscle ORDER BY week_start, muscle"),
        json!([
            week("2026-03-02", "biceps", 0, 4, None),
            week("2026-03-02", "lats", 4, 0, Some(1300.0)),
            week("2026-03-02", "rear_delts", 0, 4, None),
            week("2026-03-09", "biceps", 0, 1, None),
            week("2026-03-09", "lats", 1, 0, Some(496.0)),
            week("2026-03-09", "rear_delts", 0, 1, None),
        ]),
    );
}

#[test]
fn daily_takes_each_value_from_one_source_yours_first() {
    let f = fixture();
    let mut s = open(&f);
    let sample = |id: &str, kind: &str, at: &str, value: f64, unit: &str| {
        json!({"source": "apple_health", "source_id": id, "type": format!("HKQuantityTypeIdentifier{kind}"),
            "start": at, "end": at, "value": value, "unit": unit})
    };
    let samples = [
        sample("bm0", "BodyMass", "2026-03-04T07:00:00-05:00", 82.0, "kg"),
        sample("bm1", "BodyMass", "2026-03-05T07:00:00-05:00", 81.6, "kg"),
        sample("ws0", "WalkingSpeed", "2026-03-05T09:00:00-05:00", 1.2, "m/s"),
        sample("ws1", "WalkingSpeed", "2026-03-05T17:00:00-05:00", 1.4, "m/s"),
    ];
    sources::ingest_samples(&mut s, &samples, &[]).unwrap();
    let observed = json!({"code": "body_mass", "value": 81.5, "unit": "kg",
        "time": {"start": "2026-03-04T08:00:00-05:00"}, "modality": "self_reported"});
    writes::log(&mut s, &me(), &[New { kind: "observation".into(), id: None, payload: observed }]).unwrap();
    drop(s);
    assert_rows(
        rows(&f, "SELECT date, code, round(value, 2) AS value, unit, source FROM daily ORDER BY date, code"),
        json!([
            {"date": "2026-03-04", "code": "body_mass", "value": 81.5, "unit": "kg", "source": null},
            {"date": "2026-03-05", "code": "body_mass", "value": 81.6, "unit": "kg", "source": "apple_health"},
            {"date": "2026-03-05", "code": "walking_speed", "value": 1.3, "unit": "m/s", "source": "apple_health"},
        ]),
    );
}

#[test]
fn a_whoop_night_and_the_day_it_starts_count_toward_the_morning_you_woke() {
    let f = fixture();
    let mut s = open(&f);
    // The cycle starts at sleep onset, 23:00 on Mar 1 local; you woke at 07:00 on Mar 2.
    let sleep = json!({"id": "s1", "start": "2026-03-02T04:00:00.000Z", "end": "2026-03-02T12:00:00.000Z",
        "timezone_offset": "-05:00", "nap": false, "updated_at": "2026-03-02T12:30:00.000Z", "score_state": "SCORED",
        "score": {"stage_summary": {"total_light_sleep_time_milli": 14_400_000, "total_awake_time_milli": 3_600_000},
            "sleep_performance_percentage": 90}});
    let cycle = json!({"id": 1, "start": "2026-03-02T04:00:00.000Z", "end": null, "timezone_offset": "-05:00",
        "updated_at": "2026-03-02T20:00:00.000Z", "score_state": "SCORED", "score": {"strain": 12.0}});
    let recovery = json!({"cycle_id": 1, "sleep_id": "s1", "created_at": "2026-03-02T12:10:00.000Z",
        "updated_at": "2026-03-02T12:10:00.000Z", "score_state": "SCORED", "score": {"recovery_score": 70}});
    let records = [
        ("sleep".to_string(), "s1".to_string(), sleep),
        ("cycle".to_string(), "1".to_string(), cycle),
        ("recovery".to_string(), "1".to_string(), recovery),
    ];
    sources::ingest(&mut s, "whoop", &records, &[]).unwrap();
    drop(s);
    let day = |code: &str| json!({"code": code, "date": "2026-03-02"});
    assert_rows(
        rows(&f, "SELECT code, date FROM daily ORDER BY code"),
        json!([
            day("asleep"),
            day("sleep_awake_duration"),
            day("whoop_recovery_score"),
            day("whoop_sleep_performance"),
            day("whoop_strain"),
        ]),
    );
}

#[test]
fn a_whoop_sleep_ending_in_the_evening_lands_wholly_on_the_day_it_ends() {
    let f = fixture();
    let mut s = open(&f);
    // 11:00 to 19:00 on Mar 2 local.
    let sleep = json!({"id": "s1", "start": "2026-03-02T16:00:00.000Z", "end": "2026-03-03T00:00:00.000Z",
        "timezone_offset": "-05:00", "nap": false, "updated_at": "2026-03-03T00:30:00.000Z", "score_state": "SCORED",
        "score": {"stage_summary": {"total_light_sleep_time_milli": 14_400_000, "total_awake_time_milli": 3_600_000},
            "sleep_performance_percentage": 90}});
    let recovery = json!({"cycle_id": 1, "sleep_id": "s1", "created_at": "2026-03-03T00:10:00.000Z",
        "updated_at": "2026-03-03T00:10:00.000Z", "score_state": "SCORED", "score": {"recovery_score": 70}});
    let records = [("sleep".to_string(), "s1".to_string(), sleep), ("recovery".to_string(), "1".to_string(), recovery)];
    sources::ingest(&mut s, "whoop", &records, &[]).unwrap();
    drop(s);
    let day = |code: &str| json!({"code": code, "date": "2026-03-02"});
    assert_rows(
        rows(&f, "SELECT code, date FROM daily ORDER BY code"),
        json!([
            day("asleep"),
            day("sleep_awake_duration"),
            day("whoop_recovery_score"),
            day("whoop_sleep_performance"),
        ]),
    );
}

#[test]
fn plan_vs_actual_reads_a_set_against_its_targets_in_kg() {
    let f = fixture();
    let mut s = open(&f);
    let plan = "01a2147e-0000-7000-8000-000000000001";
    let target = json!({"reps": {"min": 8, "max": 12}, "load": {"min": 100, "max": 110, "unit": "[lb_av]"}});
    let payload = json!({"time": {"start": "2026-03-11T00:00:00", "end": "2026-03-12T00:00:00"}, "name": "Pull",
        "blocks": [{"id": "b", "metrics": {"rest": {"value": 2, "unit": "min"}},
            "efforts": [{"id": "row", "activity_id": "x.row", "metrics": target}]}]});
    let mut set = lift("x.row", "2026-03-11T10:00:00-05:00", 7, Some(45.0), None, "example_gym");
    set.payload["metrics"]["rir"] = json!({"value": 1});
    set.payload["metrics"]["rest"] = json!({"value": 95, "unit": "s"});
    set.payload["round"] = json!(1);
    set.payload["links"] = json!({"answers": {"kind": "planned_session", "id": plan, "part": "row"}});
    let planned = New { kind: "planned_session".into(), id: Some(plan.into()), payload };
    let mut other = set.clone();
    other.payload["activity_id"] = json!("x.pulldown");
    other.payload["round"] = json!(2);
    let logged = writes::log(&mut s, &me(), &[planned, set, other]).unwrap();
    drop(s);
    assert_rows(
        rows(
            &f,
            "SELECT activity_id, actual_reps, target_reps_min, target_load_kg_min, target_rest_s FROM plan_vs_actual WHERE round = 2",
        ),
        json!([{"activity_id": "x.pulldown", "actual_reps": 7.0, "target_reps_min": null, "target_load_kg_min": null,
            "target_rest_s": null}]),
    );
    let lb = 0.45359237;
    assert_rows(
        rows(&f, "SELECT * FROM plan_vs_actual WHERE round = 1"),
        json!([{"effort_id": logged[1]["record"]["id"], "planned_session_id": plan, "planned_effort_id": "row", "activity_id": "x.row", "round": 1,
            "local_date": "2026-03-11", "target_reps": null, "target_reps_min": 8.0, "target_reps_max": 12.0,
            "target_load_kg": null, "target_load_kg_min": 100.0 * lb, "target_load_kg_max": 110.0 * lb,
            "actual_reps": 7.0, "actual_load_kg": 45.0, "actual_rir": 1.0, "target_rest_s": 120.0,
            "actual_rest_s": 95.0}]),
    );
}
