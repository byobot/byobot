//! A plan followed week to week, laid out on made-up weeks. December 7, 2026 is a Monday.

use byobot_core::error::Error;
use byobot_core::store::{Options, Store};
use byobot_core::sync;
use byobot_core::table::command_named;
use byobot_core::time::{Moment, parse};
use serde_json::{Value, json};

use crate::world::{Scratch, Shared};

const PLAN: &str = "01a2147e-0000-7000-8000-0000000000b1";
const OTHER: &str = "01a2147e-0000-7000-8000-0000000000b2";

struct Weeks {
    store: Store,
    clock: Shared<Moment>,
    dir: Scratch,
}

fn moment(at: &str) -> Moment {
    parse(&format!("2026-{at}:00-05:00")).unwrap().moment().unwrap()
}

fn open(dir: &Scratch, name: &str, clock: &Shared<Moment>) -> Store {
    let clock = clock.clone();
    dir.open(name, Options { wall: Box::new(move || clock.get()), ..Options::new().unwrap() })
}

fn run_on(store: &mut Store, name: &str, args: Value) -> Result<Value, Error> {
    let me = json!({"kind": "human", "id": "me"});
    command_named(name).unwrap().run(store, &me, args.as_object().unwrap().clone())
}

fn exercise(id: &str, activity: &str, metrics: Value) -> Value {
    json!({"id": id, "rounds": 3, "efforts": [{"id": format!("{id}_set"), "activity_id": activity, "metrics": metrics}]})
}

/// Lower on Monday and Thursday, a run on Sunday.
fn strength() -> Value {
    let lower = [
        exercise("squat", "barbell_back_squat", json!({"reps": {"min": 5, "max": 8}})),
        exercise("curl", "dumbbell_curl", json!({"reps": {"min": 8, "max": 12}})),
    ];
    json!({"name": "Strength", "workouts": [
        {"id": "lower", "name": "Lower", "days": ["monday", "thursday"], "blocks": lower},
        {"id": "run", "name": "Run", "days": ["sunday"], "blocks": [
            {"id": "easy", "efforts": [{"id": "easy_run", "activity_id": "treadmill_run"}]}]}]})
}

/// The person lives in New York and follows `strength` from Monday, December 7. It's noon that day.
fn weeks() -> Weeks {
    let (dir, clock) = (Scratch::new(), Shared::new(moment("12-07T12:00")));
    let mut w = Weeks { store: open(&dir, "a", &clock), clock, dir };
    w.run("log", json!({"kind": "setting", "id": "home_zone", "payload": {"value": "America/New_York"}}));
    w.run("log", json!({"kind": "plan", "id": PLAN, "payload": strength()}));
    w.run("plan follow", json!({"plan": PLAN}));
    w
}

fn shown(day: &Value) -> String {
    let mut out = format!("{} {}", &day["local_date"].as_str().unwrap()[5..], day["name"].as_str().unwrap());
    if let Some(from) = day["moved_from"].as_str() {
        out += &format!(" from {}", &from[5..]);
    }
    if day["status"] == "skipped" {
        out += " skipped";
    }
    out
}

fn activities(day: &Value) -> Vec<String> {
    let blocks = day["blocks"].as_array().unwrap();
    blocks
        .iter()
        .flat_map(|b| b["efforts"].as_array().unwrap())
        .map(|e| e["activity_id"].as_str().unwrap().to_string())
        .collect()
}

impl Weeks {
    fn run(&mut self, name: &str, args: Value) -> Value {
        run_on(&mut self.store, name, args).unwrap()
    }

    fn refused(&mut self, name: &str, args: Value) -> String {
        run_on(&mut self.store, name, args).unwrap_err().to_string()
    }

    fn at(&mut self, at: &str) {
        self.clock.set(moment(at));
    }

    /// The days of the `n` weeks from the one `from` is in.
    fn laid(&mut self, from: &str, n: i64) -> Vec<Value> {
        let out = self.run("plan now", json!({"from": format!("2026-{from}"), "weeks": n}));
        out["days"].as_array().unwrap().clone()
    }

    fn week(&mut self, from: &str) -> Vec<String> {
        self.laid(from, 1).iter().map(shown).collect()
    }

