//! Changes made at once to one planned session or location, on a phone and on its server: what only one of them changed stands.

use byobot_core::error::Error;
use byobot_core::store::Store;
use byobot_core::sync;
use byobot_core::table::{self, command_named};
use serde_json::{Value, json};

use crate::world::{Scratch, at};

const PLAN: &str = "01a2147e-0000-7000-8000-0000000000a1";
const NOW: i64 = 1_779_548_400_000_000;

/// A phone and its server, both holding a session of squats and a superset of presses and rows.
struct Pair {
    server: Store,
    phone: Store,
    _dir: Scratch,
}

/// Run a command as whose store it is: the person on the phone, their agent on the server.
fn run(store: &mut Store, name: &str, args: Value) -> Value {
    let actor = actor(store);
    command_named(name).unwrap().run(store, &actor, args.as_object().unwrap().clone()).unwrap()
}

fn actor(store: &Store) -> Value {
    let phone = store.path().to_string_lossy().contains("phone");
    if phone { json!({"kind": "human", "id": "me"}) } else { json!({"kind": "agent", "id": "Example coach"}) }
}

/// A `workout` command on the session.
fn on(store: &mut Store, name: &str, mut args: Value) -> Value {
    args["planned_session"] = PLAN.into();
    run(store, &format!("workout {name}"), args)
}

fn note(store: &mut Store, id: &str, notes: &str) {
    on(store, "change", json!({"id": id, "notes": notes}));
}

fn load(store: &mut Store, id: &str, value: i64) {
    on(store, "change", json!({"id": id, "targets": {"load": {"value": value, "unit": "kg"}}}));
}

fn blocks(store: &mut Store) -> Vec<Value> {
    let found = run(store, "list", json!({"kind": "planned_session", "id": PLAN, "detail": "payload"}));
    found["items"][0]["payload"]["blocks"].as_array().unwrap().clone()
}

fn effort(store: &mut Store, id: &str) -> Value {
    let blocks = blocks(store);
    blocks.iter().flat_map(|b| b["efforts"].as_array().unwrap()).find(|e| e["id"] == id).unwrap().clone()
}

/// Each version's note for `id`; empty with no conflict.
fn notes(store: &mut Store, id: &str) -> Vec<String> {
    let found = run(store, "conflicts", json!({}));
    let versions = found["items"][0]["versions"].as_array().cloned().unwrap_or_default();
    let mut out: Vec<String> = versions
        .iter()
        .flat_map(|v| v["payload"]["blocks"].as_array().unwrap())
        .flat_map(|b| b["efforts"].as_array().unwrap())
        .filter(|e| e["id"] == id)
        .map(|e| e["notes"].as_str().unwrap_or_default().to_string())
        .collect();
    out.sort();
    out
}

impl Pair {
    fn new() -> Pair {
        let dir = Scratch::new();
        let (mut server, phone) = (dir.open("server", at(NOW, -300)), dir.open("phone", at(NOW, -300)));
        let kg = |n: i64| json!({"reps": {"value": 5}, "load": {"value": n, "unit": "kg"}});
        let session = json!({"name": "Lift", "time": {"start": "2026-05-23T00:00:00-05:00"}, "blocks": [
            {"id": "squats", "rounds": 3, "efforts": [
                {"id": "squat", "activity_id": "barbell_back_squat", "metrics": kg(100)}]},
            {"id": "superset", "rounds": 3, "efforts": [
                {"id": "press", "activity_id": "barbell_bench_press", "metrics": kg(60)},
                {"id": "row", "activity_id": "barbell_bent_over_row", "metrics": kg(50)}]}]});
        run(&mut server, "log", json!({"kind": "planned_session", "id": PLAN, "payload": session}));
        let mut pair = Pair { server, phone, _dir: dir };
        pair.sync();
        pair
    }

    fn sync(&mut self) {
        loop {
            let answer = table::serve(&mut self.server, &sync::request(&self.phone, 500).unwrap(), 500).unwrap();
            if sync::apply(&mut self.phone, &answer).unwrap() == (sync::Applied::Synced { more: false }) {
                break;
            }
        }
    }

