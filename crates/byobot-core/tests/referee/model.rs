//! The decided semantics, pinned by hand on the model, with the store checked against it each time.

use std::collections::{BTreeMap, BTreeSet};

use byobot_model::{Choice, Source};
use proptest::prelude::*;
use serde_json::{Value, json};

use crate::scenarios::{ROW, at, edit, effort, erase, health_workout, key, reps, whoop_workout};
use crate::world::{Intent, World, ms, rid};

/// A phone that logged an effort and a laptop that has it.
fn pair() -> World {
    let mut w = World::new();
    w.replica("phone");
    w.replica("laptop");
    w.author("phone", effort("e1", 5, &at(0)));
    w.sync("phone", "laptop");
    w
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
    assert_eq!(reps(&w, "laptop", "e1"), Some(6));
}

#[test]
fn undo_writes_the_previous_content_back() {
    let mut w = World::new();
    w.replica("phone");
    let created = w.author("phone", effort("e1", 5, &at(0)));
    let edited = w.author("phone", edit("e1", 9));
    let undo = w.author("phone", Intent::Undo(edited));
    assert_eq!(reps(&w, "phone", "e1"), Some(5));
    assert_eq!(w.changes[undo].writes[0].reverts.as_deref(), Some(w.changes[edited].writes[0].id.as_str()));
    w.author("phone", Intent::Undo(undo));
    assert_eq!(reps(&w, "phone", "e1"), Some(9));
    assert!(w.refuses("phone", Intent::Undo(created)), "the effort changed after it was logged");
    assert_eq!(reps(&w, "phone", "e1"), Some(9));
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
    assert_eq!(reps(&w, "phone", "e1"), Some(7));
}

#[test]
fn erase_wins_and_blanks_later_writes() {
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
    let recorded =
        whoop_workout("w1", "2026-03-02T10:00:00.000Z", "2026-03-02T11:00:00.000Z", &at(1), 12.0, Some(5000.0));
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
    assert_eq!(erased, std::slice::from_ref(&overlay));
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
    let plan = json!({"time": {"start": "2026-03-02T00:00:00.000Z", "end": "2026-03-03T00:00:00.000Z"}, "name": "Legs",
        "blocks": [{"id": "b1", "efforts": [{"id": "pe1", "activity_id": "barbell_back_squat"}]}]});
    w.author("phone", Intent::Log(vec![("planned_session".into(), p.clone(), plan)]));
    let again = json!({"time": {"start": "2026-03-02T00:00:00.000Z", "end": "2026-03-03T00:00:00.000Z"}, "name": "Legs",
        "blocks": [{"efforts": [{"activity_id": "barbell_back_squat", "metrics": {"reps": {"value": 3}}}]}]});
    w.author("phone", Intent::Replan(p.clone(), again));
    w.check("phone");
    let block = &w.expected("phone")["records"][format!("planned_session/{p}")]["fields"]["blocks"][0];
    assert_eq!(block["id"], "b1");
    assert_eq!(block["efforts"][0]["id"], "pe1");
}

#[test]
fn one_workout_from_three_sources_is_one_workout_with_gaps_filled() {
    let mut w = World::new();
    w.replica("phone");
    let session = json!({"time": {"start": "2026-03-02T10:00:00.000Z", "end": "2026-03-02T11:00:00.000Z"}});
    w.author("phone", Intent::Log(vec![("session".into(), rid("session", "s1"), session)]));
    let workout = whoop_workout("w1", "2026-03-02T10:02:00.000Z", "2026-03-02T10:58:00.000Z", &at(59), 12.0, None);
    w.ingest("phone", "whoop", &[("workout", "w1", workout)], &[]);
    let health = health_workout("h1", "2026-03-02T10:01:00.000Z", "2026-03-02T10:59:00.000Z", 9000.0);
    w.ingest("phone", "apple_health", &[("workout", "h1", health)], &[]);
    w.check("phone");
    let o = &w.expected("phone")["workouts"][0];
    assert!(o["start"].as_str().unwrap().starts_with("2026-03-02T10:00:00"));
    assert_eq!(o["metrics"], json!({"duration_s": "3360", "distance_m": "9000", "heart_rate": "150"}));
    assert_eq!(o["provenance"], json!({"duration_s": "whoop", "distance_m": "apple_health", "heart_rate": "whoop"}));
}