    fn day(&mut self, on: &str) -> Value {
        let date = format!("2026-{on}");
        self.laid(on, 1).into_iter().find(|d| d["local_date"] == date.as_str()).unwrap_or_else(|| panic!("no {on}"))
    }

    fn id(&mut self, on: &str) -> String {
        self.day(on)["id"].as_str().unwrap().into()
    }

    fn edit(&mut self, on: &str, patch: Value) -> Value {
        let id = self.id(on);
        self.run("edit", json!({"kind": "planned_session", "id": id, "patch": patch}))
    }

    fn move_to(&mut self, on: &str, to: &str) {
        let time = json!({"start": format!("2026-{to}T00:00:00"), "end": format!("2026-{to}T23:59:59")});
        self.edit(on, json!({"time": time}));
    }

    fn on_day(&mut self, on: &str, command: &str, mut args: Value) -> Value {
        args["planned_session"] = self.id(on).into();
        self.run(&format!("workout {command}"), args)
    }

    fn in_plan(&mut self, workout: &str, command: &str, mut args: Value) -> Value {
        args["plan"] = PLAN.into();
        args["workout"] = workout.into();
        self.run(&format!("workout {command}"), args)
    }

    fn start(&mut self, on: &str) -> String {
        let id = self.id(on);
        self.start_id(&id)
    }

    fn start_id(&mut self, id: &str) -> String {
        self.start_session(
            json!({"status": "in_progress", "links": {"answers": {"kind": "planned_session", "id": id}}}),
        )
    }

    fn start_session(&mut self, payload: Value) -> String {
        let out = self.run("log", json!({"kind": "session", "payload": payload}));
        out["events"].as_array().unwrap().last().unwrap()["record"]["id"].as_str().unwrap().into()
    }

    fn finish(&mut self, session: &str) {
        self.run("edit", json!({"kind": "session", "id": session, "patch": {"status": "completed"}}));
    }

    fn records(&mut self) -> i64 {
        self.run("list", json!({"kind": "planned_session"}))["count"].as_i64().unwrap()
    }
}

#[test]
fn a_plan_comes_up_every_week_without_writing_anything() {
    let mut w = weeks();
    assert_eq!(w.week("12-07"), ["12-07 Lower", "12-10 Lower", "12-13 Run"]);
    assert_eq!(w.week("12-28"), ["12-28 Lower", "12-31 Lower", "2027-01-03 Run"].map(|d| d.replace("2027-", "")));
    assert_eq!(w.records(), 0);
    let ids: Vec<Value> = w.laid("12-07", 2).iter().map(|d| d["id"].clone()).collect();
    let again: Vec<Value> = w.laid("12-07", 2).iter().map(|d| d["id"].clone()).collect();
    assert_eq!(ids, again, "a day keeps its id");
    let out = w.run("plan now", json!({}));
    assert_eq!(
        (&out["plan"]["name"], &out["from"], &out["to"]),
        (&json!("Strength"), &json!("2026-12-07"), &json!("2026-12-20"))
    );
    assert_eq!(out["days"][0]["blocks"][0]["efforts"][0]["name"], "Barbell Back Squat");
}

#[test]
fn an_odd_week_leaves_the_plan_and_the_other_weeks() {
    let mut w = weeks();
    w.move_to("12-10", "12-11");
    w.edit("12-13", json!({"status": "skipped"}));
    assert_eq!(w.week("12-07"), ["12-07 Lower", "12-11 Lower from 12-10", "12-13 Run skipped"]);
    assert_eq!(w.week("12-14"), ["12-14 Lower", "12-17 Lower", "12-20 Run"]);
    assert_eq!(w.records(), 2);

    w.move_to("12-17", "12-22");
    assert_eq!(w.week("12-14"), ["12-14 Lower", "12-20 Run"]);
    assert_eq!(w.week("12-21"), ["12-21 Lower", "12-22 Lower from 12-17", "12-24 Lower", "12-27 Run"]);

    let id = w.id("12-11");
    w.run("remove", json!({"kind": "planned_session", "id": id}));
    assert_eq!(w.week("12-07")[1], "12-10 Lower", "taking the change back brings back the plan's day");
    let why = w.refused("remove", json!({"kind": "planned_session", "id": id}));
    assert!(why.contains("edit") && why.contains("skipped"), "{why}");
    w.move_to("12-10", "12-12");
    assert_eq!(w.week("12-07")[1], "12-12 Lower from 12-10", "and it can be changed again");
}

