//! The workout in progress: what `workout now` shows and how `workout swap`, `workout change` and `workout move`
//! change it.

use byobot_core::error::Error;
use byobot_core::store::Store;
use byobot_core::table::command_named;
use serde_json::{Value, json};

use crate::world::{Scratch, at};

const PLAN: &str = "01a2147e-0000-7000-8000-0000000000a1";
const SESSION: &str = "01a2147e-0000-7000-8000-0000000000a2";
const NOW: i64 = 1_779_548_400_000_000;

struct Gym {
    store: Store,
    _dir: Scratch,
}

fn me() -> Value {
    json!({"kind": "human", "id": "me"})
}

fn coach() -> Value {
    json!({"kind": "agent", "id": "Example coach"})
}

impl Gym {
    fn new() -> Gym {
        let squat = json!({"id": "squat", "rounds": 3, "efforts": [{"id": "squat_1",
            "activity_id": "barbell_back_squat", "metrics": {"reps": {"value": 5}, "load": {"value": 100, "unit": "kg"}}}]});
        let superset = json!({"id": "superset", "rounds": 3, "efforts": [
            {"id": "press", "activity_id": "barbell_bench_press", "metrics": {"reps": {"value": 8}}},
            {"id": "row", "activity_id": "barbell_bent_over_row", "metrics": {"reps": {"value": 8}}}]});
        Gym::planned(json!([squat, superset]))
    }

    /// Six 400 m repeats at a pace and heart rate range, with 90 s rest after each.
    fn intervals() -> Gym {
        let run = json!({"id": "repeat", "activity_id": "x.run", "metrics": {"distance": {"value": 400, "unit": "m"},
            "pace": {"value": 240, "unit": "s/km"}, "heart_rate": {"min": 160, "max": 175, "unit": "/min"}}});
        Gym::planned(json!([{"id": "repeats", "rounds": 6, "metrics": {"rest": {"value": 90, "unit": "s"}},
            "efforts": [run]}]))
    }

    fn planned(blocks: Value) -> Gym {
        let dir = Scratch::new();
        let mut gym = Gym { store: dir.open("a", at(NOW, -300)), _dir: dir };
        gym.run(&me(), "log", json!({"kind": "activity", "id": "x.run", "payload": {"name": "Run"}}));
        let plan = json!({"time": {"start": "2026-05-23T00:00:00-05:00", "end": "2026-05-24T00:00:00-05:00"},
            "name": "Lower and upper", "blocks": blocks});
        gym.run(&me(), "log", json!({"kind": "planned_session", "id": PLAN, "payload": plan}));
        gym
    }

    fn start(&mut self) {
        let session = json!({"time": {"start": "2026-05-23T10:00:00-05:00"}, "status": "in_progress",
            "links": {"answers": {"kind": "planned_session", "id": PLAN}}});
        self.run(&me(), "log", json!({"kind": "session", "id": SESSION, "payload": session}));
    }

    fn set(&mut self, activity: &str, part: &str) {
        let effort = json!({"activity_id": activity, "time": {"start": "2026-05-23T10:05:00-05:00"},
            "metrics": {"reps": {"value": 5}}, "links": {"part_of": {"kind": "session", "id": SESSION},
            "answers": {"kind": "planned_session", "id": PLAN, "part": part}}});
        self.run(&me(), "log", json!({"kind": "effort", "payload": effort}));
    }

    fn try_run(&mut self, actor: &Value, name: &str, args: Value) -> Result<Value, Error> {
        command_named(name).unwrap().run(&mut self.store, actor, args.as_object().unwrap().clone())
    }

    fn run(&mut self, actor: &Value, name: &str, args: Value) -> Value {
        self.try_run(actor, name, args).unwrap()
    }

    fn now(&mut self) -> Value {
        self.run(&me(), "workout now", json!({}))
    }

