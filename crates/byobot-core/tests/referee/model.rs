//! The decided semantics, pinned by hand on the model, with the store checked against it each time.

use byobot_model::{Choice, Source};
use serde_json::{Value, json};

use crate::world::{Intent, World, rid};

const ROW: &str = "x.row";

pub fn at(minute: i64) -> String {
    format!("2026-03-02T10:{minute:02}:00.000Z")
}

pub fn effort(id: &str, reps: i64, start: &str) -> Intent {
    let payload = json!({"activity_id": ROW, "time": {"start": start}, "metrics": {"reps": {"value": reps}}});
    Intent::Log(vec![("effort".into(), rid("effort", id), payload)])
}

pub fn edit(id: &str, reps: i64) -> Intent {
    Intent::Edit("effort".into(), rid("effort", id), json!({"metrics": {"reps": {"value": reps}}}))
}

pub fn erase(id: &str) -> Intent {
    Intent::Erase("effort".into(), rid("effort", id))
}

fn key(kind: &str, id: &str) -> String {
    format!("{kind}/{}", rid(kind, id))
}

fn reps(w: &World, name: &str) -> Option<i64> {
    w.expected(name)["records"].get(key("effort", "e1")).map(|r| r["fields"]["metrics"]["reps"]["value"].as_i64().unwrap())
}

/// A phone that logged an effort and a laptop that has it.
fn pair() -> World {
    let mut w = World::new();
    w.replica("phone");
    w.replica("laptop");
    w.author("phone", effort("e1", 5, &at(0)));
    w.sync("phone", "laptop");
    w
}

fn whoop(id: &str, start: &str, end: &str, updated: &str, distance: Option<f64>) -> Value {
    let mut score = json!({"average_heart_rate": 150, "max_heart_rate": 170, "kilojoule": 2000.0,
        "percent_recorded": 100.0, "strain": 12.0, "zone_durations": {}});
    if let Some(d) = distance {
        score["distance_meter"] = d.into();
    }
    json!({"id": id, "user_id": 1, "created_at": start, "updated_at": updated, "start": start, "end": end,
        "timezone_offset": "+00:00", "sport_name": "running", "score_state": "SCORED", "score": score})
}

#[test]
fn concurrent_edits_conflict_and_converge() {
    let mut w = pair();
    w.author("phone", edit("e1", 6));
    w.author("laptop", edit("e1", 9));
    w.both_ways(&["phone", "laptop"]);
    w.check_all();
    assert_eq!(w.expected("phone"), w.expected("laptop"));
    let versions: Vec<i64> = w.expected("laptop")["conflicts"][key("effort", "e1")]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["metrics"]["reps"]["value"].as_i64().unwrap())
        .collect();
    assert_eq!(versions, [6, 9]);
}

#[test]
fn the_provisional_version_is_the_head_with_the_highest_clock() {
    let mut w = pair();
    w.clock("laptop").skew_ms = -60_000;
    w.author("phone", edit("e1", 6));
    w.author("laptop", edit("e1", 9));
    w.both_ways(&["phone", "laptop"]);
    w.check_all();
    assert_eq!(reps(&w, "laptop"), Some(6));
}

#[test]
fn undo_writes_the_previous_content_back() {
    let mut w = World::new();
    w.replica("phone");
    let created = w.author("phone", effort("e1", 5, &at(0)));
    let edited = w.author("phone", edit("e1", 9));
    let undo = w.author("phone", Intent::Undo(edited));
    assert_eq!(reps(&w, "phone"), Some(5));
    assert_eq!(w.changes[undo].writes[0].reverts.as_deref(), Some(w.changes[edited].writes[0].id.as_str()));
    w.author("phone", Intent::Undo(undo));
    assert_eq!(reps(&w, "phone"), Some(9));
    assert!(w.refuses("phone", Intent::Undo(created)), "the effort changed after it was logged");
    assert_eq!(reps(&w, "phone"), Some(9));
    w.check("phone");
}

