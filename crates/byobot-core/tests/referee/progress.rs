//! `progress`: what each number compares, in a full logbook and a new one.

use byobot_core::sources;
use byobot_core::store::Store;
use byobot_core::table::command_named;
use byobot_core::writes::{self, New};
use serde_json::{Value, json};

use crate::world::{Scratch, at, ms, rid};

const TODAY: &str = "2026-12-27T18:00:00-05:00";

struct Book {
    store: Store,
    _dir: Scratch,
}

impl Book {
    fn new() -> Book {
        let dir = Scratch::new();
        let store = dir.open("a", at(ms(TODAY) * 1000, -300));
        Book { store, _dir: dir }
    }

    fn log(&mut self, records: Vec<New>) {
        writes::log(&mut self.store, &json!({"kind": "human", "id": "me"}), &records).unwrap();
    }

    fn progress(&mut self, args: Value) -> Value {
        let Value::Object(args) = args else { panic!("{args}") };
        command_named("progress").unwrap().run(&mut self.store, &json!({"kind": "human", "id": "me"}), args).unwrap()
    }

    fn strength(&mut self, days: i64) -> Value {
        self.progress(json!({"of": "strength", "days": days}))
    }

    fn cardio(&mut self, days: i64) -> Value {
        self.progress(json!({"of": "cardio", "days": days}))
    }
}

/// The local time `minutes` after 10:00, `ago` days before today.
fn time(ago: i64, minutes: i64) -> String {
    let start = ms("2026-12-27T10:00:00-05:00") - ago * 86_400_000 + minutes * 60_000;
    let moment = byobot_core::time::Moment { micros: start * 1000, offset_minutes: -300 };
    moment.stamp().unwrap()
}

fn session(name: &str, ago: i64, minutes: i64) -> New {
    New {
        kind: "session".into(),
        id: Some(rid("session", name)),
        payload: json!({"name": name, "status": "completed", "time": {"start": time(ago, 0), "end": time(ago, minutes)}}),
    }
}

/// An effort of the session `name`, from `minute` in.
fn effort(name: &str, ago: i64, minute: i64, activity: &str, metrics: Value) -> New {
    let payload = json!({"activity_id": activity, "status": "completed", "time": {"start": time(ago, minute)},
        "links": {"part_of": {"kind": "session", "id": rid("session", name)}}, "metrics": metrics});
    New { kind: "effort".into(), id: None, payload }
}

fn lb(load: f64, reps: i64) -> Value {
    json!({"load": {"value": load, "unit": "[lb_av]"}, "reps": {"value": reps}})
}

fn with(mut record: New, key: &str, value: Value) -> New {
    record.payload[key] = value;
    record
}

/// A workout `ago` days ago of one set of each lift.
fn workout(ago: i64, sets: &[(&str, Value)]) -> Vec<New> {
    let name = format!("day {ago}");
    let efforts = sets.iter().enumerate().map(|(n, (activity, m))| effort(&name, ago, n as i64, activity, m.clone()));
    std::iter::once(session(&name, ago, 60)).chain(efforts).collect()
}

fn row<'a>(progress: &'a Value, activity: &str) -> &'a Value {
    progress["exercises"].as_array().unwrap().iter().find(|e| e["activity_id"] == activity).unwrap()
}

const SQUAT: &str = "barbell_back_squat";
const BENCH: &str = "barbell_bench_press";
const CURL: &str = "dumbbell_curl";