    fn refused(&mut self, name: &str, args: Value) -> String {
        match self.try_run(&me(), name, args) {
            Err(Error::Invalid(m) | Error::NotFound(m)) => m,
            Err(Error::Hinted(m, d)) => format!("{m} {d}"),
            other => panic!("{name} wasn't refused: {other:?}"),
        }
    }
}

fn effort<'a>(now: &'a Value, id: &str) -> &'a Value {
    let blocks = now["planned_session"]["blocks"].as_array().unwrap();
    blocks.iter().flat_map(|b| b["efforts"].as_array().unwrap()).find(|e| e["id"] == id).unwrap()
}

fn block<'a>(now: &'a Value, id: &str) -> &'a Value {
    now["planned_session"]["blocks"].as_array().unwrap().iter().find(|b| b["id"] == id).unwrap()
}

fn order(now: &Value) -> Vec<Vec<String>> {
    let blocks = now["planned_session"]["blocks"].as_array().unwrap();
    blocks
        .iter()
        .map(|b| b["efforts"].as_array().unwrap().iter().map(|e| e["id"].as_str().unwrap().to_string()).collect())
        .collect()
}

#[test]
fn a_workout_comes_with_the_goal_and_notes_of_its_plan() {
    let mut gym = Gym::new();
    let id = "01a2147e-0000-7000-8000-0000000000a3";
    let plan = json!({"name": "Winter", "notes": "No deep knee bends."});
    gym.run(&me(), "log", json!({"kind": "plan", "id": id, "payload": plan}));
    let part_of = json!({"links": {"part_of": {"kind": "plan", "id": id}}});
    gym.run(&me(), "edit", json!({"kind": "planned_session", "id": PLAN, "patch": part_of}));
    gym.start();
    assert_eq!((&gym.now()["plan"]["id"], &gym.now()["plan"]["notes"]), (&json!(id), &plan["notes"]));
}

#[test]
fn there_is_nothing_to_show_or_change_before_a_workout_starts() {
    let mut gym = Gym::new();
    assert_eq!(gym.refused("workout now", json!({})), "no workout is in progress");
    let why = gym.refused("workout swap", json!({"effort": "squat_1", "to": "barbell_front_squat"}));
    assert_eq!(why, "no workout is in progress");
}

#[test]
fn an_agent_swaps_an_exercise_and_the_workout_shows_who_did_it_and_why() {
    let mut gym = Gym::new();
    gym.start();
    gym.set("barbell_back_squat", "squat_1");
    let args = json!({"effort": "squat_1", "to": "barbell_front_squat", "reason": "The rack is taken"});
    let out = gym.run(&coach(), "workout swap", args);
    assert_eq!(out["events"][0]["reason"], "The rack is taken");

    let now = gym.now();
    let squat = effort(&now, "squat_1");
    assert_eq!(squat["activity_id"], "barbell_front_squat");
    assert_eq!(squat["planned_activity_id"], "barbell_back_squat");
    assert_eq!(squat["sets_logged"], 1);
    assert_eq!(squat["sets_logged_as"], json!({"barbell_back_squat": 1}), "done before the swap");
    assert_eq!(squat["metrics"], json!({"reps": {"value": 5}}), "load belongs to the activity swapped out");
    assert_eq!(now["changes"].as_array().unwrap().len(), 1);
    let change = &now["changes"][0];
    assert_eq!(change["by"], coach());
    assert_eq!(change["reason"], "The rack is taken");
    assert_eq!(
        change["swapped"],
        json!([{"effort": "squat_1", "from": "barbell_back_squat", "to": "barbell_front_squat"}])
    );
    assert_eq!((change["moved"].clone(), change["edited"].clone()), (json!(false), json!(false)));
    assert!(now["untrusted_text"]["in"].as_array().unwrap().contains(&json!("changes")));

    let sets = gym.run(&me(), "list", json!({"kind": "effort"}));
    assert_eq!(sets["items"][0]["activity_id"], "barbell_back_squat", "a logged set keeps its activity");

    gym.set("barbell_front_squat", "squat_1");
    let now = gym.now();
    let squat = effort(&now, "squat_1");
    assert_eq!((&squat["sets_logged"], &squat["sets_logged_as"]), (&json!(2), &json!({"barbell_back_squat": 1})));
    gym.run(&me(), "workout swap", json!({"effort": "squat_1", "to": "barbell_back_squat"}));
    let now = gym.now();
    assert_eq!(effort(&now, "squat_1")["sets_logged_as"], json!({"barbell_front_squat": 1}), "swapped back");
}