#[test]
fn source_priority_picks_each_value_by_its_code_order() {
    let mut w = World::new();
    w.replica("phone");
    let workout =
        whoop_workout("w1", "2026-03-02T10:02:00.000Z", "2026-03-02T10:58:00.000Z", &at(59), 12.0, Some(8000.0));
    w.ingest("phone", "whoop", &[("workout", "w1", workout)], &[]);
    let health = health_workout("h1", "2026-03-02T10:01:00.000Z", "2026-03-02T10:59:00.000Z", 9000.0);
    w.ingest("phone", "apple_health", &[("workout", "h1", health)], &[]);
    let order = json!({"value": {"default": ["whoop"], "codes": {"distance": ["apple_health"]}}});
    w.author("phone", Intent::Log(vec![("setting".into(), "source_priority".into(), order)]));
    w.check("phone");
    let o = &w.expected("phone")["workouts"][0];
    assert_eq!(o["metrics"], json!({"duration_s": "3360", "distance_m": "9000", "heart_rate": "150"}));
    assert_eq!(o["provenance"], json!({"duration_s": "whoop", "distance_m": "apple_health", "heart_rate": "whoop"}));
}

#[test]
fn a_correction_survives_a_rescore() {
    let mut w = World::new();
    w.replica("phone");
    let s = Source::new("whoop", "workout", "w1");
    let first = whoop_workout("w1", "2026-03-02T10:00:00.000Z", "2026-03-02T11:00:00.000Z", &at(1), 12.0, Some(5000.0));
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
fn corrections_made_apart_conflict_and_an_exclusion_leaves_the_workout_out() {
    let mut w = World::new();
    w.replica("phone");
    w.replica("laptop");
    let s = Source::new("whoop", "workout", "w1");
    let workout = whoop_workout("w1", &at(0), &at(50), &at(59), 12.0, Some(5000.0));
    w.ingest("phone", "whoop", &[("workout", "w1", workout)], &[]);
    w.sync("phone", "laptop");
    let distance = |m: i64| json!({"metrics": {"distance": {"value": m, "unit": "m"}}});
    w.author("phone", Intent::Correct(s.clone(), distance(6000)));
    w.author("laptop", Intent::Correct(s.clone(), distance(7000)));
    w.both_ways(&["phone", "laptop"]);
    w.author("phone", Intent::Correct(s.clone(), distance(8000)));
    w.both_ways(&["phone", "laptop"]);
    w.check_all();
    assert_eq!(w.expected("laptop")["overlay_conflicts"], 1, "a correction names only the version it read");
    w.author("laptop", Intent::Exclude(s));
    w.both_ways(&["phone", "laptop"]);
    w.check_all();
    assert_eq!(w.expected("phone")["workouts"], json!([]));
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
fn a_clock_from_2200_on_writes_nothing_and_one_just_under_is_taken() {
    let mut w = pair();
    let ceiling = ms("2200-01-01T00:00:00Z");
    w.clock("phone").skew_ms = ceiling - w.now_ms;
    assert!(w.refuses("phone", edit("e1", 6)));
    let workout = whoop_workout("w1", &at(0), &at(50), &at(59), 12.0, None);
    let import = w.ingest("phone", "whoop", &[("workout", "w1", workout)], &[]);
    assert!(w.changes[import].refused);
    w.clock("laptop").skew_ms = ceiling - 3_600_000 - w.now_ms;
    w.author("laptop", edit("e1", 7));
    w.both_ways(&["phone", "laptop"]);
    w.check_all();
    assert_eq!(reps(&w, "phone", "e1"), Some(7));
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
    let mut w = pair();
    w.replica("tablet");
    let erased = w.author("laptop", erase("e1"));
    let relog = w.author("tablet", effort("e1", 1, &at(2)));
    assert!(!w.changes[relog].refused, "the tablet never held e1");
    w.deliver("phone", &[relog]); // the erase is still on its way
    w.check("phone");
    assert!(w.expected("phone")["conflicts"].get(key("effort", "e1")).is_some());
    w.deliver("phone", &[erased]);
    w.check("phone");
    assert_eq!(w.expected("phone")["erased"], json!([key("effort", "e1")]));
}

const PLANNED: [&str; 3] = ["barbell_back_squat", "ab_wheel_rollout", "assisted_dip"];

/// A planned session of blocks of (activity, given id) efforts.
fn planned(blocks: &[Vec<(usize, Option<String>)>]) -> Value {
    let blocks: Vec<Value> = blocks
        .iter()
        .map(|efforts| {
            let efforts: Vec<Value> = efforts
                .iter()
                .map(|(a, id)| {
                    let mut e = json!({"activity_id": PLANNED[*a]});
                    if let Some(id) = id {
                        e["id"] = id.as_str().into();
                    }
                    e
                })
                .collect();
            json!({"efforts": efforts})
        })
        .collect();
    json!({"time": {"start": "2026-03-04T00:00:00.000Z", "end": "2026-03-05T00:00:00.000Z"}, "name": "Legs", "blocks": blocks})
}

/// Each planned effort's (activity, id) by its (block, effort) place.
type Placed = BTreeMap<(usize, usize), (String, String)>;

/// The planned efforts, and every part's id in order.
fn placed(fields: &Value) -> (Placed, Vec<String>) {
    let (mut efforts, mut ids) = (BTreeMap::new(), vec![]);
    for (bi, b) in fields["blocks"].as_array().unwrap().iter().enumerate() {
        ids.push(b["id"].as_str().unwrap().to_string());
        for (ei, e) in b["efforts"].as_array().unwrap().iter().enumerate() {
            let (activity, id) = (e["activity_id"].as_str().unwrap(), e["id"].as_str().unwrap());
            efforts.insert((bi, ei), (activity.to_string(), id.to_string()));
            ids.push(id.to_string());
        }
    }
    (efforts, ids)
}

/// Replan `p1` on the phone, as the store and the model, and read the store's version.
fn replan(w: &mut World, payload: Value) -> Value {
    let p = rid("planned_session", "p1");
    assert!(!w.refuses("phone", Intent::Replan(p.clone(), payload)));
    w.check("phone");
    w.snapshot("phone")["records"][format!("planned_session/{p}")]["fields"].clone()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(crate::scenarios::cases(64)))]

    #[test]
    fn replanned_parts_keep_their_ids(
        before in prop::collection::vec(prop::collection::vec(0..3usize, 1..4), 1..4),
        after in prop::collection::vec(prop::collection::vec((0..3usize, prop::option::weighted(0.3, 0..9usize)), 1..4), 1..4),
    ) {
        let mut w = World::new();
        w.replica("phone");
        let p = rid("planned_session", "p1");
        let first: Vec<Vec<(usize, Option<String>)>> =
            before.iter().map(|b| b.iter().map(|a| (*a, None)).collect()).collect();
        w.author("phone", Intent::Log(vec![("planned_session".into(), p, planned(&first))]));
        let (old, _) = placed(&w.snapshot("phone")["records"][key("planned_session", "p1")]["fields"]);
        let pool: Vec<String> = old.values().map(|(_, id)| id.clone()).chain((0..3).map(|i| format!("pe{i}"))).collect();
        let mut given = BTreeSet::new();
        let after: Vec<Vec<(usize, Option<String>)>> = after
            .iter()
            .map(|b| {
                let mut pick = |g: usize| Some(pool[g % pool.len()].clone()).filter(|id| given.insert(id.clone()));
                b.iter().map(|(a, g)| (*a, g.and_then(&mut pick))).collect()
            })
            .collect();
        let fields = replan(&mut w, planned(&after));
        let (new, ids) = placed(&fields);
        prop_assert_eq!(ids.iter().collect::<BTreeSet<_>>().len(), ids.len(), "part ids are unique: {:?}", ids);
        for (bi, efforts) in after.iter().enumerate() {
            for (ei, (activity, id)) in efforts.iter().enumerate() {
                let got = &new[&(bi, ei)].1;
                match (id, old.get(&(bi, ei))) {
                    (Some(id), _) => prop_assert_eq!(got, id, "a given id stays"),
                    (None, Some((was, kept))) if was == PLANNED[*activity] && !given.contains(kept) => {
                        prop_assert_eq!(got, kept, "the same activity in the same place keeps its id")
                    }
                    _ => {}
                }
            }
        }
        let mut unchanged = fields.clone();
        for b in unchanged["blocks"].as_array_mut().unwrap() {
            b.as_object_mut().unwrap().remove("id");
            for e in b["efforts"].as_array_mut().unwrap() {
                e.as_object_mut().unwrap().remove("id");
            }
        }
        prop_assert_eq!(placed(&replan(&mut w, unchanged)).1, ids, "an unchanged replan keeps every id");
    }
}