#[test]
fn a_lift_compares_its_best_of_the_last_four_weeks_with_the_last_four_before_the_lookback() {
    let mut b = Book::new();
    for (ago, load, reps) in
        [(200, 185.0, 5), (110, 205.0, 5), (100, 200.0, 5), (60, 215.0, 5), (20, 230.0, 5), (3, 225.0, 5)]
    {
        b.log(workout(ago, &[(SQUAT, lb(load, reps))]));
    }
    for (days, was) in [(28, 215.0), (91, 205.0), (182, 185.0), (364, 185.0)] {
        let progress = b.strength(days);
        let squat = row(&progress, SQUAT);
        assert_eq!(squat["best"], json!({"load": {"value": 230.0, "unit": "[lb_av]"}, "reps": {"value": 5.0}}));
        assert_eq!(
            squat["change"],
            json!({"code": "load", "by": 230.0 - was, "unit": "[lb_av]", "better": true}),
            "{days} days"
        );
    }
}

#[test]
fn the_same_weight_changes_by_reps_and_a_lift_without_one_by_what_it_has() {
    let mut b = Book::new();
    let hold = |s: i64| json!({"duration": {"value": s, "unit": "s"}});
    let reps = |n: i64| json!({"reps": {"value": n}});
    b.log(workout(
        40,
        &[(BENCH, lb(165.0, 5)), ("pull_up_overhand_grip", reps(8)), ("side_plank", hold(45)), (SQUAT, lb(200.0, 8))],
    ));
    b.log(workout(
        5,
        &[(BENCH, lb(165.0, 7)), ("pull_up_overhand_grip", reps(8)), ("side_plank", hold(60)), (SQUAT, lb(205.0, 5))],
    ));
    let progress = b.strength(28);
    let change = |id: &str| row(&progress, id)["change"].clone();
    assert_eq!(change(BENCH), json!({"code": "reps", "by": 2.0, "better": true}));
    assert_eq!(change("pull_up_overhand_grip"), json!({"code": "reps", "by": 0.0, "better": null}));
    assert_eq!(change("side_plank"), json!({"code": "duration", "by": 15.0, "unit": "s", "better": true}));
    assert_eq!(change(SQUAT), json!({"code": "reps", "by": -3.0, "better": false}), "more weight, but a weaker set");
}

#[test]
fn weights_compare_only_at_the_gym_you_last_did_the_lift() {
    let mut b = Book::new();
    for gym in ["example_gym", "hotel"] {
        b.log(vec![New { kind: "location".into(), id: Some(gym.into()), payload: json!({"name": gym}) }]);
    }
    for (ago, gym, load) in
        [(45, "example_gym", 100.0), (30, "hotel", 120.0), (12, "hotel", 125.0), (2, "example_gym", 110.0)]
    {
        let mut records = workout(ago, &[(CURL, lb(load, 8))]);
        records[0].payload["location_id"] = gym.into();
        b.log(records);
    }
    let progress = b.strength(28);
    let curl = row(&progress, CURL);
    assert_eq!((&curl["location_id"], &curl["change"]["by"]), (&json!("example_gym"), &json!(10.0)));
}

#[test]
fn an_empty_logbook_and_one_with_a_single_workout_have_nothing_to_compare() {
    let mut b = Book::new();
    let empty = b.strength(91);
    assert_eq!(
        (&empty["exercises"], &empty["sets_per_week"], &empty["workouts"]),
        (&json!([]), &json!({}), &json!([]))
    );
    let empty = b.cardio(91);
    assert_eq!((&empty["kinds"], &empty["workouts"]), (&json!([]), &json!([])));
    assert_eq!(empty["per_week"], json!({"duration": 0.0, "distance": 0.0}));
    b.log(workout(0, &[(SQUAT, lb(135.0, 5)), (SQUAT, lb(145.0, 5))]));
    for days in [28, 364] {
        let progress = b.strength(days);
        let squat = row(&progress, SQUAT);
        assert_eq!(
            (&squat["first_time"], &squat["change"], &squat["workouts"]),
            (&json!(true), &Value::Null, &json!(1))
        );
        assert_eq!(progress["sets_per_week"]["quads"], 2.0, "one week of training, not {days} days of it");
        assert_eq!(progress["workouts"][0]["sets"], 2);
    }
}