#[test]
fn swapping_back_brings_back_the_plan_s_own_targets() {
    let mut gym = Gym::new();
    gym.start();
    gym.run(&coach(), "workout swap", json!({"effort": "squat_1", "to": "barbell_front_squat"}));
    gym.run(&me(), "workout swap", json!({"effort": "squat_1", "to": "barbell_back_squat"}));
    let now = gym.now();
    let squat = effort(&now, "squat_1");
    assert_eq!(squat["activity_id"], "barbell_back_squat");
    assert!(squat.get("planned_activity_id").is_none(), "{squat}");
    assert_eq!(squat["metrics"]["load"], json!({"value": 100, "unit": "kg"}));
    assert_eq!(now["changes"][1]["by"], me());
}

#[test]
fn a_run_swapped_for_a_walk_keeps_its_length_but_not_its_pace() {
    let mut gym = Gym::intervals();
    gym.run(&me(), "log", json!({"kind": "activity", "id": "x.walk", "payload": {"name": "Walk"}}));
    gym.start();
    gym.run(&me(), "workout swap", json!({"effort": "repeat", "to": "x.walk"}));
    let want = json!({"distance": {"value": 400, "unit": "m"}, "heart_rate": {"min": 160, "max": 175, "unit": "/min"}});
    assert_eq!(effort(&gym.now(), "repeat")["metrics"], want);
    gym.run(&me(), "workout swap", json!({"effort": "repeat", "to": "x.run"}));
    assert_eq!(effort(&gym.now(), "repeat")["metrics"]["pace"], json!({"value": 240, "unit": "s/km"}), "and back");
}

#[test]
fn a_swap_can_set_new_targets() {
    let mut gym = Gym::new();
    gym.start();
    let targets = json!({"reps": {"value": 10}, "load": {"value": 20, "unit": "kg"}});
    gym.run(&coach(), "workout swap", json!({"effort": "squat_1", "to": "dumbbell_bench_press", "targets": targets}));
    assert_eq!(effort(&gym.now(), "squat_1")["metrics"], targets);
    let why = gym.refused("workout swap", json!({"effort": "squat_1", "to": "dumbbell_bench_press"}));
    assert_eq!(why, "squat_1 is already dumbbell_bench_press");
    let why = gym.refused("workout swap", json!({"effort": "squat_1", "to": "no_such_lift"}));
    assert!(why.contains("no_such_lift"), "{why}");
    let why = gym.refused("workout swap", json!({"effort": "lunge", "to": "barbell_front_squat"}));
    assert_eq!(why, "the workout in progress has no planned effort lunge");
}

#[test]
fn a_superset_moves_whole_and_an_exercise_moves_within_it() {
    let mut gym = Gym::new();
    gym.start();
    gym.run(&coach(), "workout move", json!({"id": "superset", "to": 1}));
    assert_eq!(order(&gym.now()), [vec!["press", "row"], vec!["squat_1"]]);
    gym.run(&me(), "workout move", json!({"id": "row", "to": 1}));
    let now = gym.now();
    assert_eq!(order(&now), [vec!["row", "press"], vec!["squat_1"]]);
    assert!(now["changes"].as_array().unwrap().iter().all(|c| c["moved"] == true && c["swapped"] == json!([])));
    gym.run(&me(), "workout move", json!({"id": "squat_1", "to": 1}));
    assert_eq!(order(&gym.now()), [vec!["squat_1"], vec!["row", "press"]], "alone, it moves with its block");

    assert_eq!(gym.refused("workout move", json!({"id": "superset", "to": 3})), "position runs from 1 to 2");
    assert_eq!(gym.refused("workout move", json!({"id": "superset", "to": 2})), "superset is already at 2");
    let why = gym.refused("workout move", json!({"id": "lunge", "to": 1}));
    assert_eq!(why, "the workout in progress has no block or exercise lunge");
}

