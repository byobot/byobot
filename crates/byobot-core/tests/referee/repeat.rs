//! The newest plan repeating week after week, on made-up weeks. December 7, 2026 is a Monday.

use byobot_core::store::{Options, Store};
use byobot_core::sync;
use byobot_core::table::{self, command_named};
use byobot_core::time::{Moment, parse};
use serde_json::{Value, json};

use crate::world::{Scratch, Shared};

const PLAN: &str = "01a2147e-0000-7000-8000-0000000000b1";
const NEWER: &str = "01a2147e-0000-7000-8000-0000000000b2";

struct Weeks {
    store: Store,
    clock: Shared<Moment>,
    dir: Scratch,
}

fn moment(at: &str) -> Moment {
    parse(&format!("2026-{at}:00-05:00")).unwrap().moment().unwrap()
}

/// `12-07` as the day in a plan written in 2026, or `2027-01-04` as it is.
fn date(day: &str) -> String {
    if day.len() == 5 { format!("2026-{day}") } else { day.into() }
}

fn open(dir: &Scratch, name: &str, clock: &Shared<Moment>) -> Store {
    let clock = clock.clone();
    dir.open(name, Options { wall: Box::new(move || clock.get()), ..Options::new().unwrap() })
}

/// The person lives in New York and `plan` starts on December 7. It's noon on Sunday, December 6.
fn weeks() -> Weeks {
    let (dir, clock) = (Scratch::new(), Shared::new(moment("12-06T12:00")));
    let mut w = Weeks { store: open(&dir, "a", &clock), clock, dir };
    w.run("log", json!({"kind": "setting", "id": "home_zone", "payload": {"value": "America/New_York"}}));
    w.plan(PLAN, "12-07");
    w
}

/// A plan of one week: legs on Monday and a run on Thursday.
fn a_week() -> Weeks {
    let mut w = weeks();
    w.sessions(PLAN, &["12-07 legs", "12-10 run"]);
    w
}

impl Weeks {
    fn run_as(&mut self, actor: Value, name: &str, args: Value) -> Value {
        command_named(name).unwrap().run(&mut self.store, &actor, args.as_object().unwrap().clone()).unwrap()
    }

    fn run(&mut self, name: &str, args: Value) -> Value {
        self.run_as(json!({"kind": "agent", "id": "Example coach"}), name, args)
    }

    fn plan(&mut self, id: &str, starts: &str) {
        self.run(
            "log",
            json!({"kind": "plan", "id": id, "payload": {"name": "Legs and lungs", "starts_on": date(starts)}}),
        );
    }

    /// Log each `day name` as a session of `plan`, one at a time, as an agent does.
    fn sessions(&mut self, plan: &str, days: &[&str]) {
        for day in days {
            let (day, name) = day.split_once(' ').unwrap();
            let start = date(day);
            let end = day_after(&start);
            let effort = match name {
                "run" => json!({"activity_id": "treadmill_run", "metrics": {"duration": {"value": 20, "unit": "min"}}}),
                _ => json!({"activity_id": "goblet_squat", "metrics": {"load": {"value": 20, "unit": "kg"}}}),
            };
            let payload = json!({"name": name, "links": {"part_of": {"kind": "plan", "id": plan}},
                "time": {"start": format!("{start}T00:00:00"), "end": format!("{end}T00:00:00")},
                "blocks": [{"rounds": 3, "efforts": [effort]}]});
            self.run("log", json!({"kind": "planned_session", "payload": payload}));
        }
    }

    /// The clock reads `at`, and someone opens the app or asks their agent something.
    fn at(&mut self, at: &str) -> Vec<String> {
        self.clock.set(moment(at));
        self.shown()
    }

    /// What's planned, as `day name`.
    fn shown(&mut self) -> Vec<String> {
        let out = self.run("list", json!({"kind": "planned_session"}));
        let mut days: Vec<String> = out["items"].as_array().unwrap().iter().map(day_name).collect();
        days.sort();
        days
    }

    fn id(&mut self, day: &str) -> String {
        let out = self.run("list", json!({"kind": "planned_session"}));
        let found = out["items"].as_array().unwrap().iter().find(|i| day_name(i) == day);
        found.unwrap_or_else(|| panic!("no {day}"))["id"].as_str().unwrap().into()
    }