#[test]
fn a_lookback_longer_than_the_logbook_compares_with_the_first_workout_in_it() {
    let mut b = Book::new();
    for (ago, load) in [(50, 100.0), (43, 110.0), (6, 130.0)] {
        b.log(workout(ago, &[(BENCH, lb(load, 5))]));
    }
    assert_eq!(row(&b.strength(364), BENCH)["change"]["by"], 30.0);
    assert_eq!(row(&b.strength(28), BENCH)["change"]["by"], 20.0);
}

#[test]
fn the_exercises_you_do_most_and_still_do_come_first_at_every_lookback() {
    let mut b = Book::new();
    for week in 0..20 {
        let mut sets = vec![(BENCH, lb(150.0, 5))];
        if week % 2 == 0 {
            sets.push((SQUAT, lb(200.0, 5)));
        }
        if week >= 6 {
            sets.push((CURL, lb(30.0, 10)));
        }
        if week >= 10 {
            sets.push(("goblet_squat", lb(50.0, 10)));
        }
        b.log(workout(week * 7 + 1, &sets));
    }
    for days in [28, 91, 182, 364] {
        let progress = b.strength(days);
        let shown: Vec<(&str, bool)> = progress["exercises"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| (e["activity_id"].as_str().unwrap(), e["current"].as_bool().unwrap()))
            .collect();
        assert_eq!(shown, [(BENCH, true), (SQUAT, true), (CURL, false), ("goblet_squat", false)], "{days} days");
        assert_eq!(row(&progress, CURL)["change"], Value::Null);
    }
}

#[test]
fn warmups_skipped_sets_cardio_and_drills_are_no_exercises() {
    let mut b = Book::new();
    let mut records = workout(
        1,
        &[
            (SQUAT, lb(200.0, 5)),
            (SQUAT, lb(95.0, 5)),
            (BENCH, lb(150.0, 5)),
            ("arm_circle", json!({"reps": {"value": 10}})),
        ],
    );
    records[2] = with(records[2].clone(), "warmup", true.into());
    records[3] = with(records[3].clone(), "status", "skipped".into());
    records.push(effort("day 1", 1, 9, "treadmill_run", json!({"duration": {"value": 15, "unit": "min"}})));
    b.log(records);
    let progress = b.strength(28);
    assert_eq!(progress["exercises"].as_array().unwrap().len(), 1, "{progress}");
    assert_eq!(progress["sets_per_week"]["quads"], 1.0);
}

#[test]
fn one_exercise_has_the_best_set_of_each_workout_in_the_lookback() {
    let mut b = Book::new();
    for (ago, load) in [(120, 185.0), (30, 215.0), (2, 225.0)] {
        b.log(workout(ago, &[(SQUAT, lb(load, 5)), (SQUAT, lb(load - 20.0, 5)), (BENCH, lb(150.0, 5))]));
    }
    let progress = b.progress(json!({"of": "strength", "days": 91, "activity": SQUAT}));
    let times = progress["times"].as_array().unwrap();
    let loads: Vec<&Value> = times.iter().map(|t| &t["best"]["load"]["value"]).collect();
    assert_eq!(loads, [&json!(215.0), &json!(225.0)]);
    assert_eq!((&times[1]["on"], &times[1]["sets"]), (&json!("2026-12-25"), &json!(2)));
    assert_eq!(progress["exercise"]["change"]["by"], 40.0);
}

#[test]
fn a_lift_with_no_weight_compares_across_gyms() {
    let mut b = Book::new();
    for gym in ["example_gym", "hotel"] {
        b.log(vec![New { kind: "location".into(), id: Some(gym.into()), payload: json!({"name": gym}) }]);
    }
    for (ago, gym, reps) in [(40, "hotel", 6), (2, "example_gym", 9)] {
        let metrics = json!({"load": {"value": 0, "unit": "kg"}, "reps": {"value": reps}});
        let mut records = workout(ago, &[("pull_up_overhand_grip", metrics)]);
        records[0].payload["location_id"] = gym.into();
        b.log(records);
    }
    let change = row(&b.strength(28), "pull_up_overhand_grip")["change"].clone();
    assert_eq!(change, json!({"code": "reps", "by": 3.0, "better": true}));
}