#[test]
fn a_plan_edited_before_the_start_is_what_the_workout_starts_from() {
    let mut gym = Gym::new();
    gym.run(&me(), "edit", json!({"kind": "planned_session", "id": PLAN, "patch": {"notes": "Heavy day"}}));
    gym.start();
    assert_eq!(gym.now()["changes"], json!([]));
    gym.run(&me(), "edit", json!({"kind": "planned_session", "id": PLAN, "patch": {"notes": "Light day"}}));
    let now = gym.now();
    assert_eq!(now["changes"][0]["edited"], true);
    assert_eq!(now["changes"][0]["swapped"], json!([]));
}

#[test]
fn an_agent_lightens_the_next_sets_and_the_workout_shows_what_changed() {
    let mut gym = Gym::new();
    gym.start();
    gym.set("barbell_back_squat", "squat_1");
    let targets = json!({"load": {"value": 90, "unit": "kg"}, "rir": {"value": 2}});
    let args = json!({"id": "squat_1", "targets": targets, "rounds": 2, "reason": "Bar speed is slow"});
    let out = gym.run(&coach(), "workout change", args);
    assert_eq!(out["events"][0]["reason"], "Bar speed is slow");

    let now = gym.now();
    let squat = effort(&now, "squat_1");
    let want = json!({"reps": {"value": 5}, "load": {"value": 90, "unit": "kg"}, "rir": {"value": 2}});
    assert_eq!(squat["metrics"], want, "targets left out stay");
    assert_eq!(squat["activity_id"], "barbell_back_squat");
    assert_eq!(block(&now, "squat")["rounds"], 2, "an exercise alone in its block stands for it");
    let change = &now["changes"][0];
    assert_eq!((change["by"].clone(), change["reason"].clone()), (coach(), json!("Bar speed is slow")));
    assert_eq!(
        change["targeted"],
        json!([
            {"id": "squat", "rounds": {"from": 3, "to": 2}},
            {"id": "squat_1", "targets": {"load": {"from": {"value": 100, "unit": "kg"}, "to": {"value": 90, "unit": "kg"}},
                "rir": {"from": null, "to": {"value": 2}}}}
        ])
    );
    let unchanged = (change["swapped"].clone(), change["moved"].clone(), change["edited"].clone());
    assert_eq!(unchanged, (json!([]), json!(false), json!(false)));

    let sets = gym.run(&me(), "list", json!({"kind": "effort"}));
    assert_eq!(sets["items"][0]["metrics"], json!({"reps": {"value": 5}}), "a logged set stays as it was done");
}

#[test]
fn an_agent_changes_a_run_s_pace_heart_rate_and_intervals() {
    let mut gym = Gym::intervals();
    gym.start();
    let targets =
        json!({"pace": {"value": 255, "unit": "s/km"}, "heart_rate": {"min": 150, "max": 165, "unit": "/min"}});
    gym.run(&coach(), "workout change", json!({"id": "repeat", "targets": targets}));
    let rest = json!({"rest": {"value": 2, "unit": "min"}});
    gym.run(&coach(), "workout change", json!({"id": "repeats", "targets": rest, "rounds": 8}));

    let now = gym.now();
    let run = &effort(&now, "repeat")["metrics"];
    assert_eq!((run["pace"]["value"].clone(), run["heart_rate"]["max"].clone()), (json!(255), json!(165)));
    assert_eq!(run["distance"]["value"], 400);
    let repeats = block(&now, "repeats");
    assert_eq!(
        (repeats["rounds"].clone(), repeats["metrics"].clone()),
        (json!(8), rest),
        "a block's targets are per round"
    );
    assert_eq!(
        now["changes"][1]["targeted"],
        json!([{"id": "repeats", "targets": {"rest": {"from": {"value": 90, "unit": "s"}, "to": {"value": 2, "unit": "min"}}},
            "rounds": {"from": 6, "to": 8}}])
    );
}