#[test]
fn a_plan_change_reaches_every_day_not_started_under_the_days_own_changes() {
    let mut w = weeks();
    w.on_day("12-10", "swap", json!({"effort": "squat_set", "to": "barbell_front_squat"}));
    w.in_plan("lower", "add", json!({"activity": "barbell_bent_over_row", "rounds": 3}));
    w.in_plan("lower", "change", json!({"id": "squat", "rounds": 5}));
    w.in_plan("lower", "remove", json!({"id": "curl"}));
    let thursday = w.day("12-10");
    assert_eq!(activities(&thursday), ["barbell_front_squat", "barbell_bent_over_row"]);
    assert_eq!((&thursday["blocks"][0]["rounds"], &thursday["changed"]), (&json!(5), &json!(true)));
    assert_eq!(activities(&w.day("12-14")), ["barbell_back_squat", "barbell_bent_over_row"]);

    w.in_plan("lower", "swap", json!({"effort": "squat_set", "to": "goblet_squat"}));
    assert_eq!(activities(&w.day("12-10"))[0], "barbell_front_squat", "where both changed it, the day's own stands");
    w.on_day("12-10", "move", json!({"id": "squat", "to": 2}));
    assert_eq!(activities(&w.day("12-10")), ["barbell_bent_over_row", "barbell_front_squat"]);
}

#[test]
fn a_started_day_stays_as_it_was_asked_for() {
    let mut w = weeks();
    let session = w.start("12-07");
    w.in_plan("lower", "remove", json!({"id": "curl"}));
    assert_eq!(activities(&w.day("12-07")), ["barbell_back_squat", "dumbbell_curl"]);
    assert_eq!(activities(&w.day("12-10")), ["barbell_back_squat"]);
    assert_eq!(w.day("12-07")["session_id"], session.as_str());
    assert_eq!(w.run("workout now", json!({}))["changes"], json!([]), "the start isn't a change");

    let started = w.run("versions", json!({"kind": "session", "id": session}))["versions"][0]["id"].clone();
    w.run("undo", json!({"event_id": started}));
    assert_eq!(activities(&w.day("12-07")), ["barbell_back_squat"], "a start taken back leaves the plan's day");
}

#[test]
fn a_past_week_is_the_plan_as_it_stood_then() {
    let mut w = weeks();
    let session = w.start("12-07");
    w.finish(&session);
    w.at("12-14T12:00");
    w.run("edit", json!({"kind": "plan", "id": PLAN, "patch": {"workouts": [strength()["workouts"][1]]}}));
    assert_eq!(w.week("12-07"), ["12-07 Lower", "12-10 Lower", "12-13 Run"]);
    assert_eq!(w.week("12-14"), ["12-20 Run"]);
    let review = w.run("review", json!({}));
    let missed: Vec<&Value> =
        review["plan_adherence"]["missed"].as_array().unwrap().iter().map(|m| &m["local_date"]).collect();
    assert_eq!(
        (&review["plan_adherence"]["planned"], missed),
        (&json!(3), vec![&json!("2026-12-10"), &json!("2026-12-13")])
    );
    assert_eq!(review["upcoming"][0]["name"], "Run");
    w.run("remove", json!({"kind": "plan", "id": PLAN}));
    assert_eq!((w.week("12-07").len(), w.week("12-14").len()), (3, 0), "deleting a plan keeps what it was");
}