#[test]
fn the_best_set_is_the_one_that_says_you_could_lift_the_most_once() {
    let mut b = Book::new();
    let kg = |code: &str, v: f64, reps: i64| json!({code: {"value": v, "unit": "kg"}, "reps": {"value": reps}});
    let (dip, load, help) = ("assisted_dip", "load", "assistance");
    b.log(workout(40, &[(dip, kg(help, 26.0, 9)), (BENCH, kg(load, 100.0, 15))]));
    b.log(workout(
        3,
        &[
            (dip, kg(help, 20.0, 9)),
            (dip, kg(help, 19.0, 5)),
            (SQUAT, lb(225.0, 1)),
            (SQUAT, lb(200.0, 3)),
            (BENCH, kg(load, 125.0, 6)),
        ],
    ));
    let progress = b.strength(28);
    assert_eq!(row(&progress, SQUAT)["best"]["load"]["value"], 225.0);
    let dips = row(&progress, dip);
    assert_eq!(dips["best"]["assistance"]["value"], 20.0);
    assert_eq!(dips["change"], json!({"code": "assistance", "by": -6.0, "unit": "kg", "better": true}));
    let level = json!({"code": "reps", "by": -9.0, "better": null});
    assert_eq!(row(&progress, BENCH)["change"], level, "more weight for fewer reps, worth the same");
}

#[test]
fn a_lift_is_told_by_what_its_last_four_weeks_have() {
    let mut b = Book::new();
    b.log(workout(60, &[("parallel_bar_dip", lb(25.0, 5)), (SQUAT, lb(230.0, 5))]));
    b.log(workout(3, &[("parallel_bar_dip", json!({"reps": {"value": 12}})), (SQUAT, lb(200.0, 5))]));
    let progress = b.strength(91);
    assert_eq!(row(&progress, "parallel_bar_dip")["best"], json!({"reps": {"value": 12.0}}));
    assert_eq!(row(&progress, SQUAT)["best"]["load"]["value"], 200.0);
}

#[test]
fn a_lift_compares_with_only_the_last_four_weeks_before_the_lookback() {
    let mut b = Book::new();
    for (ago, load) in [(200, 300.0), (128, 290.0), (100, 205.0), (29, 240.0), (1, 230.0)] {
        b.log(workout(ago, &[(SQUAT, lb(load, 5))]));
    }
    let progress = b.strength(91);
    let squat = row(&progress, SQUAT);
    assert_eq!((&squat["best"]["load"]["value"], &squat["change"]["by"]), (&json!(230.0), &json!(25.0)));
}

#[test]
fn the_lookback_starts_the_day_after_the_same_weekday_four_weeks_back() {
    let mut b = Book::new();
    for ago in [400, 365, 364, 28, 27, 0] {
        b.log(workout(ago, &[(SQUAT, lb(200.0, 5)), (SQUAT, lb(200.0, 5))]));
        b.log(vec![
            session(&format!("run {ago}"), ago, 30),
            effort(&format!("run {ago}"), ago, 0, "rower", seconds(700.0)),
        ]);
    }
    let progress = b.strength(28);
    assert_eq!(
        (&progress["from"], &progress["to"], &progress["days"]),
        (&json!("2026-11-30"), &json!("2026-12-27"), &json!(28))
    );
    assert_eq!(progress["workouts"].as_array().unwrap().len(), 2);
    assert_eq!(progress["sets_per_week"]["quads"], 1.0, "four sets over four weeks");
    assert_eq!(row(&progress, SQUAT)["workouts"], 4);
    let progress = b.cardio(28);
    assert_eq!(progress["workouts"].as_array().unwrap().len(), 2);
    assert_eq!(kind(&progress, "rower", "duration")["workouts"], 4);
}