#[test]
fn a_part_becomes_the_warmup_or_the_work_itself() {
    let mut gym = Gym::intervals();
    gym.start();
    gym.run(&coach(), "workout change", json!({"id": "repeats", "rounds": 1, "warmup": true}));
    let now = gym.now();
    assert_eq!(effort(&now, "repeat")["warmup"], true);
    let change = &now["changes"][0];
    let rounds = json!({"from": 6, "to": 1});
    let targeted =
        json!([{"id": "repeats", "rounds": rounds}, {"id": "repeat", "warmup": {"from": false, "to": true}}]);
    assert_eq!((&change["targeted"], &change["edited"]), (&targeted, &json!(false)));
    let why = gym.refused("workout change", json!({"id": "repeat", "warmup": true}));
    assert_eq!(why, "that changes nothing in repeat");
    gym.run(&me(), "workout change", json!({"id": "repeat", "warmup": false}));
    assert!(effort(&gym.now(), "repeat").get("warmup").is_none(), "the record has it only when it's true");
}

#[test]
fn a_null_removes_a_target_and_a_superset_s_rounds_are_set_on_its_block() {
    let mut gym = Gym::new();
    gym.start();
    gym.run(&coach(), "workout change", json!({"id": "press", "targets": {"reps": null}}));
    assert!(effort(&gym.now(), "press").get("metrics").is_none(), "no targets left");

    let why = gym.refused("workout change", json!({"id": "press", "rounds": 2}));
    assert_eq!(why, "press is in a superset: change superset to set the rounds of all of it");
    gym.run(&coach(), "workout change", json!({"id": "superset", "rounds": 2}));
    assert_eq!(block(&gym.now(), "superset")["rounds"], 2);
}

#[test]
fn a_change_never_undoes_sets_already_done() {
    let mut gym = Gym::new();
    gym.start();
    gym.set("barbell_bench_press", "press");
    gym.set("barbell_bench_press", "press");
    let why = gym.refused("workout change", json!({"id": "superset", "rounds": 1}));
    assert_eq!(why, "2 sets of superset are done, so it needs at least 2 rounds");
    gym.run(&coach(), "workout change", json!({"id": "superset", "rounds": 2}));
    assert_eq!(block(&gym.now(), "superset")["rounds"], 2);
}

#[test]
fn a_change_that_says_nothing_new_or_names_nothing_is_refused() {
    let mut gym = Gym::new();
    assert_eq!(gym.refused("workout change", json!({"id": "squat", "rounds": 2})), "no workout is in progress");
    gym.start();
    assert_eq!(gym.refused("workout change", json!({"id": "squat"})), "give targets, rounds, warmup or notes");
    assert_eq!(gym.refused("workout change", json!({"id": "squat", "rounds": 3})), "that changes nothing in squat");
    let same = json!({"id": "squat_1", "targets": {"reps": {"value": 5}}});
    assert_eq!(gym.refused("workout change", same), "that changes nothing in squat_1");
    let why = gym.refused("workout change", json!({"id": "lunge", "rounds": 2}));
    assert_eq!(why, "the workout in progress has no block or exercise lunge");
    let why =
        gym.refused("workout change", json!({"id": "squat_1", "targets": {"load": {"value": 90, "unit": "parsec"}}}));
    assert!(why.contains("parsec"), "{why}");
    assert_eq!(gym.now()["changes"], json!([]));
}