#[test]
fn another_plan_takes_a_week_and_the_first_goes_on() {
    let mut w = weeks();
    let hotel = json!({"name": "Hotel", "workouts": [{"name": "Dumbbells", "days": ["tuesday"],
        "blocks": [{"efforts": [{"activity_id": "goblet_squat"}]}]}]});
    w.run("log", json!({"kind": "plan", "id": OTHER, "payload": hotel}));
    w.move_to("12-17", "12-18");
    w.run("plan follow", json!({"plan": OTHER, "from": "2026-12-14", "until": "2026-12-20"}));
    assert_eq!(w.week("12-07"), ["12-07 Lower", "12-10 Lower", "12-13 Run"]);
    assert_eq!(w.week("12-14"), ["12-15 Dumbbells"], "a day moved in the plan left behind goes with it");
    assert_eq!(w.week("12-21"), ["12-21 Lower", "12-24 Lower", "12-27 Run"]);
    let names: Vec<Value> =
        w.run("plan now", json!({}))["followed"].as_array().unwrap().iter().map(|f| f["name"].clone()).collect();
    assert_eq!(names, ["Strength", "Hotel", "Strength"]);

    w.run("plan stop", json!({"from": "2026-12-24"}));
    assert_eq!(w.week("12-21"), ["12-21 Lower"]);
    assert_eq!(w.refused("plan stop", json!({"from": "2026-12-24"})), "no plan is followed from 2026-12-24 on");
    w.run("plan follow", json!({"plan": PLAN, "from": "2026-12-12"}));
    assert_eq!(w.week("12-14"), ["12-14 Lower", "12-18 Lower from 12-17", "12-20 Run"], "a switch for good");
    assert_eq!(w.refused("plan follow", json!({"plan": PLAN, "from": "2026-12-12"})), "that's what you follow already");
    assert!(w.refused("plan follow", json!({"plan": PLAN, "from": "soon"})).contains("from must be a date"));
    let why = w.refused("plan follow", json!({"plan": PLAN, "from": "2026-12-20", "until": "2026-12-19"}));
    assert_eq!(why, "until is before from");
    assert!(w.refused("plan follow", json!({"plan": "01a2147e-0000-7000-8000-0000000000b9"})).contains("no plan"));
}

#[test]
fn a_note_is_for_every_week() {
    let mut w = weeks();
    let note = |day: &Value| day["blocks"][0]["efforts"][0]["notes"].clone();
    w.on_day("12-10", "change", json!({"id": "squat_set", "notes": "Sit back"}));
    assert_eq!((note(&w.day("12-10")), note(&w.day("12-14"))), (json!("Sit back"), json!("Sit back")));
    assert_eq!(w.records(), 0, "nothing about that day differs from the plan");
    w.start("12-07");
    let out = w.run("workout change", json!({"id": "squat_set", "notes": "Chest up"}));
    assert_eq!((note(&w.day("12-07")), note(&w.day("12-10"))), (json!("Chest up"), json!("Chest up")));
    w.run("undo", json!({"event_id": out["events"][0]["id"]}));
    assert_eq!((note(&w.day("12-07")), note(&w.day("12-10"))), (json!("Sit back"), json!("Sit back")));
}

#[test]
fn a_note_given_with_a_change_leaves_the_change_on_its_day() {
    let mut w = weeks();
    let both = json!({"id": "squat_set", "notes": "Sit back", "targets": {"reps": {"value": 3}}});
    w.on_day("12-10", "change", both);
    let set = |day: &Value| day["blocks"][0]["efforts"][0].clone();
    let (that, next) = (set(&w.day("12-10")), set(&w.day("12-14")));
    assert_eq!((&that["notes"], &that["metrics"]["reps"]), (&json!("Sit back"), &json!({"value": 3})));
    assert_eq!((&next["notes"], &next["metrics"]["reps"]), (&json!("Sit back"), &json!({"min": 5, "max": 8})));
}