#[test]
fn an_exercise_you_have_not_done_for_four_weeks_is_one_you_left() {
    let mut b = Book::new();
    let run = |ago: i64, activity: &str, s: f64| {
        let name = format!("{activity} {ago}");
        vec![session(&name, ago, 30), effort(&name, ago, 0, activity, seconds(s))]
    };
    b.log(workout(0, &[(SQUAT, lb(200.0, 5)), (SQUAT, lb(200.0, 5))]));
    b.log(workout(27, &[(BENCH, lb(150.0, 5))]));
    b.log(workout(28, &[(CURL, lb(30.0, 10))]));
    b.log(run(0, "outdoor_run", 1800.0));
    b.log(run(27, "outdoor_ride", 3600.0));
    b.log(run(28, "elliptical", 900.0));
    for (ago, s) in [(200, 600.0), (110, 1200.0), (100, 1000.0)] {
        b.log(run(ago, "rower", s));
    }
    let progress = b.strength(91);
    let current = |id: &str| row(&progress, id)["current"].clone();
    assert_eq!((current(BENCH), current(CURL)), (json!(true), json!(false)));
    let progress = b.cardio(28);
    let current = |id: &str| kind(&progress, id, "duration")["current"].clone();
    assert_eq!((current("outdoor_ride"), current("elliptical")), (json!(true), json!(false)));
    let rower = kind(&progress, "rower", "duration");
    assert_eq!((&rower["current"], &rower["now"]), (&json!(false), &json!(1100.0)), "its own last four weeks");
}

fn seconds(s: f64) -> Value {
    json!({"duration": {"value": s, "unit": "s"}})
}

/// Six 800s `ago` days ago against a target of 3:44 to 3:52, after a ten-minute warmup, with 90 s between.
fn track(ago: i64, times: [f64; 6]) -> Vec<New> {
    let name = format!("track {ago}");
    let plan = rid("planned_session", &name);
    let metrics = json!({"distance": {"value": 800, "unit": "m"}, "duration": {"min": 224, "max": 232, "unit": "s"}});
    let planned = New {
        kind: "planned_session".into(),
        id: Some(plan.clone()),
        payload: json!({"name": "Track 800s", "time": {"start": time(ago, 0)}, "blocks": [{"id": "main", "rounds": 6,
            "efforts": [{"id": "repeat", "activity_id": "outdoor_run", "metrics": metrics}]}]}),
    };
    let mut records = vec![planned, session(&name, ago, 50)];
    records.push(with(effort(&name, ago, 0, "outdoor_run", seconds(600.0)), "warmup", true.into()));
    for (n, t) in times.into_iter().enumerate() {
        let metrics = json!({"distance": {"value": 800, "unit": "m"}, "duration": {"value": t, "unit": "s"},
            "rest": {"value": if n < 5 { 90 } else { 0 }, "unit": "s"}});
        let mut run = effort(&name, ago, 10 + 5 * n as i64, "outdoor_run", metrics);
        run.payload["links"]["answers"] = json!({"kind": "planned_session", "id": plan, "part": "repeat"});
        records.push(run);
    }
    records
}

fn kind<'a>(progress: &'a Value, activity: &str, measure: &str) -> &'a Value {
    let kinds = progress["kinds"].as_array().unwrap();
    kinds
        .iter()
        .find(|k| k["activity_id"] == activity && k["measure"] == measure)
        .unwrap_or_else(|| panic!("{progress}"))
}