#[test]
fn a_swap_then_a_change_reads_as_one_swap_and_one_change() {
    let mut gym = Gym::new();
    gym.start();
    gym.run(&coach(), "workout swap", json!({"effort": "squat_1", "to": "barbell_front_squat"}));
    let load = json!({"load": {"value": 70, "unit": "kg"}});
    gym.run(&coach(), "workout change", json!({"id": "squat_1", "targets": load}));
    let now = gym.now();
    assert_eq!(effort(&now, "squat_1")["activity_id"], "barbell_front_squat");
    assert_eq!(now["changes"][0]["targeted"], json!([]), "a swap's own targets are part of the swap");
    let targeted = &now["changes"][1]["targeted"];
    assert_eq!(*targeted, json!([{"id": "squat_1", "targets": {"load": {"from": null, "to": load["load"]}}}]));
}

#[test]
fn an_exercise_a_set_and_a_warmup_drill_can_be_added() {
    let mut gym = Gym::new();
    gym.start();
    let targets = json!({"reps": {"value": 12}});
    let args = json!({"activity": "dumbbell_lateral_raise", "at": 2, "rounds": 3, "targets": targets});
    gym.run(&coach(), "workout add", args);
    let now = gym.now();
    let added = &now["planned_session"]["blocks"][1];
    assert_eq!(added["rounds"], 3);
    assert_eq!(added["efforts"][0]["activity_id"], "dumbbell_lateral_raise");
    assert_eq!(added["efforts"][0]["metrics"], targets);
    assert_eq!(order(&now).len(), 3);
    assert_eq!(now["changes"][0]["added"][0]["activity_id"], "dumbbell_lateral_raise");
    assert_eq!((now["changes"][0]["moved"].clone(), now["changes"][0]["edited"].clone()), (json!(false), json!(false)));

    let warm = json!({"activity": "barbell_back_squat", "to": "squat", "at": 1, "warmup": true,
        "targets": {"reps": {"value": 10}}});
    gym.run(&me(), "workout add", warm);
    let now = gym.now();
    let squat = block(&now, "squat")["efforts"].as_array().unwrap().clone();
    assert_eq!(squat.len(), 2);
    assert_eq!((squat[0]["warmup"].clone(), squat[1]["id"].clone()), (json!(true), json!("squat_1")));

    gym.run(&me(), "workout add", json!({"activity": "cat_cow", "at": 1, "warmup": true, "rounds": 1}));
    let drill = &gym.now()["planned_session"]["blocks"][0];
    assert_eq!(drill["efforts"][0]["activity_id"], "cat_cow");
    assert!(drill.get("rounds").is_none(), "one round is the default, so it isn't written: {drill}");

    let why = gym.refused("workout add", json!({"activity": "cat_cow", "to": "squat", "rounds": 2}));
    assert_eq!(why, "a set added to squat takes its rounds; change squat for more");
    let why = gym.refused("workout add", json!({"activity": "cat_cow", "to": "lunges"}));
    assert_eq!(why, "the workout in progress has no block lunges");
    assert_eq!(gym.refused("workout add", json!({"activity": "cat_cow", "at": 9})), "position runs from 1 to 5");
    assert!(gym.refused("workout add", json!({"activity": "no_such_lift"})).contains("no_such_lift"));
}

#[test]
fn only_what_isn_t_done_comes_out() {
    let mut gym = Gym::new();
    gym.start();
    gym.set("barbell_bench_press", "press");
    let why = gym.refused("workout remove", json!({"id": "superset"}));
    assert_eq!(why, "superset has a set logged; only what isn't done yet comes out");
    assert_eq!(gym.refused("workout remove", json!({"id": "press"})), why.replace("superset", "press"));
    gym.run(&coach(), "workout remove", json!({"id": "row", "reason": "No bar free"}));
    let now = gym.now();
    assert_eq!(order(&now), [vec!["squat_1"], vec!["press"]]);
    assert_eq!(now["changes"][0]["removed"], json!([{"effort": "row", "activity_id": "barbell_bent_over_row"}]));
    gym.run(&me(), "workout remove", json!({"id": "squat_1"}));
    assert_eq!(order(&gym.now()), [vec!["press"]], "a block left empty goes too");
    let why = gym.refused("workout remove", json!({"id": "lunge"}));
    assert_eq!(why, "the workout in progress has no block or exercise lunge");
}