#[test]
fn undo_racing_an_edit_is_a_conflict_in_any_order() {
    let mut w = pair();
    let edited = w.author("phone", edit("e1", 6));
    w.both_ways(&["phone", "laptop"]);
    let undo = w.author("laptop", Intent::Undo(edited));
    let other = w.author("phone", edit("e1", 8));
    w.replica("late");
    w.deliver("late", &[undo]); // the undo before its target and before the record exists
    w.deliver("late", &[other]);
    let rest = w.missing("phone", "late");
    w.deliver("late", &rest);
    w.both_ways(&["phone", "laptop"]);
    w.check_all();
    assert_eq!(w.expected("late"), w.expected("laptop"));
    assert_eq!(w.expected("phone"), w.expected("laptop"));
    assert!(w.expected("laptop")["conflicts"].get(key("effort", "e1")).is_some());
}

#[test]
fn resolving_with_a_combined_version_clears_the_conflict_everywhere() {
    let mut w = pair();
    w.author("phone", edit("e1", 6));
    w.author("laptop", edit("e1", 9));
    w.both_ways(&["phone", "laptop"]);
    let combined = json!({"activity_id": ROW, "time": {"start": at(0)}, "metrics": {"reps": {"value": 7}}});
    w.author("laptop", Intent::Resolve("effort".into(), rid("effort", "e1"), Choice::Payload(combined)));
    w.both_ways(&["phone", "laptop"]);
    w.check_all();
    assert_eq!(w.expected("phone")["conflicts"], json!({}));
    assert_eq!(reps(&w, "phone"), Some(7));
}

#[test]
fn erase_wins_and_redacts_later_writes() {
    let mut w = pair();
    let late = w.author("laptop", edit("e1", 9));
    w.author("phone", erase("e1"));
    w.deliver("phone", &[late]);
    w.check("phone");
    let snap = w.expected("phone");
    assert!(snap["records"].get(key("effort", "e1")).is_none());
    assert_eq!(snap["erased"], json!([key("effort", "e1")]));
    assert_eq!(snap["conflicts"], json!({}));
}

#[test]
fn a_second_erase_takes_an_overlay_the_first_had_not_seen() {
    let mut w = World::new();
    w.replica("laptop");
    w.replica("phone");
    let s = Source::new("whoop", "workout", "w1");
    let recorded = whoop("w1", "2026-03-02T10:00:00.000Z", "2026-03-02T11:00:00.000Z", &at(1), Some(5000.0));
    w.ingest("laptop", "whoop", &[("workout", "w1", recorded)], &[]);
    w.sync("laptop", "phone");
    w.author("phone", Intent::Correct(s.clone(), json!({"metrics": {"distance": {"value": 10000, "unit": "m"}}})));
    w.author("laptop", Intent::EraseSource(s.clone()));
    w.both_ways(&["laptop", "phone"]);
    w.check_all();
    let overlay = format!("overlay/correct:{}", s.rid());
    assert!(!w.replicas["laptop"].shadow.gone().contains(&overlay));
    let again = w.author("laptop", Intent::EraseSource(s.clone()));
    let erased: Vec<String> = w.changes[again].writes.iter().map(|x| x.record()).collect();
    assert_eq!(erased, [overlay.clone()]);
    w.sync("laptop", "phone");
    assert!(w.replicas["phone"].shadow.gone().contains(&overlay));
    w.check_all();
    assert!(w.refuses("laptop", Intent::EraseSource(s)));
}

#[test]
fn replanning_keeps_planned_effort_ids_by_position() {
    let mut w = World::new();
    w.replica("phone");
    let p = rid("planned_session", "p1");
    let plan = json!({"scheduled_on": "2026-03-02", "name": "Legs",
        "blocks": [{"id": "b1", "efforts": [{"id": "pe1", "activity_id": "back_squat"}]}]});
    w.author("phone", Intent::Log(vec![("planned_session".into(), p.clone(), plan)]));
    let again = json!({"scheduled_on": "2026-03-02", "name": "Legs",
        "blocks": [{"efforts": [{"activity_id": "back_squat", "metrics": {"reps": {"value": 3}}}]}]});
    w.author("phone", Intent::Replan(p.clone(), again));
    w.check("phone");
    let block = &w.expected("phone")["records"][format!("planned_session/{p}")]["fields"]["blocks"][0];
    assert_eq!(block["id"], "b1");
    assert_eq!(block["efforts"][0]["id"], "pe1");
}