#[test]
fn intervals_average_against_their_target() {
    let mut b = Book::new();
    b.log(track(60, [240.0; 6]));
    b.log(track(2, [228.0, 226.0, 229.0, 227.0, 230.0, 221.0]));
    let progress = b.cardio(28);
    assert_eq!(progress["kinds"].as_array().unwrap().len(), 1, "a distance done again isn't also a time: {progress}");
    let k = kind(&progress, "outdoor_run", "interval");
    assert_eq!(k["distance"], json!({"value": 800.0, "unit": "m"}));
    assert_eq!((&k["now"], &k["change"]), (&json!(227.0), &json!(-13.0)));
    let times = k["times"].as_array().unwrap();
    assert_eq!(times.len(), 1);
    assert_eq!(times[0]["each"], json!([228.0, 226.0, 229.0, 227.0, 230.0, 221.0]));
    assert_eq!((&times[0]["on_target"], &times[0]["target"]), (&json!(5), &json!({"min": 224.0, "max": 232.0})));
    let done = &progress["workouts"][0];
    assert_eq!((&done["duration"], &done["distance"]), (&json!(600.0 + 1361.0 + 450.0), &json!(4800.0)));
    assert_eq!(done["intervals"], json!({"count": 6, "distance": {"value": 800.0, "unit": "m"}}));
}

#[test]
fn intervals_by_time_are_a_kind_apart_from_a_steady_run() {
    let mut b = Book::new();
    let plan = rid("planned_session", "hills");
    let planned = New {
        kind: "planned_session".into(),
        id: Some(plan.clone()),
        payload: json!({"name": "Hills", "time": {"start": time(2, 0)}, "blocks": [
            {"id": "easy", "efforts": [{"id": "steady", "activity_id": "outdoor_run", "metrics": seconds(600.0)}]},
            {"id": "main", "rounds": 4, "efforts": [{"id": "repeat", "activity_id": "outdoor_run", "metrics": seconds(240.0)}]}]}),
    };
    let mut records = vec![planned, session("hills", 2, 40), session("long", 5, 60)];
    records.push(effort("long", 5, 0, "outdoor_run", seconds(3000.0)));
    for (n, (part, took)) in
        [("steady", 600.0), ("repeat", 240.0), ("repeat", 240.0), ("repeat", 230.0), ("repeat", 240.0)]
            .into_iter()
            .enumerate()
    {
        let mut run = effort("hills", 2, 10 * n as i64, "outdoor_run", seconds(took));
        run.payload["links"]["answers"] = json!({"kind": "planned_session", "id": plan, "part": part});
        records.push(run);
    }
    b.log(records);
    let progress = b.cardio(28);
    let kinds: Vec<_> =
        progress["kinds"].as_array().unwrap().iter().map(|k| (&k["timed"], k["times"].clone())).collect();
    let values = |k: &Value| k.as_array().unwrap().iter().map(|t| t["value"].as_f64().unwrap()).collect::<Vec<_>>();
    assert_eq!(kinds.len(), 2, "{progress}");
    for (timed, times) in &kinds {
        let expected = if **timed == true { vec![950.0] } else { vec![3000.0, 600.0] };
        assert_eq!(values(times), expected, "{progress}");
    }
    let done = &progress["workouts"][0];
    assert_eq!(done["intervals"], json!({"count": 4, "duration": 240.0}));
    assert!(done["lacks_distance"].is_null(), "{done}");
}

fn watch(id: &str, ago: i64, minutes: i64, sport: &str, meters: f64) -> Value {
    json!({"source": "apple_health", "source_id": id, "type": "HKWorkoutTypeIdentifier", "start": time(ago, 1),
        "end": time(ago, 1 + minutes), "value": sport,
        "raw": {"duration_s": minutes * 60, "distance_m": meters, "heart_rate_avg_bpm": 148}})
}