#[test]
fn a_block_of_one_activity_swaps_whole() {
    let sets = json!({"id": "bench", "efforts": [
        {"id": "warm", "activity_id": "barbell_bench_press", "warmup": true, "metrics": {"reps": {"value": 10}}},
        {"id": "top", "activity_id": "barbell_bench_press", "metrics": {"reps": {"value": 5}}}]});
    let superset = json!({"id": "superset", "rounds": 3, "efforts": [
        {"id": "press", "activity_id": "barbell_bench_press"}, {"id": "row", "activity_id": "barbell_bent_over_row"}]});
    let mut gym = Gym::planned(json!([sets, superset]));
    gym.start();
    gym.run(&me(), "workout swap", json!({"effort": "bench", "to": "dumbbell_bench_press"}));
    let now = gym.now();
    assert_eq!(effort(&now, "warm")["activity_id"], "dumbbell_bench_press");
    assert_eq!(effort(&now, "top")["activity_id"], "dumbbell_bench_press");
    assert_eq!(now["changes"][0]["swapped"].as_array().unwrap().len(), 2);
    let why = gym.refused("workout swap", json!({"effort": "superset", "to": "dumbbell_bench_press"}));
    assert_eq!(why, "superset is a superset: swap one of its exercises");
}

#[test]
fn a_planned_session_is_changed_before_its_workout_starts() {
    let mut gym = Gym::new();
    let targets = json!({"load": {"value": 90, "unit": "kg"}});
    let before = |args: Value| {
        let mut args = args;
        args["planned_session"] = json!(PLAN);
        args
    };
    gym.run(&me(), "workout change", before(json!({"id": "squat_1", "targets": targets, "rounds": 4})));
    gym.run(&me(), "workout move", before(json!({"id": "superset", "to": 1})));
    gym.run(&me(), "workout add", before(json!({"activity": "x.run", "at": 1, "warmup": true})));
    gym.run(&me(), "workout remove", before(json!({"id": "row"})));
    gym.run(&me(), "workout swap", before(json!({"effort": "press", "to": "dumbbell_bench_press"})));

    gym.start();
    let now = gym.now();
    assert_eq!(now["changes"], json!([]), "the workout starts from the plan as you left it");
    assert_eq!(effort(&now, "squat_1")["metrics"]["load"]["value"], 90);
    assert_eq!(effort(&now, "press")["activity_id"], "dumbbell_bench_press");
    assert_eq!(block(&now, "squat")["rounds"], 4);
    let order = order(&now);
    assert_eq!((order.len(), &order[1..]), (3, &[vec!["press".to_string()], vec!["squat_1".to_string()]][..]));

    gym.run(&me(), "workout move", before(json!({"id": "squat", "to": 1})));
    assert_eq!(gym.now()["changes"][0]["moved"], true, "naming the plan in progress changes the workout");
}

#[test]
fn a_swap_before_the_start_goes_back_with_its_targets() {
    let mut gym = Gym::new();
    for to in ["barbell_front_squat", "barbell_back_squat"] {
        gym.run(&me(), "workout swap", json!({"effort": "squat_1", "to": to, "planned_session": PLAN}));
    }
    gym.start();
    assert_eq!(effort(&gym.now(), "squat_1")["metrics"]["load"], json!({"value": 100, "unit": "kg"}));
}

#[test]
fn a_planned_session_that_is_done_or_unknown_is_left_alone() {
    let mut gym = Gym::new();
    let why = gym.refused("workout remove", json!({"id": "lunge", "planned_session": PLAN}));
    assert_eq!(why, format!("planned_session {PLAN} has no block or exercise lunge"));
    let why = gym.refused("workout remove", json!({"id": "squat", "planned_session": SESSION}));
    assert_eq!(why, format!("no planned_session {SESSION}"));
    gym.start();
    let done = json!({"status": "completed", "time": {"start": "2026-05-23T10:00:00-05:00",
        "end": "2026-05-23T11:00:00-05:00"}});
    gym.run(&me(), "edit", json!({"kind": "session", "id": SESSION, "patch": done}));
    let why = gym.refused("workout remove", json!({"id": "squat", "planned_session": PLAN}));
    assert_eq!(why, format!("the workout of planned_session {PLAN} is done"));
}