#[test]
fn one_workout_from_three_sources_is_one_occurrence_with_gaps_filled() {
    let mut w = World::new();
    w.replica("phone");
    let session = json!({"time": {"start": "2026-03-02T10:00:00.000Z", "end": "2026-03-02T11:00:00.000Z"}});
    w.author("phone", Intent::Log(vec![("session".into(), rid("session", "s1"), session)]));
    let workout = whoop("w1", "2026-03-02T10:02:00.000Z", "2026-03-02T10:58:00.000Z", &at(59), None);
    w.ingest("phone", "whoop", &[("workout", "w1", workout)], &[]);
    let health = json!({"source": "apple_health", "source_id": "h1", "type": "HKWorkoutTypeIdentifier",
        "start": "2026-03-02T10:01:00.000Z", "end": "2026-03-02T10:59:00.000Z", "value": "running",
        "raw": {"distance_m": 9000, "heart_rate_avg_bpm": 148}});
    w.ingest("phone", "apple_health", &[("workout", "h1", health)], &[]);
    w.check("phone");
    let o = &w.expected("phone")["workouts"][0];
    assert!(o["start"].as_str().unwrap().starts_with("2026-03-02T10:00:00"));
    assert_eq!(o["metrics"], json!({"duration_s": "3360", "distance_m": "9000", "heart_rate": "150"}));
    assert_eq!(o["provenance"], json!({"duration_s": "whoop", "distance_m": "apple_health", "heart_rate": "whoop"}));
}

#[test]
fn a_correction_survives_a_rescore() {
    let mut w = World::new();
    w.replica("phone");
    let s = Source::new("whoop", "workout", "w1");
    let first = whoop("w1", "2026-03-02T10:00:00.000Z", "2026-03-02T11:00:00.000Z", &at(1), Some(5000.0));
    w.ingest("phone", "whoop", &[("workout", "w1", first.clone())], &[]);
    w.author("phone", Intent::Correct(s, json!({"metrics": {"distance": {"value": 10000, "unit": "m"}}})));
    let mut rescored = first;
    rescored["updated_at"] = at(9).into();
    rescored["score"]["strain"] = 14.0.into();
    w.ingest("phone", "whoop", &[("workout", "w1", rescored)], &[]);
    w.check("phone");
    let o = &w.expected("phone")["workouts"][0];
    assert_eq!(o["metrics"]["distance_m"], "10000");
    assert_eq!(o["provenance"]["distance_m"], "you");
}

#[test]
fn local_dates_come_from_the_written_offset() {
    let mut w = World::new();
    w.replica("phone");
    w.author("phone", effort("e1", 5, "2026-03-02T23:30:00.000-05:00"));
    w.check("phone");
    assert_eq!(w.expected("phone")["derived"][key("effort", "e1")]["local_date"], "2026-03-02");
}

#[test]
fn an_erased_id_cannot_be_logged_again() {
    let mut w = World::new();
    w.replica("laptop");
    w.author("laptop", effort("e1", 5, &at(0)));
    w.author("laptop", erase("e1"));
    assert!(w.refuses("laptop", effort("e1", 1, &at(2))));
}

#[test]
fn a_replica_holding_the_relog_but_not_the_erase_matches_the_model() {
    let mut w = World::new();
    w.replica("laptop");
    w.replica("phone");
    w.author("laptop", effort("e1", 5, &at(0)));
    w.sync("laptop", "phone");
    w.author("laptop", erase("e1"));
    let relog = w.author("laptop", effort("e1", 1, &at(2)));
    w.deliver("phone", &[relog]); // the erase is still on its way
    w.check("phone");
}

#[test]
fn undoing_a_refused_change_is_refused() {
    let mut w = World::new();
    w.replica("laptop");
    w.author("laptop", effort("e1", 5, &at(0)));
    w.author("laptop", erase("e1"));
    let relog = w.author("laptop", effort("e1", 1, &at(2)));
    assert!(w.refuses("laptop", Intent::Undo(relog)));
}
