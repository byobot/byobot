//! S7 to S10: sources revising and deleting, one workout from several sources, ids colliding, replanning.

use serde_json::{Value, json};

use crate::scenarios::{health_workout, session, weight, whoop_sleep, whoop_workout};
use crate::world::{AGENT, Intent, World, rid};

fn t(hhmm: &str) -> String {
    format!("2026-03-02T{hhmm}:00.000Z")
}

const SLEEP_ID: &str = "8f3c2a10-0000-4000-8000-000000000001";
const WID: &str = "9a1b0000-0000-4000-8000-000000000002";

fn sleep(updated: &str, performance: i64) -> Value {
    whoop_sleep(SLEEP_ID, 1001, &t("00:00"), &t("07:30"), updated, performance)
}

fn whoop(w: &mut World, name: &str, id: &str, start: &str, end: &str, distance: Option<f64>) {
    let raw = whoop_workout(id, &t(start), &t(end), &t("11:05"), 12.0, distance);
    w.ingest(name, "whoop", &[("workout", id, raw)], &[]);
}

fn weigh(w: &mut World, kg: f64, modified: &str) {
    w.ingest(
        "phone",
        "apple_health",
        &[("quantity_sample", "w-1", weight("w-1", &t("07:00"), kg, Some(&t(modified))))],
        &[],
    );
}

fn values(w: &World, name: &str, source: &str, id: &str, path: &[&str]) -> Vec<Value> {
    w.source_history(name, source, id).iter().map(|h| path.iter().fold(h, |v, k| &v[*k]).clone()).collect()
}

fn workouts(w: &World, name: &str) -> Vec<Value> {
    w.check(name);
    w.expected(name)["workouts"].as_array().unwrap().clone()
}

fn correct(id: &str, metres: f64) -> Intent {
    Intent::Correct(
        byobot_model::Source::new("whoop", "workout", id),
        json!({"metrics": {"distance": {"value": metres, "unit": "m"}}}),
    )
}

#[test]
fn the_last_start_compares_instants_not_text() {
    let mut w = World::new();
    w.replica("laptop");
    assert_eq!(byobot_core::sources::last_start(w.store("laptop"), "whoop").unwrap(), None);
    let early = whoop_workout(WID, "2026-03-02T09:00:00.000-05:00", &t("15:00"), &t("15:05"), 12.0, None);
    let late = whoop_workout("w2", "2026-03-02T13:00:00.000+02:00", &t("12:00"), &t("12:05"), 12.0, None);
    w.ingest("laptop", "whoop", &[("workout", WID, early), ("workout", "w2", late)], &[]);
    let last = byobot_core::sources::last_start(w.store("laptop"), "whoop").unwrap().unwrap();
    assert_eq!(last.stamp().unwrap(), t("14:00"));
    assert_eq!(byobot_core::sources::last_start(w.store("laptop"), "apple_health").unwrap(), None);
}

// S7: a source revises or deletes what it sent.

#[test]
fn a_rescored_night_keeps_both_revisions() {
    let mut w = World::new();
    w.replica("laptop");
    w.ingest("laptop", "whoop", &[("sleep", SLEEP_ID, sleep(&t("08:00"), 80))], &[]);
    w.tick(3 * 86_400);
    w.ingest("laptop", "whoop", &[("sleep", SLEEP_ID, sleep("2026-03-05T08:00:00.000Z", 64))], &[]);
    let shown = values(&w, "laptop", "whoop", SLEEP_ID, &["score", "sleep_performance_percentage"]);
    assert_eq!(shown, [json!(80), json!(64)]);
    w.check("laptop");
}

#[test]
fn a_corrected_weight_keeps_both_readings() {
    let mut w = World::new();
    w.replica("phone");
    weigh(&mut w, 80.4, "07:00");
    weigh(&mut w, 80.1, "09:00");
    assert_eq!(values(&w, "phone", "apple_health", "w-1", &["value"]), [json!(80.4), json!(80.1)]);
    w.check("phone");
}

#[test]
fn an_older_revision_arriving_later_stays_older() {
    let mut w = World::new();
    w.replica("phone");
    weigh(&mut w, 80.1, "09:00");
    weigh(&mut w, 80.4, "07:00");
    assert_eq!(values(&w, "phone", "apple_health", "w-1", &["value"]), [json!(80.4), json!(80.1)]);
    w.check("phone");
}