#[test]
fn a_run_from_byobot_and_a_watch_counts_once_with_the_watch_s_distance() {
    let mut b = Book::new();
    b.log(vec![session("easy", 1, 32), effort("easy", 1, 0, "outdoor_run", seconds(1920.0))]);
    let before = b.cardio(28);
    let run = kind(&before, "outdoor_run", "duration");
    assert_eq!((&run["now"], &run["change"]), (&json!(1920.0), &Value::Null));
    assert!(before["workouts"][0]["lacks_distance"].is_string(), "{before}");
    let samples = [
        watch("a", 1, 30, "running", 6000.0),
        watch("b", 8, 50, "running", 9000.0),
        watch("c", 9, 40, "traditionalStrengthTraining", 0.0),
    ];
    sources::ingest_samples(&mut b.store, &samples, &[]).unwrap();
    let after = b.cardio(28);
    assert_eq!(after["workouts"].as_array().unwrap().len(), 2, "{after}");
    let run = kind(&after, "outdoor_run", "pace");
    assert_eq!((&run["now"], &run["heart_rate"], &run["workouts"]), (&json!(320.0), &json!(148.0), &json!(2)));
    assert_eq!((&run["change"], &run["times"][1]["value"]), (&json!(-33.33), &json!(300.0)));
    let done = &after["workouts"][0];
    assert_eq!((&done["name"], &done["duration"], &done["distance"]), (&json!("easy"), &json!(1920.0), &json!(6000.0)));
    assert!(done["lacks_distance"].is_null());
    assert_eq!(after["per_week"], json!({"duration": 3827.0, "distance": 11667.0}), "nine days of training");
}

#[test]
fn a_run_before_lifts_counts_its_own_time_and_not_the_watch_s_distance() {
    let mut b = Book::new();
    b.log(vec![
        session("mixed", 1, 50),
        effort("mixed", 1, 0, "treadmill_run", seconds(900.0)),
        effort("mixed", 1, 20, SQUAT, lb(200.0, 5)),
    ]);
    sources::ingest_samples(&mut b.store, &[watch("a", 1, 45, "running", 4000.0)], &[]).unwrap();
    let progress = b.cardio(28);
    assert_eq!(kind(&progress, "treadmill_run", "duration")["now"], 900.0);
    let done = &progress["workouts"][0];
    assert_eq!((&done["duration"], &done["distance"]), (&json!(900.0), &Value::Null));
    assert_eq!(b.strength(28)["workouts"][0]["sets"], 1);
}

#[test]
fn a_row_after_lifts_keeps_the_pace_and_heart_rate_it_was_logged_with() {
    let mut b = Book::new();
    let row = json!({"distance": {"value": 2000, "unit": "m"}, "duration": {"value": 500, "unit": "s"},
        "heart_rate": {"value": 150, "unit": "/min"}});
    b.log(vec![
        session("upper", 1, 50),
        effort("upper", 1, 0, SQUAT, lb(200.0, 5)),
        effort("upper", 1, 30, "rower", row),
    ]);
    let progress = b.cardio(28);
    let rower = kind(&progress, "rower", "pace");
    assert_eq!((&rower["now"], &rower["heart_rate"]), (&json!(250.0), &json!(150.0)));
}

#[test]
fn a_kind_keeps_its_own_time_beside_another_and_only_times_with_a_distance_have_a_pace() {
    let mut b = Book::new();
    let run = json!({"distance": {"value": 5000, "unit": "m"}, "duration": {"value": 1500, "unit": "s"}});
    b.log(vec![session("run", 3, 30), effort("run", 3, 0, "outdoor_run", run)]);
    b.log(vec![
        session("both", 1, 40),
        effort("both", 1, 0, "outdoor_run", seconds(600.0)),
        effort("both", 1, 20, "rower", seconds(900.0)),
    ]);
    let progress = b.cardio(28);
    assert_eq!(kind(&progress, "rower", "duration")["now"], 900.0);
    let times = &kind(&progress, "outdoor_run", "pace")["times"];
    assert_eq!((times.as_array().unwrap().len(), &times[0]["value"]), (1, &json!(300.0)));
}