    fn remove(&mut self, day: &str) {
        let id = self.id(day);
        self.run("remove", json!({"kind": "planned_session", "id": id}));
    }

    fn edit(&mut self, day: &str, patch: Value) {
        let id = self.id(day);
        self.run("edit", json!({"kind": "planned_session", "id": id, "patch": patch}));
    }

    fn move_to(&mut self, day: &str, to: &str) {
        let (start, end) = (date(to), day_after(&date(to)));
        self.edit(day, json!({"time": {"start": format!("{start}T00:00:00"), "end": format!("{end}T00:00:00")}}));
    }

    fn end_plan(&mut self, on: Value) {
        self.run("edit", json!({"kind": "plan", "id": PLAN, "patch": {"ends_on": on}}));
    }

    fn start(&mut self, day: &str, status: &str) {
        let id = self.id(day);
        let payload = json!({"status": status, "links": {"answers": {"kind": "planned_session", "id": id}}});
        self.run("log", json!({"kind": "session", "payload": payload}));
    }

    fn load(&mut self, day: &str) -> Value {
        let id = self.id(day);
        let out = self.run("list", json!({"kind": "planned_session", "id": id, "detail": "payload"}));
        out["items"][0]["payload"]["blocks"][0]["efforts"][0]["metrics"]["load"]["value"].clone()
    }

    fn set_load(&mut self, day: &str, kg: i64) {
        let id = self.id(day);
        let out = self.run("list", json!({"kind": "planned_session", "id": id, "detail": "payload"}));
        let effort = &out["items"][0]["payload"]["blocks"][0]["efforts"][0]["id"];
        let targets = json!({"load": {"value": kg, "unit": "kg"}});
        self.run("workout change", json!({"planned_session": id, "id": effort, "targets": targets}));
    }
}

fn day_after(day: &str) -> String {
    let day = byobot_core::time::date(day).unwrap();
    day.tomorrow().unwrap().to_string()
}

fn day_name(item: &Value) -> String {
    let day = item["local_date"].as_str().unwrap();
    format!("{} {}", day.strip_prefix("2026-").unwrap_or(day), item["name"].as_str().unwrap())
}

#[test]
fn each_session_comes_back_a_week_later_on_its_day() {
    let mut w = a_week();
    assert_eq!(w.at("12-06T18:00"), ["12-07 legs", "12-10 run"], "nothing is due yet");
    assert_eq!(w.at("12-07T07:00"), ["12-07 legs", "12-10 run", "12-14 legs"]);
    assert_eq!(w.at("12-10T07:00")[3..], ["12-17 run"], "cardio as well as lifting");
    w.at("12-14T07:00");
    assert_eq!(w.at("12-17T07:00")[4..], ["12-21 legs", "12-24 run"]);
    assert_eq!(w.shown().len(), 6, "asking again adds nothing");
}

#[test]
fn a_copy_holds_the_whole_session_with_ids_and_a_day_of_its_own() {
    let mut w = weeks();
    w.plan(NEWER, "2027-03-08");
    w.clock.set(Moment { micros: moment("12-06T12:00").micros + 92 * 86_400_000_000, ..moment("12-06T12:00") });
    w.sessions(NEWER, &["2027-03-08 legs"]);
    w.edit("2027-03-08 legs", json!({"notes": "Slow", "status": "skipped"}));
    w.clock.set(Moment { micros: w.clock.get().micros + 86_400_000_000, ..w.clock.get() });
    let from = w.id("2027-03-08 legs");
    let id = w.id("2027-03-15 legs");
    let out = w.run("list", json!({"kind": "planned_session", "id": id, "detail": "payload"}));
    let copy = &out["items"][0]["payload"];
    let time = json!({"start": "2027-03-15T00:00:00.000-04:00", "end": "2027-03-16T00:00:00.000-04:00"});
    assert_eq!(copy["time"], time, "midnight where they live, after the clocks changed");
    assert_eq!((&copy["notes"], copy.get("status")), (&json!("Slow"), None), "skipped once, planned again");
    assert_eq!(copy["blocks"][0]["id"], format!("{id}.0"));
    assert_ne!(copy["blocks"][0]["efforts"][0]["id"], format!("{from}.0.0"));
    let versions = w.run("versions", json!({"kind": "planned_session", "id": id}));
    assert_eq!(versions["versions"][0]["actor"], json!({"kind": "agent", "id": "byobot"}));
}