#[test]
fn another_planned_session_is_changed_while_a_workout_runs() {
    let mut gym = Gym::new();
    let other = "01a2147e-0000-7000-8000-0000000000a3";
    let run = json!({"id": "easy", "efforts": [{"id": "easy_run", "activity_id": "x.run"}]});
    let plan = json!({"time": {"start": "2026-05-24T00:00:00-05:00", "end": "2026-05-25T00:00:00-05:00"},
        "name": "Easy run", "blocks": [run]});
    gym.run(&me(), "log", json!({"kind": "planned_session", "id": other, "payload": plan}));
    gym.start();
    let targets = json!({"duration": {"value": 1800, "unit": "s"}});
    gym.run(&me(), "workout change", json!({"id": "easy_run", "targets": targets, "planned_session": other}));
    assert_eq!(gym.now()["changes"], json!([]));
    let listed = gym.run(&me(), "list", json!({"kind": "planned_session", "id": other, "detail": "payload"}));
    assert_eq!(listed["items"][0]["payload"]["blocks"][0]["efforts"][0]["metrics"], targets);
}

/// The notes of each exercise of planned session `id`, by its place in the session.
fn notes(gym: &mut Gym, id: &str) -> Vec<Value> {
    let found = gym.run(&me(), "list", json!({"kind": "planned_session", "id": id, "detail": "payload"}));
    let blocks = found["items"][0]["payload"]["blocks"].as_array().unwrap().clone();
    blocks.iter().flat_map(|b| b["efforts"].as_array().unwrap()).map(|e| e["notes"].clone()).collect()
}

#[test]
fn a_note_belongs_to_one_exercise_of_a_superset_and_has_to_say_something_new() {
    let mut gym = Gym::new();
    gym.start();
    let why = gym.refused("workout change", json!({"id": "superset", "notes": "Slow"}));
    assert_eq!(why, "superset has several exercises or sets: give the note to one of them");
    gym.run(&me(), "workout change", json!({"id": "row", "notes": "Slow"}));
    gym.run(&me(), "workout change", json!({"id": "squat", "notes": "Deep", "rounds": 4}));
    assert_eq!(notes(&mut gym, PLAN), [json!("Deep"), Value::Null, json!("Slow")]);
    assert_eq!(gym.refused("workout change", json!({"id": "row", "notes": "Slow"})), "that changes nothing in row");
    assert_eq!(gym.refused("workout change", json!({"id": "press", "notes": ""})), "that changes nothing in press");
    let why = gym.refused("workout change", json!({"id": "row", "notes": "x".repeat(4001)}));
    assert!(why.contains("notes"), "{why}");
}

#[test]
fn a_swap_leaves_the_note_with_its_exercise() {
    let mut gym = Gym::new();
    gym.start();
    gym.run(&me(), "workout change", json!({"id": "squat_1", "notes": "Deep"}));
    let targets = json!({"reps": {"value": 10}});
    gym.run(&me(), "workout swap", json!({"effort": "squat_1", "to": "goblet_squat", "targets": targets}));
    assert_eq!(notes(&mut gym, PLAN)[0], Value::Null);
    gym.run(&me(), "workout swap", json!({"effort": "squat_1", "to": "barbell_back_squat"}));
    assert_eq!(notes(&mut gym, PLAN)[0], "Deep", "swapping back brings back its note");
    gym.run(&me(), "workout swap", json!({"effort": "squat_1", "to": "barbell_back_squat", "targets": targets}));
    assert_eq!(notes(&mut gym, PLAN)[0], "Deep", "new targets alone leave it");
}
