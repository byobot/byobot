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
        let payload = json!({"status": "in_progress", "links": {"answers": {"kind": "planned_session", "id": id}}});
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
