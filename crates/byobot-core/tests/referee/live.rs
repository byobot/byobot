//! The workout in progress: what `workout now` shows and how `workout swap` and `workout move` change it.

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
        let dir = Scratch::new();
        let mut gym = Gym { store: dir.open("a", at(NOW, -300)), _dir: dir };
        let squat = json!({"id": "squat", "rounds": 3, "efforts": [{"id": "squat_1",
            "activity_id": "barbell_back_squat", "metrics": {"reps": {"value": 5}, "load": {"value": 100, "unit": "kg"}}}]});
        let superset = json!({"id": "superset", "rounds": 3, "efforts": [
            {"id": "press", "activity_id": "barbell_bench_press", "metrics": {"reps": {"value": 8}}},
            {"id": "row", "activity_id": "barbell_bent_over_row", "metrics": {"reps": {"value": 8}}}]});
        let plan = json!({"time": {"start": "2026-05-23T00:00:00-05:00", "end": "2026-05-24T00:00:00-05:00"},
            "name": "Lower and upper", "blocks": [squat, superset]});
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

fn order(now: &Value) -> Vec<Vec<String>> {
    let blocks = now["planned_session"]["blocks"].as_array().unwrap();
    blocks
        .iter()
        .map(|b| b["efforts"].as_array().unwrap().iter().map(|e| e["id"].as_str().unwrap().to_string()).collect())
        .collect()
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