#[test]
fn resending_identical_data_changes_nothing() {
    let mut w = World::new();
    w.replica("laptop");
    let id = "9a1b0000-0000-4000-8000-000000000001";
    let batch = [
        ("sleep", SLEEP_ID, sleep(&t("08:00"), 80)),
        ("workout", id, whoop_workout(id, &t("10:00"), &t("10:50"), &t("11:00"), 12.0, None)),
    ];
    w.ingest("laptop", "whoop", &batch, &[]);
    let before = (w.log_digest("laptop"), w.tables("laptop"));
    let again = w.ingest("laptop", "whoop", &batch, &[]);
    assert!(w.changes[again].events.is_empty() && w.changes[again].writes.is_empty());
    assert_eq!((w.log_digest("laptop"), w.tables("laptop")), before);
    w.check("laptop");
}

#[test]
fn the_same_data_with_only_a_newer_revision_time_changes_nothing() {
    let mut w = World::new();
    w.replica("laptop");
    w.ingest("laptop", "whoop", &[("sleep", SLEEP_ID, sleep(&t("08:00"), 80))], &[]);
    let again = w.ingest("laptop", "whoop", &[("sleep", SLEEP_ID, sleep(&t("09:00"), 80))], &[]);
    assert!(w.changes[again].events.is_empty());
    assert_eq!(values(&w, "laptop", "whoop", SLEEP_ID, &["updated_at"]), [json!(t("08:00"))]);
}

#[test]
fn a_workout_deleted_at_the_source_leaves_the_reads() {
    let mut w = World::new();
    w.replica("phone");
    w.ingest(
        "phone",
        "apple_health",
        &[("workout", "h1", health_workout("h1", &t("10:00"), &t("10:45"), 7000.0))],
        &[],
    );
    w.ingest("phone", "apple_health", &[], &[("workout", "h1")]);
    assert_eq!(workouts(&w, "phone"), Vec::<Value>::new());
}

#[test]
fn a_revision_made_after_a_deletion_that_came_first_shows() {
    let mut w = World::new();
    w.replica("phone");
    w.ingest("phone", "apple_health", &[], &[("quantity_sample", "w-1")]);
    weigh(&mut w, 80.4, "07:00");
    assert!(w.source_history("phone", "apple_health", "w-1").is_empty());
    w.tick(3600);
    weigh(&mut w, 80.1, "09:30");
    assert_eq!(values(&w, "phone", "apple_health", "w-1", &["value"]), [json!(80.1)]);
    w.check("phone");
}

#[test]
fn health_samples_touch_no_other_sources_records() {
    let mut w = World::new();
    w.replica("laptop");
    whoop(&mut w, "laptop", WID, "10:00", "11:00", None);
    let forged = json!({"source": "whoop", "source_id": "w9", "type": "HKWorkoutTypeIdentifier", "start": t("10:00")});
    let gone = json!({"source": "whoop", "source_id": WID, "type": "HKWorkoutTypeIdentifier"});
    for (samples, deleted) in [(vec![forged], vec![]), (vec![], vec![gone])] {
        let refused = byobot_core::sources::ingest_samples(w.store("laptop"), &samples, &deleted);
        assert!(matches!(refused, Err(byobot_core::error::Error::Invalid(_))), "{refused:?}");
    }
    assert_eq!(workouts(&w, "laptop").len(), 1);
}

// S8: the same workout from WHOOP, Apple Health and manual logging.

fn arrive(w: &mut World, step: &str) {
    match step {
        "log" => {
            w.author("phone", session("s1", &t("10:00"), &t("11:00")));
            w.sync("phone", "laptop");
        }
        "whoop" => whoop(w, "laptop", WID, "10:02", "10:58", None),
        _ => {
            _ = w.ingest(
                "laptop",
                "apple_health",
                &[("workout", "h1", health_workout("h1", &t("10:01"), &t("10:59"), 9000.0))],
                &[],
            )
        }
    }
}

const ORDERS: [[&str; 3]; 6] = [
    ["log", "whoop", "apple_health"],
    ["log", "apple_health", "whoop"],
    ["whoop", "log", "apple_health"],
    ["whoop", "apple_health", "log"],
    ["apple_health", "log", "whoop"],
    ["apple_health", "whoop", "log"],
];