#[test]
fn a_changed_workout_is_kept_in_the_plan_without_its_weights() {
    let mut w = weeks();
    let session = w.start("12-07");
    w.in_plan("lower", "add", json!({"activity": "barbell_bent_over_row"}));
    w.run("workout swap", json!({"effort": "curl_set", "to": "barbell_curl"}));
    let targets = json!({"load": {"value": 100, "unit": "kg"}, "reps": {"value": 5}});
    w.run("workout change", json!({"id": "squat", "rounds": 4}));
    w.run("workout change", json!({"id": "squat_set", "targets": targets}));
    w.run("workout keep", json!({}));
    let next = w.day("12-10");
    assert_eq!(
        activities(&next),
        ["barbell_back_squat", "barbell_curl", "barbell_bent_over_row"],
        "and what the plan got since"
    );
    assert_eq!(next["blocks"][0]["rounds"], 4);
    let plan = w.run("list", json!({"kind": "plan", "detail": "payload"}))["items"][0]["payload"].clone();
    assert_eq!(plan["workouts"][0]["blocks"][0]["efforts"][0]["metrics"], json!({"reps": {"value": 5}}));
    assert_eq!(w.refused("workout keep", json!({})), "the plan already has Lower that way");
    w.finish(&session);

    w.on_day("12-10", "remove", json!({"id": "curl"}));
    let id = w.id("12-10");
    w.run("workout keep", json!({"planned_session": id}));
    assert_eq!(activities(&w.day("12-14")), ["barbell_back_squat", "barbell_bent_over_row"]);
}

#[test]
fn a_change_names_a_day_or_a_plan_s_workout() {
    let mut w = weeks();
    let id = w.id("12-10");
    let both = json!({"id": "squat", "plan": PLAN, "workout": "lower", "planned_session": id});
    assert!(w.refused("workout remove", both).contains("planned_session, or plan and workout together"));
    let why = w.refused("workout remove", json!({"id": "squat", "plan": PLAN, "workout": "upper"}));
    assert_eq!(why, format!("plan {PLAN} has no workout upper"));
    let load =
        json!({"id": "squat_set", "targets": {"load": {"value": 100, "unit": "kg"}}, "plan": PLAN, "workout": "lower"});
    assert_eq!(w.refused("workout change", load), "load isn't used on plan; set it on a day of the plan instead");
    let day = json!({"name": "Lower", "time": {"start": "2026-12-10T00:00:00"},
        "blocks": [{"efforts": [{"activity_id": "goblet_squat"}]}]});
    let why = w.refused("log", json!({"kind": "planned_session", "id": id, "payload": day}));
    assert!(why.contains("change the day with `edit`"), "{why}");
}

/// The phone and its server take each other's changes in.
fn exchange(phone: &mut Store, server: &mut Store) {
    loop {
        let answer = sync::serve(server, &sync::request(phone, 500).unwrap(), 500).unwrap();
        if sync::apply(phone, &answer).unwrap() == (sync::Applied::Synced { more: false }) {
            break;
        }
    }
}

#[test]
fn a_day_two_devices_change_at_once_is_one_day_with_both() {
    let mut w = weeks();
    let mut phone = open(&w.dir, "phone", &w.clock);
    exchange(&mut phone, &mut w.store);
    let id = w.id("12-10");
    let on_phone = json!({"planned_session": id, "effort": "squat_set", "to": "barbell_front_squat"});
    run_on(&mut phone, "workout swap", on_phone).unwrap();
    w.on_day("12-10", "change", json!({"id": "curl", "rounds": 5}));
    exchange(&mut phone, &mut w.store);
    let out = run_on(&mut phone, "plan now", json!({})).unwrap();
    for day in [w.day("12-10"), out["days"][1].clone()] {
        assert_eq!(activities(&day), ["barbell_front_squat", "dumbbell_curl"]);
        assert_eq!(day["blocks"][1]["rounds"], 5);
    }
    assert_eq!(w.run("conflicts", json!({}))["count"], 0);
}

#[test]
fn two_changes_to_a_plan_at_once_both_stay() {
    let mut w = weeks();
    let mut phone = open(&w.dir, "phone", &w.clock);
    exchange(&mut phone, &mut w.store);
    let rounds = json!({"plan": PLAN, "workout": "lower", "id": "squat", "rounds": 5});
    run_on(&mut phone, "workout change", rounds).unwrap();
    w.in_plan("run", "add", json!({"activity": "walking_lunge"}));
    exchange(&mut phone, &mut w.store);
    assert_eq!(w.run("conflicts", json!({}))["count"], 0);
    assert_eq!((&w.day("12-10")["blocks"][0]["rounds"], activities(&w.day("12-13")).len()), (&json!(5), 2));
}

fn pounds(value: i64) -> Value {
    json!({"value": value, "unit": "[lb_av]"})
}