    /// One exchange, after which both hold the same.
    fn exchange(&mut self) {
        let answer = table::serve(&mut self.server, &sync::request(&self.phone, 500).unwrap(), 500).unwrap();
        sync::apply(&mut self.phone, &answer).unwrap();
        assert_eq!(blocks(&mut self.phone), blocks(&mut self.server));
    }

    fn settled(&mut self) {
        self.exchange();
        assert_eq!(run(&mut self.phone, "conflicts", json!({}))["count"], 0);
        assert_eq!(run(&mut self.server, "conflicts", json!({}))["count"], 0);
    }
}

#[test]
fn a_note_and_new_targets_made_at_once_both_stand_with_the_phone_s_next_answer() {
    let mut pair = Pair::new();
    note(&mut pair.phone, "squat", "Deep");
    load(&mut pair.server, "squat", 90);
    on(&mut pair.server, "change", json!({"id": "superset", "rounds": 4}));
    pair.settled();
    let squat = effort(&mut pair.phone, "squat");
    assert_eq!((&squat["notes"], &squat["metrics"]["load"]["value"]), (&json!("Deep"), &json!(90)));
    assert_eq!(blocks(&mut pair.phone)[1]["rounds"], 4);
}

#[test]
fn the_workout_lists_each_change_once_and_not_their_combining() {
    let mut pair = Pair::new();
    let links = json!({"answers": {"kind": "planned_session", "id": PLAN}});
    let session = json!({"time": {"start": "2026-05-23T10:00:00-05:00"}, "status": "in_progress", "links": links});
    run(&mut pair.server, "log", json!({"kind": "session", "payload": session}));
    pair.exchange();
    note(&mut pair.phone, "squat", "Deep");
    load(&mut pair.server, "squat", 90);
    pair.settled();
    assert_eq!(run(&mut pair.phone, "workout now", json!({}))["changes"].as_array().unwrap().len(), 2);
    note(&mut pair.phone, "press", "Elbows in");
    note(&mut pair.server, "press", "Feet flat");
    pair.exchange();
    load(&mut pair.phone, "squat", 80);
    let now = run(&mut pair.phone, "workout now", json!({}));
    let changes = now["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 5, "a change written over two notes is one change");
    let [squat, press] = [0, 1].map(|n| &now["planned_session"]["blocks"][n]["efforts"][0]);
    assert!(squat["differing_notes"].is_null(), "both versions say the same");
    let said = press["differing_notes"].as_array().unwrap();
    let mut said: Vec<_> =
        said.iter().map(|n| (n["notes"].as_str().unwrap(), n["by"]["id"].as_str().unwrap())).collect();
    said.sort();
    assert_eq!(said, [("Elbows in", "me"), ("Feet flat", "Example coach")], "each with who wrote it");
    assert_eq!((&changes[4]["edited"], changes[4]["targeted"].as_array().unwrap().len()), (&json!(false), 1));

    let reason = "changes made at once, combined";
    on(&mut pair.server, "swap", json!({"effort": "row", "to": "pendlay_row", "reason": reason}));
    let now = run(&mut pair.server, "workout now", json!({}));
    assert_eq!(now["changes"].as_array().unwrap().last().unwrap()["reason"], reason, "an agent can't hide a change");
}

#[test]
fn an_exercise_added_moved_or_taken_out_combines_with_a_note_elsewhere() {
    let mut pair = Pair::new();
    note(&mut pair.phone, "row", "Pull to the hip");
    on(&mut pair.phone, "add", json!({"activity": "plank"}));
    on(&mut pair.server, "move", json!({"id": "superset", "to": 1}));
    on(&mut pair.server, "remove", json!({"id": "press"}));
    on(&mut pair.server, "add", json!({"activity": "goblet_squat", "at": 1}));
    pair.settled();
    let order: Vec<Value> = blocks(&mut pair.phone).iter().map(|b| b["efforts"][0]["activity_id"].clone()).collect();
    assert_eq!(order, ["goblet_squat", "barbell_bent_over_row", "barbell_back_squat", "plank"]);
    assert_eq!(effort(&mut pair.phone, "row")["notes"], "Pull to the hip");
}

#[test]
fn a_part_both_changed_differently_stays_a_conflict() {
    type Change = fn(&mut Store);
    let apart: [(Change, Change); 4] = [
        (|s| load(s, "squat", 90), |s| load(s, "squat", 95)),
        (
            |s| note(s, "press", "Slow"),
            |s| drop(on(s, "swap", json!({"effort": "press", "to": "dumbbell_bench_press"}))),
        ),
        (|s| note(s, "press", "Slow"), |s| drop(on(s, "remove", json!({"id": "press"})))),
        (|s| note(s, "press", "Slow"), |s| drop(run(s, "remove", json!({"kind": "planned_session", "id": PLAN})))),
    ];
    for (mine, theirs) in apart {
        let mut pair = Pair::new();
        mine(&mut pair.phone);
        theirs(&mut pair.server);
        pair.sync();
        for store in [&mut pair.phone, &mut pair.server] {
            let found = run(store, "conflicts", json!({}));
            assert_eq!(found["items"][0]["versions"].as_array().unwrap().len(), 2);
            assert!(found["items"][0]["differing_notes"].is_null(), "more than notes differ");
            let row = json!({"planned_session": PLAN, "id": "row", "notes": "Pull to the hip"});
            let actor = actor(store);
            let refused = command_named("workout change").unwrap().run(store, &actor, row.as_object().unwrap().clone());
            assert!(matches!(refused, Err(Error::Conflict(_))), "it's settled first");
        }
    }
}

#[test]
fn two_notes_for_one_exercise_are_both_kept_while_the_workout_goes_on() {
    let mut pair = Pair::new();
    note(&mut pair.phone, "squat", "Deep");
    note(&mut pair.server, "squat", "Slow down");
    load(&mut pair.server, "press", 65);
    pair.exchange();
    assert_eq!(notes(&mut pair.phone, "squat"), ["Deep", "Slow down"]);
    assert_eq!(effort(&mut pair.phone, "press")["metrics"]["load"]["value"], 65, "the rest combines");

    load(&mut pair.phone, "row", 55);
    load(&mut pair.server, "press", 70);
    pair.exchange();
    assert_eq!(notes(&mut pair.server, "squat"), ["Deep", "Slow down"], "both are still there to pick from");
    let loads = ["press", "row"].map(|id| effort(&mut pair.phone, id)["metrics"]["load"]["value"].clone());
    assert_eq!(loads, [70, 55]);

    note(&mut pair.phone, "row", "Pull to the hip");
    assert_eq!(notes(&mut pair.phone, "squat").len(), 2, "a note elsewhere doesn't pick one");
    for keep in ["Deep", "Slow down"] {
        let dir = Scratch::new();
        let mut store = dir.open("copy", at(NOW, -300));
        let lines = pair.phone.export().unwrap();
        store.restore(lines.iter().map(String::as_str)).unwrap();
        note(&mut store, "squat", keep);
        assert_eq!(run(&mut store, "conflicts", json!({}))["count"], 0, "either can be picked");
        assert_eq!(effort(&mut store, "squat")["notes"], keep);
    }
    note(&mut pair.phone, "squat", "Deep and slow");
    pair.settled();
    assert_eq!(effort(&mut pair.server, "squat")["notes"], "Deep and slow");
    assert_eq!(effort(&mut pair.server, "row")["notes"], "Pull to the hip");
}

#[test]
fn two_notes_and_nothing_else_leave_nothing_to_write() {
    let mut pair = Pair::new();
    note(&mut pair.phone, "squat", "Deep");
    note(&mut pair.server, "squat", "Slow down");
    pair.exchange();
    assert_eq!(pair.server.history("planned_session", PLAN).unwrap().len(), 3);
    let found = run(&mut pair.phone, "conflicts", json!({}));
    let differing = found["items"][0]["differing_notes"].as_object().unwrap();
    let said = differing["squat"].as_array().unwrap();
    let mut said: Vec<_> =
        said.iter().map(|n| (n["notes"].as_str().unwrap(), n["by"]["id"].as_str().unwrap())).collect();
    said.sort();
    assert_eq!((said, differing.len()), (vec![("Deep", "me"), ("Slow down", "Example coach")], 1));
    assert_eq!(notes(&mut pair.phone, "squat"), ["Deep", "Slow down"]);
}

#[test]
fn a_note_one_rewrote_stands_over_the_other_taking_it_out() {
    let mut pair = Pair::new();
    note(&mut pair.server, "squat", "Deep");
    pair.exchange();
    note(&mut pair.phone, "squat", "Deeper");
    note(&mut pair.server, "squat", "");
    pair.settled();
    assert_eq!(effort(&mut pair.phone, "squat")["notes"], "Deeper");
}

#[test]
fn undoing_a_change_made_over_two_notes_brings_both_back() {
    let mut pair = Pair::new();
    note(&mut pair.phone, "squat", "Deep");
    note(&mut pair.server, "squat", "Slow down");
    pair.exchange();
    let changed = on(&mut pair.phone, "change", json!({"id": "squat", "notes": "Deep"}));
    run(&mut pair.phone, "undo", json!({"event_id": changed["events"][0]["id"]}));
    assert_eq!(notes(&mut pair.phone, "squat"), ["Deep", "Slow down"]);
}

#[test]
fn equipment_two_devices_changed_at_once_combines_item_by_item() {
    let mut p = Pair::new();
    let gym = json!({"kind": "location", "id": "example_gym"});
    let mut new = gym.clone();
    new["payload"] = json!({"name": "Example gym", "equipment": ["bench", "cable", "dumbbell"]});
    run(&mut p.server, "log", new);
    p.sync();
    let change = |store: &mut Store, args: Value| {
        let mut all = json!({"location": "example_gym"});
        all.as_object_mut().unwrap().extend(args.as_object().unwrap().clone());
        run(store, "equipment change", all);
    };
    change(&mut p.server, json!({"has": ["rower"], "lacks": ["bench"]}));
    change(&mut p.phone, json!({"has": ["barbell"], "lacks": ["cable"]}));
    p.sync();
    for store in [&mut p.server, &mut p.phone] {
        assert_eq!(run(store, "conflicts", json!({}))["count"], 0);
        let found = run(store, "equipment list", json!({"location": "example_gym"}));
        assert_eq!(found["equipment"], json!(["barbell", "dumbbell", "rower"]));
    }

    let mut everything = gym.clone();
    everything["patch"] = json!({"equipment": null});
    run(&mut p.server, "edit", everything.clone());
    p.sync();
    change(&mut p.server, json!({"lacks": ["bench"]}));
    change(&mut p.phone, json!({"lacks": ["cable"]}));
    p.sync();
    assert_eq!(
        run(&mut p.phone, "equipment list", json!({"location": "example_gym"}))["missing"],
        json!(["bench", "cable"])
    );

    run(&mut p.server, "edit", everything);
    change(&mut p.phone, json!({"lacks": ["rower"]}));
    p.sync();
    assert_eq!(run(&mut p.phone, "conflicts", json!({}))["count"], 1, "everything, or everything but three");
    let mut settled = gym.clone();
    settled["patch"] = json!({"equipment": ["bench"]});
    run(&mut p.phone, "edit", settled);
    p.sync();

    let mut renamed = gym;
    renamed["patch"] = json!({"name": "The gym"});
    run(&mut p.server, "edit", renamed.clone());
    renamed["patch"] = json!({"name": "My gym"});
    run(&mut p.phone, "edit", renamed);
    p.sync();
    assert_eq!(run(&mut p.phone, "conflicts", json!({}))["count"], 1, "two names are still yours to pick between");
}