#[test]
fn one_workout_from_three_sources_is_one_workout_whatever_the_order() {
    let mut digests = std::collections::BTreeSet::new();
    for order in ORDERS {
        let mut w = World::new();
        w.replica("phone");
        w.replica("laptop");
        for step in order {
            arrive(&mut w, step);
            w.tick(600);
        }
        w.both_ways(&["phone", "laptop"]);
        let all = workouts(&w, "laptop");
        assert_eq!(all.len(), 1, "{order:?}");
        assert_eq!(all[0]["metrics"]["distance_m"], "9000", "{order:?}");
        w.check("phone");
        digests.insert(w.log_digest("laptop"));
    }
    assert_eq!(digests.len(), 1, "the log depends on the order connectors ran in");
}

#[test]
fn back_to_back_runs_overlapping_a_minute_stay_two() {
    for second in ["whoop", "apple_health"] {
        let mut w = World::new();
        w.replica("laptop");
        whoop(&mut w, "laptop", "9a1b0000-0000-4000-8000-000000000003", "10:00", "10:31", None);
        if second == "whoop" {
            whoop(&mut w, "laptop", "9a1b0000-0000-4000-8000-000000000004", "10:30", "11:00", None);
        } else {
            w.ingest(
                "laptop",
                "apple_health",
                &[("workout", "h2", health_workout("h2", &t("10:30"), &t("11:00"), 5000.0))],
                &[],
            );
        }
        assert_eq!(workouts(&w, "laptop").len(), 2, "{second}");
    }
}

#[test]
fn a_correction_shows_before_any_rescore() {
    let mut w = World::new();
    w.replica("laptop");
    whoop(&mut w, "laptop", WID, "10:00", "11:00", Some(5000.0));
    w.author("laptop", correct(WID, 10000.0));
    assert_eq!(workouts(&w, "laptop")[0]["metrics"]["distance_m"], "10000");
}

#[test]
fn two_of_your_own_overlapping_sessions_stay_two() {
    let mut w = World::new();
    w.replica("phone");
    w.author("phone", session("s1", &t("10:00"), &t("11:00")));
    w.author("phone", session("s2", &t("10:15"), &t("10:45")));
    assert_eq!(workouts(&w, "phone").len(), 2);
}

#[test]
fn a_workout_between_two_of_your_sessions_joins_the_one_it_shares_most_time_with() {
    for (start, end, home) in [("10:35", "11:25", "10:30"), ("10:05", "10:55", "10:00"), ("10:30", "11:00", "10:00")] {
        let mut w = World::new();
        w.replica("laptop");
        w.author("laptop", session("a", &t("10:00"), &t("11:00")));
        w.author("laptop", session("b", &t("10:30"), &t("11:30")));
        whoop(&mut w, "laptop", WID, start, end, Some(8000.0));
        let all = workouts(&w, "laptop");
        let found: Vec<_> = all.iter().filter(|o| o["metrics"]["distance_m"] == "8000").collect();
        assert_eq!(found.len(), 1, "{start}");
        assert!(found[0]["start"].as_str().unwrap().contains(home), "{start}: {all:?}");
    }
}

#[test]
fn an_import_after_undoing_your_session_still_counts_once() {
    let mut w = World::new();
    w.replica("laptop");
    let logged = w.author("laptop", session("s1", &t("10:00"), &t("11:00")));
    w.author("laptop", Intent::Undo(logged));
    whoop(&mut w, "laptop", WID, "10:02", "10:58", None);
    assert_eq!(workouts(&w, "laptop").len(), 1);
}

#[test]
fn a_session_without_an_end_joins_the_workout_around_it() {
    let mut w = World::new();
    w.replica("laptop");
    let open = json!({"name": "run", "time": {"start": t("10:00")}});
    w.author("laptop", Intent::Log(vec![("session".into(), rid("session", "s1"), open)]));
    whoop(&mut w, "laptop", WID, "09:58", "11:00", None);
    assert_eq!(workouts(&w, "laptop").len(), 1);
}

// S9: ids colliding.