/// The squats of a day: their weight, why it's that and the reps of each set.
fn squats(day: &Value) -> (Value, String, Vec<Value>) {
    let squat = &day["blocks"][0]["efforts"][0];
    let sets = squat["weight"]["sets"].as_array().cloned().unwrap_or_default();
    let load = squat["metrics"].get("load").cloned().unwrap_or_default();
    (load, squat["weight"]["why"].as_str().unwrap().into(), sets.iter().map(|s| s["reps"].clone()).collect())
}

impl Weeks {
    /// Start the workout on `on` and squat `lb` for `reps`, with `rir` left each time.
    fn squat(&mut self, on: &str, lb: i64, reps: &[i64], rir: i64) {
        let id = self.id(on);
        let session = self.start_id(&id);
        for reps in reps {
            let effort = json!({"activity_id": "barbell_back_squat", "links": {
                "part_of": {"kind": "session", "id": session},
                "answers": {"kind": "planned_session", "id": id, "part": "squat_set"}},
                "metrics": {"reps": {"value": reps}, "load": pounds(lb), "rir": {"value": rir}}});
            self.run("log", json!({"kind": "effort", "payload": effort}));
        }
        self.finish(&session);
    }
}

#[test]
fn next_time_s_weight_comes_from_the_last_time() {
    let mut w = weeks();
    assert_eq!(squats(&w.day("12-07")), (Value::Null, "first".into(), vec![]));
    w.squat("12-07", 185, &[8, 8, 8], 1);
    assert_eq!(squats(&w.day("12-10")), (pounds(190), "raised".into(), vec![json!(5); 3]));
    let last = &w.day("12-10")["blocks"][0]["efforts"][0]["weight"]["last"];
    assert_eq!(
        (&last["date"], &last["sets"][2]),
        (&json!("2026-12-07"), &json!({"reps": 8, "load": pounds(185), "rir": 1}))
    );
    assert_eq!(w.records(), 1, "a weight is worked out, not written");

    w.at("12-10T12:00");
    w.squat("12-10", 190, &[6, 5, 5], 1);
    assert_eq!(squats(&w.day("12-14")), (pounds(190), "same".into(), vec![json!(6), json!(5), json!(5)]));
    assert_eq!(squats(&w.day("12-10")).1, "raised", "a day done says what it was asked for");
    let asked = w.run("list", json!({"kind": "planned_session", "since": "2026-12-10", "detail": "payload"}));
    assert_eq!(asked["items"][0]["payload"]["blocks"][0]["efforts"][0]["metrics"]["load"], pounds(190));

    w.run("edit", json!({"kind": "plan", "id": PLAN, "patch": {"weights": "repeat"}}));
    w.at("12-14T12:00");
    w.squat("12-14", 190, &[8, 8, 8], 3);
    assert_eq!(squats(&w.day("12-17")), (pounds(190), "same".into(), vec![json!(8); 3]), "the plan repeats weights");
    w.run("edit", json!({"kind": "plan", "id": PLAN, "patch": {"weights": null}}));
    assert_eq!(squats(&w.day("12-17")).1, "raised");
}

#[test]
fn a_weight_someone_set_stands_and_stays_on_its_day() {
    let mut w = weeks();
    w.squat("12-07", 185, &[8, 8, 8], 1);
    w.on_day("12-10", "change", json!({"id": "squat_set", "targets": {"load": pounds(155)}}));
    assert_eq!(squats(&w.day("12-10")), (pounds(155), "set".into(), vec![]));
    assert_eq!(squats(&w.day("12-14")).0, pounds(190));
    w.at("12-10T12:00");
    w.start("12-10");
    let now = w.run("workout now", json!({}));
    assert_eq!(squats(&now["planned_session"]), (pounds(155), "set".into(), vec![]));
}