#[test]
fn a_time_or_distance_of_nothing_counts_as_none() {
    let mut b = Book::new();
    let nothing = |code: &str, unit: &str| json!({code: {"value": 0, "unit": unit}});
    let mut run = seconds(600.0);
    run["distance"] = json!({"value": 0, "unit": "m"});
    b.log(vec![session("run", 2, 30), effort("run", 2, 0, "outdoor_run", run)]);
    b.log(vec![session("row", 1, 30), effort("row", 1, 0, "rower", nothing("duration", "s"))]);
    sources::ingest_samples(&mut b.store, &[watch("a", 4, 40, "swimming", 0.0)], &[]).unwrap();
    let progress = b.cardio(28);
    let [row, run, swim] = [0, 1, 2].map(|n| &progress["workouts"][n]);
    assert!(run["lacks_distance"].is_string() && row.get("lacks_distance").is_none(), "{progress}");
    assert!(
        run.get("heart_rate").is_none() && run.get("pace").is_none() && swim.get("distance").is_none(),
        "{progress}"
    );
    assert_eq!(kind(&progress, "outdoor_run", "duration")["now"], 600.0);
    let swims = progress["kinds"].as_array().unwrap().iter().find(|k| k["name"] == "swimming").unwrap();
    assert_eq!((&swims["measure"], &swims["now"]), (&json!("duration"), &json!(2400.0)));
}

#[test]
fn a_workout_only_a_source_saw_opens_by_its_own_id_and_one_you_logged_by_its_session() {
    let mut b = Book::new();
    b.log(vec![session("easy", 5, 30), effort("easy", 5, 0, "rower", seconds(1800.0))]);
    b.log(vec![session("empty", 3, 40)]);
    let samples = [watch("a", 1, 40, "swimming", 1500.0), watch("b", 3, 39, "swimming", 1500.0)];
    sources::ingest_samples(&mut b.store, &samples, &[]).unwrap();
    let progress = b.cardio(28);
    let [seen, empty, logged] = [0, 1, 2].map(|n| &progress["workouts"][n]);
    assert_eq!(empty["session_id"], json!(rid("session", "empty")));
    assert_eq!(logged["session_id"], json!(rid("session", "easy")));
    assert_eq!(logged["started_at"], json!(time(5, 0)));
    assert_eq!((&seen["name"], &seen["heart_rate"]), (&json!("swimming"), &json!(148.0)));
    assert_eq!((&seen["session_id"], &seen["started_at"]), (&Value::Null, &json!(time(1, 1))));
    assert!(seen["id"].as_str().is_some_and(|id| !id.is_empty()), "{progress}");
}

#[test]
fn weeks_run_from_monday_and_fill_the_lookback() {
    let mut b = Book::new();
    b.log(vec![session("before", 7, 20), effort("before", 7, 0, "rower", seconds(1200.0))]);
    b.log(vec![session("easy", 6, 30), effort("easy", 6, 0, "rower", seconds(1800.0))]);
    for (days, count) in [(28, 4), (91, 13), (182, 26), (364, 52)] {
        let progress = b.cardio(days);
        let weeks = progress["weeks"].as_array().unwrap();
        assert_eq!(weeks.len(), count);
        assert_eq!(weeks[count - 1], json!({"starts_on": "2026-12-21", "duration": 1800.0, "distance": 0.0}));
        assert_eq!(weeks[count - 2], json!({"starts_on": "2026-12-14", "duration": 1200.0, "distance": 0.0}));
    }
}

#[test]
fn a_sport_with_no_activity_in_the_library_keeps_its_name() {
    let mut b = Book::new();
    sources::ingest_samples(&mut b.store, &[watch("a", 3, 40, "swimming", 1500.0)], &[]).unwrap();
    let progress = b.cardio(28);
    assert_eq!(progress["kinds"][0]["name"], "swimming");
    assert_eq!(progress["kinds"][0]["now"], 1600.0);
}