fn activity(id: &str, name: &str) -> Intent {
    Intent::Log(vec![("activity".into(), id.into(), json!({"name": name}))])
}

#[test]
fn an_agent_reusing_an_id_is_refused() {
    let mut w = World::new();
    w.replica("laptop");
    w.author("laptop", crate::scenarios::effort("e1", 5, &t("10:00")));
    let again = w.author_as("laptop", crate::scenarios::effort("e1", 12, &t("10:00")), AGENT);
    assert!(w.changes[again].refused);
    w.check("laptop");
}

#[test]
fn two_devices_defining_one_activity_apart_conflict() {
    let mut w = World::new();
    w.replica("phone");
    w.replica("laptop");
    w.author("phone", activity("x.row", "Row"));
    w.author("laptop", activity("x.row", "Rowing machine"));
    w.both_ways(&["phone", "laptop"]);
    let shown: Vec<String> = w.expected("laptop")["conflicts"].as_object().unwrap().keys().cloned().collect();
    assert_eq!(shown, ["activity/x.row"]);
    w.check_all();
}

#[test]
fn two_devices_importing_the_same_data_write_it_once() {
    let mut w = World::new();
    w.replica("phone");
    w.replica("laptop");
    whoop(&mut w, "phone", WID, "10:00", "11:00", None);
    whoop(&mut w, "laptop", WID, "10:00", "11:00", None);
    assert!(w.sync("phone", "laptop").iter().all(|o| *o == "duplicate"));
    assert_eq!(w.log_digest("phone"), w.log_digest("laptop"));
    w.check_all();
}

// S10: replanning keeps logged sets linked.

fn plan(blocks: Value) -> Value {
    json!({"time": {"start": "2026-03-02T00:00:00.000Z", "end": "2026-03-03T00:00:00.000Z"}, "name": "Legs", "blocks": blocks})
}

fn planned(w: &mut World, extra: &[&str]) -> String {
    for a in ["x.barbell_back_squat", "x.lunge"].iter().chain(extra) {
        w.author("phone", activity(a, a));
    }
    let p = rid("planned_session", "ps1");
    let blocks = json!([
        {"id": "b0", "rounds": 3, "efforts": [{"id": "pe0", "activity_id": "x.barbell_back_squat"}]},
        {"id": "b1", "rounds": 3, "efforts": [{"id": "pe1", "activity_id": "x.lunge"}]}]);
    w.author_as("phone", Intent::Log(vec![("planned_session".into(), p.clone(), plan(blocks))]), AGENT);
    p
}

fn replan(w: &mut World, p: &str, order: &[&str]) -> Vec<String> {
    let blocks: Vec<Value> = order.iter().map(|a| json!({"rounds": 3, "efforts": [{"activity_id": a}]})).collect();
    w.author_as("phone", Intent::Replan(p.into(), plan(blocks.into())), AGENT);
    w.check("phone");
    let fields = &w.expected("phone")["records"][format!("planned_session/{p}")]["fields"];
    fields["blocks"].as_array().unwrap().iter().map(|b| b["efforts"][0]["id"].as_str().unwrap().to_string()).collect()
}

#[test]
fn replanning_without_ids_keeps_logged_sets_linked() {
    let mut w = World::new();
    w.replica("phone");
    let p = planned(&mut w, &[]);
    let ids = replan(&mut w, &p, &["x.barbell_back_squat", "x.lunge"]);
    assert_eq!(ids, ["pe0", "pe1"]);
}

#[test]
fn a_swapped_exercise_gets_a_new_planned_effort() {
    let mut w = World::new();
    w.replica("phone");
    let p = planned(&mut w, &[]);
    let ids = replan(&mut w, &p, &["x.lunge", "x.lunge"]);
    assert!(ids[0] != "pe0" && ids[1] == "pe1" && ids[0] != ids[1], "{ids:?}");
}

#[test]
fn a_reordered_or_inserted_exercise_keeps_its_logged_sets() {
    let mut w = World::new();
    w.replica("phone");
    let p = planned(&mut w, &["x.plank"]);
    let ids = replan(&mut w, &p, &["x.plank", "x.lunge", "x.barbell_back_squat"]);
    assert_eq!(ids[1..], ["pe1", "pe0"]);
    assert!(!ids[1..].contains(&ids[0]));
}