#[test]
fn a_new_gym_starts_from_a_free_weight_and_leaves_a_machine_blank() {
    let mut w = weeks();
    for gym in ["example_gym", "example_hotel"] {
        w.run("log", json!({"kind": "location", "id": gym, "payload": {"name": gym}}));
    }
    w.in_plan(
        "lower",
        "add",
        json!({"activity": "machine_leg_press", "rounds": 2, "targets": {"reps": {"value": 10}}}),
    );
    let here = |w: &mut Weeks, gym: &str| {
        let setting = json!({"kind": "setting", "id": "current_location"});
        let mut args = setting.clone();
        args["patch"] = json!({"value": gym});
        if run_on(&mut w.store, "edit", args).is_err() {
            w.run("log", json!({"kind": "setting", "id": "current_location", "payload": {"value": gym}}));
        }
    };
    here(&mut w, "example_gym");
    let session = w.start("12-07");
    w.run("edit", json!({"kind": "session", "id": session, "patch": {"location_id": "example_gym"}}));
    for (activity, reps) in [("barbell_back_squat", 8), ("machine_leg_press", 10)] {
        let effort = json!({"activity_id": activity, "links": {"part_of": {"kind": "session", "id": session}},
            "metrics": {"reps": {"value": reps}, "load": pounds(200)}});
        w.run("log", json!({"kind": "effort", "payload": effort}));
    }
    let weight = |day: &Value, block: usize| day["blocks"][block]["efforts"][0]["weight"]["why"].clone();
    let press = |day: &Value| (weight(day, 0), weight(day, 2));
    assert_eq!(press(&w.day("12-10")), (json!("raised"), json!("raised")));
    here(&mut w, "example_hotel");
    assert_eq!(press(&w.day("12-10")), (json!("elsewhere"), json!("first")));
    assert_eq!(squats(&w.day("12-10")).0, pounds(200), "never raised from another gym");
}

#[test]
fn after_a_month_away_the_weight_repeats() {
    let mut w = weeks();
    w.squat("12-07", 185, &[8, 8, 8], 3);
    let on = |w: &mut Weeks, from: &str| {
        let out = w.run("plan now", json!({"from": from, "weeks": 1}));
        squats(&out["days"][0])
    };
    assert_eq!(on(&mut w, "2027-01-04").1, "raised");
    assert_eq!(on(&mut w, "2027-01-11"), (pounds(185), "same".into(), vec![json!(8); 3]));
}

#[test]
fn a_workout_started_at_another_gym_asks_for_that_gym_s_weights() {
    let mut w = weeks();
    for gym in ["example_gym", "example_hotel"] {
        w.run("log", json!({"kind": "location", "id": gym, "payload": {"name": gym}}));
    }
    w.in_plan(
        "lower",
        "add",
        json!({"activity": "machine_leg_press", "rounds": 2, "targets": {"reps": {"value": 10}}}),
    );
    let start = |w: &mut Weeks, on: &str, gym: &str| {
        let links = json!({"answers": {"kind": "planned_session", "id": w.id(on)}});
        w.start_session(json!({"status": "in_progress", "location_id": gym, "links": links}))
    };
    let session = start(&mut w, "12-07", "example_gym");
    let effort = json!({"activity_id": "machine_leg_press", "links": {"part_of": {"kind": "session", "id": session}},
        "metrics": {"reps": {"value": 10}, "load": pounds(200)}});
    w.run("log", json!({"kind": "effort", "payload": effort}));
    w.finish(&session);
    w.at("12-10T12:00");
    start(&mut w, "12-10", "example_hotel");
    let now = w.run("workout now", json!({}));
    let press = &now["planned_session"]["blocks"][2]["efforts"][0];
    assert_eq!((&press["weight"]["why"], press["metrics"].get("load")), (&json!("first"), None));
    assert_eq!(w.day("12-10")["location_id"], "example_hotel");
}

#[test]
fn the_workout_in_progress_says_what_the_plan_had() {
    let mut w = weeks();
    w.on_day("12-07", "change", json!({"id": "squat", "rounds": 5}));
    w.start("12-07");
    w.run("workout remove", json!({"id": "curl"}));
    let now = w.run("workout now", json!({}));
    let blocks = |v: &Value| {
        v["blocks"].as_array().unwrap().iter().map(|b| (b["id"].clone(), b["rounds"].clone())).collect::<Vec<_>>()
    };
    assert_eq!(blocks(&now["planned_session"]), [(json!("squat"), json!(5))]);
    assert_eq!(blocks(&now["in_plan"]), [(json!("squat"), json!(3)), (json!("curl"), json!(3))]);
}