#[test]
fn a_missed_session_still_comes_back() {
    let mut w = a_week();
    assert_eq!(w.at("12-09T07:00"), ["12-07 legs", "12-10 run", "12-14 legs"]);
}

#[test]
fn after_weeks_away_the_plan_picks_up_from_today() {
    let mut w = a_week();
    assert_eq!(w.at("12-23T07:00"), ["12-07 legs", "12-10 run", "12-24 run", "12-28 legs"]);
    let mut w = a_week();
    assert_eq!(w.at("12-21T07:00"), ["12-07 legs", "12-10 run", "12-21 legs", "12-24 run"], "today is not too late");
}

#[test]
fn a_session_started_early_comes_back_a_week_after_its_own_day() {
    let mut w = a_week();
    w.at("12-08T07:00");
    w.start("12-10 run", "completed");
    assert_eq!(w.shown(), ["12-07 legs", "12-10 run", "12-14 legs", "12-17 run"]);
}

#[test]
fn a_change_before_the_day_carries_on_and_one_on_the_day_does_not() {
    let mut w = a_week();
    w.set_load("12-07 legs", 25);
    w.at("12-07T07:00");
    w.set_load("12-07 legs", 10);
    w.move_to("12-07 legs", "12-08");
    assert_eq!(w.at("12-08T20:00"), ["12-08 legs", "12-10 run", "12-14 legs"]);
    assert_eq!(w.load("12-14 legs"), 25);
    w.set_load("12-14 legs", 30);
    w.at("12-14T07:00");
    assert_eq!(w.load("12-21 legs"), 30, "the weight set for the next time is the one that repeats");
}

#[test]
fn changes_kept_at_the_end_of_a_workout_go_on_the_next_one() {
    let mut w = a_week();
    w.at("12-07T07:00");
    w.start("12-07 legs", "in_progress");
    w.set_load("12-07 legs", 40);
    w.run("workout keep", json!({}));
    assert_eq!(w.load("12-14 legs"), 40);
}

#[test]
fn a_session_taken_out_stays_out() {
    let mut w = a_week();
    w.at("12-10T07:00");
    w.remove("12-17 run");
    assert_eq!(w.at("12-18T07:00"), ["12-07 legs", "12-10 run", "12-14 legs", "12-21 legs"]);
    assert_eq!(w.at("12-22T07:00").last().unwrap(), "12-28 legs");
}

#[test]
fn an_app_that_calls_itself_byobot_removes_a_copy_like_any_other() {
    let mut w = a_week();
    w.at("12-07T07:00");
    let id = w.id("12-14 legs");
    let args = json!({"kind": "planned_session", "id": id});
    w.run_as(json!({"kind": "agent", "id": "byobot"}), "remove", args);
    assert_eq!(w.shown(), ["12-07 legs", "12-10 run"]);
}

#[test]
fn a_session_taken_out_on_its_day_is_back_the_week_after() {
    let mut w = a_week();
    w.at("12-07T07:00");
    w.remove("12-07 legs");
    w.at("12-10T07:00");
    assert_eq!(w.at("12-14T07:00"), ["12-10 run", "12-14 legs", "12-17 run", "12-21 legs"]);
}

#[test]
fn a_week_off_is_each_session_moved_a_week_on() {
    let mut w = a_week();
    w.at("12-10T07:00");
    w.move_to("12-14 legs", "12-21");
    w.move_to("12-17 run", "12-24");
    assert_eq!(w.at("12-24T07:00"), ["12-07 legs", "12-10 run", "12-21 legs", "12-24 run", "12-28 legs", "12-31 run"]);
}

#[test]
fn weeks_written_out_are_left_as_written_and_the_last_repeats() {
    let mut w = weeks();
    w.sessions(PLAN, &["12-07 legs", "12-10 run", "12-15 legs", "12-18 run"]);
    assert_eq!(w.at("12-14T07:00"), ["12-07 legs", "12-10 run", "12-15 legs", "12-18 run"]);
    assert_eq!(w.at("12-18T07:00")[4..], ["12-22 legs", "12-25 run"]);
}

#[test]
fn taking_out_or_moving_a_written_session_does_not_bring_back_the_week_before() {
    let mut w = weeks();
    w.sessions(PLAN, &["12-07 legs", "12-10 run", "12-14 legs", "12-17 run"]);
    w.at("12-11T07:00");
    w.remove("12-17 run");
    assert_eq!(w.at("12-12T07:00"), ["12-07 legs", "12-10 run", "12-14 legs"]);
    w.move_to("12-14 legs", "12-13");
    assert_eq!(w.at("12-14T07:00"), ["12-07 legs", "12-10 run", "12-13 legs", "12-20 legs"]);
}

#[test]
fn a_plan_written_again_from_scratch_repeats() {
    let mut w = weeks();
    w.sessions(PLAN, &["12-07 legs", "12-14 legs", "12-21 legs"]);
    for day in ["12-07 legs", "12-14 legs", "12-21 legs"] {
        w.remove(day);
    }
    w.sessions(PLAN, &["12-07 run"]);
    assert_eq!(w.at("12-08T07:00"), ["12-07 run", "12-14 run"]);
}

#[test]
fn a_week_that_starts_midweek_repeats_whole() {
    let mut w = weeks();
    w.sessions(PLAN, &["12-09 legs", "12-11 run", "12-14 legs"]);
    w.at("12-09T07:00");
    w.at("12-11T07:00");
    assert_eq!(w.at("12-14T07:00")[3..], ["12-16 legs", "12-18 run", "12-21 legs"]);
}

#[test]
fn a_session_added_to_the_plan_repeats_beside_the_rest() {
    let mut w = a_week();
    w.at("12-08T07:00");
    w.sessions(PLAN, &["12-19 run", "2027-01-09 race"]);
    assert_eq!(w.at("12-10T07:00")[2..], ["12-14 legs", "12-17 run", "12-19 run", "2027-01-09 race"]);
    w.at("12-14T07:00");
    w.at("12-17T07:00");
    assert_eq!(w.at("12-19T07:00")[5..], ["12-21 legs", "12-24 run", "12-26 run", "2027-01-09 race"]);
}

#[test]
fn it_waits_while_a_plan_is_being_written() {
    let mut w = weeks();
    w.clock.set(moment("12-07T07:00"));
    w.sessions(PLAN, &["12-07 legs", "12-10 run", "12-14 legs"]);
    assert_eq!(w.at("12-07T07:59"), ["12-07 legs", "12-10 run", "12-14 legs"]);
    assert_eq!(w.at("12-07T08:00"), ["12-07 legs", "12-10 run", "12-14 legs"]);

    let mut w = weeks();
    w.clock.set(moment("12-07T07:00"));
    w.sessions(PLAN, &["12-07 legs"]);
    assert_eq!(w.at("12-07T07:59"), ["12-07 legs"]);
    assert_eq!(w.at("12-07T08:00"), ["12-07 legs", "12-14 legs"]);

    let mut w = weeks();
    w.clock.set(moment("12-07T07:00"));
    w.sessions(PLAN, &["12-07 legs"]);
    w.start("12-07 legs", "in_progress");
    assert_eq!(w.shown(), ["12-07 legs", "12-14 legs"], "a workout under way isn't kept waiting");
}

#[test]
fn a_plan_repeats_up_to_its_last_day() {
    let mut w = a_week();
    w.end_plan(json!("2026-12-15"));
    assert_eq!(w.at("12-10T07:00"), ["12-07 legs", "12-10 run", "12-14 legs"]);
    assert_eq!(w.at("12-20T07:00"), ["12-07 legs", "12-10 run", "12-14 legs"]);
}

#[test]
fn ending_a_plan_takes_back_what_was_repeated_past_its_end_and_nothing_else() {
    let mut w = a_week();
    w.sessions(PLAN, &["12-19 run"]);
    w.at("12-10T07:00");
    w.set_load("12-14 legs", 30);
    w.end_plan(json!("2026-12-10"));
    assert_eq!(w.shown(), ["12-07 legs", "12-10 run", "12-19 run"]);
    w.end_plan(json!(null));
    assert_eq!(w.shown(), ["12-07 legs", "12-10 run", "12-14 legs", "12-17 run", "12-19 run"], "it goes on again");
    w.run("remove", json!({"kind": "plan", "id": PLAN}));
    assert_eq!(w.shown(), ["12-07 legs", "12-10 run", "12-19 run"]);
}

#[test]
fn a_newer_plan_takes_over_from_the_day_it_starts() {
    let mut w = a_week();
    w.at("12-10T07:00");
    w.plan(NEWER, "12-15");
    w.sessions(NEWER, &["12-16 run"]);
    assert_eq!(w.shown(), ["12-07 legs", "12-10 run", "12-14 legs", "12-16 run"]);
    assert_eq!(w.at("12-16T07:00")[3..], ["12-16 run", "12-23 run"]);
}

#[test]
fn of_two_plans_that_start_together_the_later_written_repeats() {
    let mut w = a_week();
    w.plan("01a2147e-0000-7000-8000-000000000001", "12-07");
    w.sessions("01a2147e-0000-7000-8000-000000000001", &["12-08 run"]);
    assert_eq!(w.at("12-10T07:00"), ["12-07 legs", "12-08 run", "12-10 run", "12-15 run"]);
}

#[test]
fn a_session_outside_a_plan_happens_once() {
    let mut w = a_week();
    w.edit("12-10 run", json!({"links": null}));
    assert_eq!(w.at("12-10T07:00"), ["12-07 legs", "12-10 run", "12-14 legs"]);
}

#[test]
fn a_review_marks_a_repeated_session_until_someone_changes_more_than_a_note() {
    let mut w = a_week();
    w.at("12-10T07:00");
    let marks = |w: &mut Weeks| -> Vec<bool> {
        let out = w.run("review", json!({}));
        out["upcoming"].as_array().unwrap().iter().map(|p| p["repeated"] == true).collect()
    };
    assert_eq!(marks(&mut w), [false, true, true]);
    let id = w.id("12-14 legs");
    w.run("workout change", json!({"planned_session": id, "id": format!("{id}.0.0"), "notes": "Slow down"}));
    assert_eq!(marks(&mut w), [false, true, true], "its numbers are still those of the week before");
    w.set_load("12-14 legs", 30);
    assert_eq!(marks(&mut w), [false, false, true]);
}

#[test]
fn a_phone_gets_the_copies_from_its_server_and_makes_none() {
    let mut w = a_week();
    let mut phone = open(&w.dir, "phone", &w.clock);
    let sync = |w: &mut Weeks, phone: &mut Store| loop {
        let answer = table::serve(&mut w.store, &sync::request(phone, 500).unwrap(), 500).unwrap();
        if sync::apply(phone, &answer).unwrap() == (sync::Applied::Synced { more: false }) {
            break;
        }
    };
    sync(&mut w, &mut phone);
    w.clock.set(moment("12-07T07:00"));
    let list = |phone: &mut Store| {
        let args = json!({"kind": "planned_session"}).as_object().unwrap().clone();
        let out = command_named("list").unwrap().run(phone, &json!({"kind": "human", "id": "me"}), args).unwrap();
        out["count"].clone()
    };
    assert_eq!(list(&mut phone), 2);
    sync(&mut w, &mut phone);
    assert_eq!(list(&mut phone), 3, "the server repeats before it answers");
}

#[test]
fn two_programs_on_one_store_make_each_copy_once() {
    let mut w = a_week();
    let mut other = open(&w.dir, "a", &w.clock);
    w.at("12-07T07:00");
    let status = command_named("status").unwrap();
    status.run(&mut other, &json!({"kind": "human", "id": "me"}), serde_json::Map::new()).unwrap();
    assert_eq!(w.shown(), ["12-07 legs", "12-10 run", "12-14 legs"]);
    assert!(w.store.conflicts("", "").unwrap().is_empty());
}

#[test]
fn an_id_of_a_copy_is_refused_for_a_new_session() {
    let mut w = a_week();
    w.at("12-07T07:00");
    let id = w.id("12-14 legs");
    let payload = json!({"name": "legs", "time": {"start": "2026-12-20T00:00:00"},
        "blocks": [{"efforts": [{"activity_id": "goblet_squat"}]}]});
    let args = json!({"kind": "planned_session", "id": id, "payload": payload});
    let log = command_named("log").unwrap();
    let e = log.run(&mut w.store, &json!({"kind": "human", "id": "me"}), args.as_object().unwrap().clone());
    assert!(e.unwrap_err().to_string().contains("leave the id out"));
}
