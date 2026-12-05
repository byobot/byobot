//! The authoring commands' own rules: what each refuses and what it writes.

use std::path::PathBuf;
use std::sync::Arc;

use byobot_core::commands::{self, New};
use byobot_core::contract::{Contract, REGISTRY};
use byobot_core::error::Error;
use byobot_core::library::Library;
use byobot_core::store::{Change, MAX_PREV, Outcome, Store};
use byobot_core::table::command_named;
use byobot_core::time::Moment;
use byobot_core::{reads, sources};
use serde_json::{Map, Value, json};

const P: &str = "01a2147e-0000-7000-8000-000000000001";
const NOW: i64 = 1_772_463_600_000_000; // 2026-03-02T15:00:00Z

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("byobot-commands-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }

    fn open(&self, name: &str) -> Store {
        let wall = Box::new(|| Moment { micros: NOW, offset_minutes: -300 });
        let contract = Arc::new(Contract::new(serde_json::from_str(REGISTRY).unwrap()).unwrap());
        let path = self.0.join(format!("{name}.db"));
        Store::open(&path, contract, Library::shipped(), Some(name), wall, None).unwrap()
    }

    /// `name`'s store, opened by a byobot that ships effort at version 2.
    fn reopen_with_effort_v2(&self, name: &str) -> Store {
        let mut registry: Value = serde_json::from_str(REGISTRY).unwrap();
        registry["kinds"]["effort"]["version"] = json!(2);
        let wall = Box::new(|| Moment { micros: NOW, offset_minutes: -300 });
        let contract = Arc::new(Contract::new(registry).unwrap());
        Store::open(&self.0.join(format!("{name}.db")), contract, Library::shipped(), Some(name), wall, None).unwrap()
    }

    /// A second install of `of`'s store.
    fn peer(&self, of: &Store, name: &str) -> Store {
        let mut store = self.open(name);
        let key: String = of.store_key().iter().map(|b| format!("{b:02x}")).collect();
        store.adopt(&of.store_id(), &key).unwrap();
        store
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn me() -> Value {
    json!({"kind": "human", "id": "me"})
}

fn new(kind: &str, id: Option<&str>, payload: Value) -> New {
    New { kind: kind.into(), id: id.map(String::from), payload }
}

fn effort(reps: i64) -> Value {
    json!({"activity_id": "barbell_back_squat", "time": {"start": "2026-03-02T10:00:00-05:00"},
        "metrics": {"reps": {"value": reps}}})
}

fn log(s: &mut Store, kind: &str, id: Option<&str>, payload: Value) -> Value {
    commands::log(s, &me(), &[new(kind, id, payload)]).unwrap().remove(0)
}

fn rid(event: &Value) -> String {
    event["record"]["id"].as_str().unwrap().to_string()
}

fn invalid<T: std::fmt::Debug>(r: Result<T, Error>) -> String {
    match r {
        Err(Error::Invalid(m)) => m,
        other => panic!("not refused as invalid: {other:?}"),
    }
}

fn sync(a: &mut Store, b: &mut Store) {
    let (from_a, from_b) = (a.events(0).unwrap(), b.events(0).unwrap());
    a.accept_many(&from_b).unwrap();
    b.accept_many(&from_a).unwrap();
}

/// A WHOOP workout; its source record's id.
fn workout(s: &mut Store) -> String {
    let w = json!({"id": "w1", "start": "2026-03-02T15:00:00Z", "end": "2026-03-02T16:00:00Z",
        "timezone_offset": "-05:00", "sport_name": "weightlifting", "updated_at": "2026-03-02T17:00:00Z",
        "score_state": "SCORED", "score": {"strain": 9.5}});
    sources::ingest(s, "whoop", &[("workout".into(), "w1".into(), w)], &[]).unwrap();
    let (record, _) = s.records("source_record").unwrap().remove(0);
    record.id
}

#[test]
fn only_authored_kinds_are_logged_by_hand() {
    let d = Scratch::new("authored");
    let mut s = d.open("a");
    let m = invalid(commands::log(&mut s, &me(), &[new("source_record", None, json!({}))]));
    assert!(m == "source_record isn't written by hand", "{m}");
    let m = invalid(commands::edit(&mut s, &me(), "overlay", "x", &json!({})));
    assert_eq!(m, "overlay isn't written by hand");
}

#[test]
fn an_activity_is_the_librarys_or_your_own() {
    let d = Scratch::new("activity");
    let mut s = d.open("a");
    let m = invalid(commands::log(&mut s, &me(), &[new("activity", Some("rowing_thing"), json!({"name": "Thing"}))]));
    assert!(m.contains("x.rowing_thing"), "{m}");
    log(&mut s, "activity", Some("x.rowing_thing"), json!({"name": "Thing"}));
    log(&mut s, "activity", Some("ab_wheel"), json!({"name": "Ab wheel, mine"}));
    log(&mut s, "location", Some("ab_wheel"), json!({"name": "Same id, other kind"}));
    commands::remove(&mut s, &me(), "location", "ab_wheel", None).unwrap();
    commands::remove(&mut s, &me(), "activity", "ab_wheel", None).unwrap();
    let source = "SELECT source FROM activities WHERE id = 'ab_wheel'";
    let conn = rusqlite::Connection::open(d.0.join("a.db")).unwrap();
    assert_eq!(conn.query_row(source, [], |r| r.get::<_, String>(0)).unwrap(), "library");
}

#[test]
fn one_log_writes_a_record_once() {
    let d = Scratch::new("twice");
    let mut s = d.open("a");
    let twice = [new("location", Some("home"), json!({"name": "Home"})), new("location", Some("home"), json!({}))];
    assert!(invalid(commands::log(&mut s, &me(), &twice)).contains("twice"));
    assert!(s.is_empty().unwrap());
}

#[test]
fn a_null_setting_is_written_here_and_taken_from_a_peer() {
    let d = Scratch::new("null_setting");
    let mut a = d.open("a");
    let mut b = d.peer(&a, "b");
    log(&mut a, "effort", None, effort(5));
    log(&mut a, "setting", Some("equipment"), json!({"value": null}));
    log(&mut a, "setting", Some("current_location"), json!({"value": null}));
    sync(&mut a, &mut b);
    assert_eq!((b.records("effort").unwrap().len(), b.records("setting").unwrap().len()), (1, 2));
    let rows = b.rows("SELECT value FROM settings", &[]).unwrap();
    assert!(rows.iter().all(|r| r[0].1 == rusqlite::types::Value::Text("null".into())), "{rows:?}");
}

#[test]
fn times_without_an_offset_take_the_home_zone() {
    let d = Scratch::new("zone");
    let mut s = d.open("a");
    let time = json!({"start": "2026-03-02T10:00:00", "end": "2026-03-02T11:00:00"});
    let before = log(&mut s, "session", None, json!({"name": "Before"}));
    log(&mut s, "setting", Some("home_zone"), json!({"value": "America/New_York"}));
    let after = log(&mut s, "session", None, json!({"name": "After", "time": time}));
    assert_eq!(
        after["payload"]["time"],
        json!({"start": "2026-03-02T10:00:00.000-05:00", "end": "2026-03-02T11:00:00.000-05:00"})
    );
    let edited = commands::edit(&mut s, &me(), "session", &rid(&before), &json!({"time": time})).unwrap();
    assert_eq!(edited["payload"]["time"], after["payload"]["time"]);
}

#[test]
fn a_home_zone_naming_no_zone_is_refused_and_never_falls_back() {
    let d = Scratch::new("bad_zone");
    let mut s = d.open("a");
    let refused = commands::log(&mut s, &me(), &[new("setting", Some("home_zone"), json!({"value": "Europe/Pariss"}))]);
    assert_eq!(invalid(refused), "Europe/Pariss isn't a time zone; use an IANA name such as America/New_York");
    let delivered = Change {
        kind: "setting".into(),
        id: "home_zone".into(),
        op: "put".into(),
        payload: Some(json!({"value": "Europe/Pariss"})),
        ..Change::default()
    };
    s.write(&me(), &[delivered]).unwrap();
    let local = json!({"name": "Run", "time": {"start": "2026-03-02T10:00:00"}});
    let refused = commands::log(&mut s, &me(), &[new("session", None, local)]);
    assert!(invalid(refused).starts_with("home_zone Europe/Pariss isn't a time zone"));
}

#[test]
fn a_timed_record_without_a_time_is_now() {
    let d = Scratch::new("now");
    let mut s = d.open("a");
    let e =
        log(&mut s, "effort", None, json!({"activity_id": "barbell_back_squat", "metrics": {"reps": {"value": 5}}}));
    assert_eq!(e["payload"]["time"], json!({"start": "2026-03-02T10:00:00.000-05:00"}));
    let o = log(&mut s, "observation", None, json!({"code": "body_mass", "value": 80, "unit": "kg"}));
    assert_eq!(o["payload"]["modality"], "self_reported");
    let l = log(&mut s, "location", Some("home"), json!({"name": "Home"}));
    assert!(l["payload"].get("time").is_none(), "only sessions, efforts and observations are timed");
}

#[test]
fn a_log_names_no_version_and_an_edit_names_the_one_it_read() {
    let d = Scratch::new("prev");
    let mut s = d.open("a");
    let first = log(&mut s, "effort", None, effort(5));
    assert_eq!(first["prev"], json!([]));
    let second = commands::edit(&mut s, &me(), "effort", &rid(&first), &json!({"notes": "easy"})).unwrap();
    assert_eq!(second["prev"], json!([first["id"]]));
    assert_eq!(second["payload"]["metrics"], first["payload"]["metrics"]);
}

#[test]
fn a_write_may_name_at_most_max_prev_versions() {
    let d = Scratch::new("max-prev");
    let mut s = d.open("a");
    let first = log(&mut s, "effort", None, effort(5));
    let names = |n: usize| (0..n).map(|i| format!("019aa000-0000-7000-8000-{i:012x}")).collect::<Vec<_>>();
    let change = |n| Change {
        kind: "effort".into(),
        id: rid(&first),
        op: "put".into(),
        payload: Some(effort(6)),
        prev: Some(names(n)),
        ..Change::default()
    };
    assert!(
        matches!(s.write(&me(), &[change(MAX_PREV + 1)]), Err(Error::Conflict(m)) if m.contains("resolve some first"))
    );
    s.write(&me(), &[change(MAX_PREV)]).unwrap();
}

#[test]
fn an_edit_keeps_what_the_registry_refuses_but_adds_nothing_new() {
    let d = Scratch::new("held");
    let mut s = d.open("a");
    let mut payload = effort(5);
    payload["metrics"]["future_code"] = json!({"value": 1});
    let change =
        Change { kind: "effort".into(), id: P.into(), op: "put".into(), payload: Some(payload), ..Change::default() };
    s.write(&me(), &[change]).unwrap();
    commands::edit(&mut s, &me(), "effort", P, &json!({"notes": "easy"})).unwrap();
    let patch = json!({"metrics": {"another_code": {"value": 1}}});
    assert!(invalid(commands::edit(&mut s, &me(), "effort", P, &patch)).contains("unknown code another_code"));
}

#[test]
fn a_planned_session_gets_ids_for_its_parts() {
    let d = Scratch::new("parts");
    let mut s = d.open("a");
    let plan = json!({"scheduled_on": "2026-03-04", "name": "Legs",
        "blocks": [{"efforts": [{"activity_id": "barbell_back_squat"}, {"activity_id": "ab_wheel"}]}]});
    let e = log(&mut s, "planned_session", Some(P), plan);
    assert_eq!(e["payload"]["blocks"][0]["id"], format!("{P}.0"));
    let ids: Vec<_> =
        e["payload"]["blocks"][0]["efforts"].as_array().unwrap().iter().map(|e| e["id"].clone()).collect();
    assert_eq!(ids, [json!(format!("{P}.0.0")), json!(format!("{P}.0.1"))]);
}

#[test]
fn a_correction_merges_and_is_refused_when_it_would_run_backwards() {
    let d = Scratch::new("correct");
    let mut s = d.open("a");
    let target = workout(&mut s);
    let fields = |v: Value| v.as_object().unwrap().clone();
    let m = invalid(commands::correct(
        &mut s,
        &me(),
        &target,
        &fields(json!({"time": {"start": "2026-03-02T12:00:00-05:00"}})),
    ));
    assert!(m.contains("end before it starts"), "{m}");
    let m = invalid(commands::correct(
        &mut s,
        &me(),
        &target,
        &fields(json!({"time": {"end": "2026-03-02T09:00:00-05:00"}})),
    ));
    assert!(m.contains("end before it starts"), "{m}");
    let both = json!({"time": {"start": "2026-03-02T12:00:00-05:00", "end": "2026-03-02T13:00:00-05:00"}});
    commands::correct(&mut s, &me(), &target, &fields(both.clone())).unwrap();
    let later = commands::correct(&mut s, &me(), &target, &fields(json!({"notes": "felt good"}))).unwrap();
    assert_eq!(later["payload"]["fields"], json!({"time": both["time"], "notes": "felt good"}));
    let m = invalid(commands::correct(&mut s, &me(), &target, &fields(json!({"time": null, "notes": null}))));
    assert!(m.contains("nothing left to correct"), "{m}");
}

#[test]
fn a_corrected_time_may_end_as_it_starts_but_never_before() {
    let d = Scratch::new("instant");
    let mut s = d.open("a");
    let fields = |v: Value| v.as_object().unwrap().clone();
    let target = workout(&mut s);
    let instant = json!({"time": {"start": "2026-03-02T11:00:00-05:00"}});
    commands::correct(&mut s, &me(), &target, &fields(instant)).unwrap();
    let cycle = json!({"id": "c1", "start": "2026-03-02T05:00:00Z", "timezone_offset": "-05:00",
        "updated_at": "2026-03-02T17:00:00Z", "score_state": "SCORED", "score": {"strain": 9.5}});
    sources::ingest(&mut s, "whoop", &[("cycle".into(), "c1".into(), cycle)], &[]).unwrap();
    let (record, _) = s.records("source_record").unwrap().into_iter().find(|(r, _)| r.id != target).unwrap();
    let backwards = json!({"time": {"start": "2026-03-02T12:00:00-05:00", "end": "2026-03-02T09:00:00-05:00"}});
    let m = invalid(commands::correct(&mut s, &me(), &record.id, &fields(backwards)));
    assert!(m.contains("end before it starts"), "{m}");
}

#[test]
fn an_exclusion_keeps_its_notes_only_when_there_are_some() {
    let d = Scratch::new("exclude");
    let mut s = d.open("a");
    let target = workout(&mut s);
    let e = commands::exclude(&mut s, &me(), &target, Some("")).unwrap();
    assert!(e["payload"].get("notes").is_none());
    let e = commands::exclude(&mut s, &me(), &target, Some("a duplicate")).unwrap();
    assert_eq!(e["payload"]["notes"], "a duplicate");
}

#[test]
fn only_authored_kinds_and_overlays_are_removed() {
    let d = Scratch::new("remove");
    let mut s = d.open("a");
    let target = workout(&mut s);
    let m = invalid(commands::remove(&mut s, &me(), "source_record", &target, None));
    assert!(m.contains("isn't removed by hand"), "{m}");
    let overlay = commands::exclude(&mut s, &me(), &target, None).unwrap();
    let gone = commands::remove(&mut s, &me(), "overlay", &rid(&overlay), Some("changed my mind")).unwrap();
    assert_eq!((gone["op"].as_str(), &gone["payload"]), (Some("retract"), &json!({"reason": "changed my mind"})));
}

#[test]
fn what_can_be_erased() {
    let d = Scratch::new("erase");
    let mut s = d.open("a");
    log(&mut s, "setting", Some("home_zone"), json!({"value": "America/New_York"}));
    log(&mut s, "activity", Some("ab_wheel"), json!({"name": "Mine"}));
    assert!(
        invalid(commands::erase(&mut s, &me(), "setting", "home_zone", false)).contains("a setting can't be erased")
    );
    assert!(invalid(commands::erase(&mut s, &me(), "activity", "ab_wheel", false)).contains("library activity"));
    let target = workout(&mut s);
    let overlay = commands::exclude(&mut s, &me(), &target, None).unwrap();
    assert!(invalid(commands::erase(&mut s, &me(), "overlay", &rid(&overlay), false)).contains("on its own"));
    let e = log(&mut s, "effort", None, effort(5));
    assert!(invalid(commands::erase(&mut s, &me(), "effort", &rid(&e), true)).contains("only a session"));
    let erased = commands::erase(&mut s, &me(), "source_record", &target, false).unwrap();
    let ops: Vec<_> =
        erased.iter().map(|e| (e["record"]["kind"].as_str().unwrap(), e["op"].as_str().unwrap())).collect();
    assert_eq!(ops, [("source_record", "erase"), ("overlay", "erase")]);
}

#[test]
fn an_overlay_needs_its_targets() {
    let d = Scratch::new("targets");
    let mut s = d.open("a");
    let missing = |r: Result<Value, Error>| assert!(matches!(r, Err(Error::NotFound(_))), "{r:?}");
    missing(commands::exclude(&mut s, &me(), P, None));
    missing(commands::correct(&mut s, &me(), P, &Map::new()));
    let target = workout(&mut s);
    missing(commands::same_as(&mut s, &me(), &target, "session", P));
    commands::erase(&mut s, &me(), "source_record", &target, false).unwrap();
    let r = commands::exclude(&mut s, &me(), &target, None);
    assert!(matches!(&r, Err(Error::Conflict(m)) if m.ends_with("was erased")), "{r:?}");
}

#[test]
fn an_edit_of_a_conflicted_record_keeps_the_conflict() {
    let d = Scratch::new("conflict");
    let mut a = d.open("a");
    let mut b = d.peer(&a, "b");
    let e = log(&mut a, "effort", None, effort(5));
    sync(&mut a, &mut b);
    commands::edit(&mut a, &me(), "effort", &rid(&e), &json!({"metrics": {"reps": {"value": 6}}})).unwrap();
    commands::edit(&mut b, &me(), "effort", &rid(&e), &json!({"metrics": {"reps": {"value": 7}}})).unwrap();
    sync(&mut a, &mut b);
    commands::edit(&mut a, &me(), "effort", &rid(&e), &json!({"notes": "easy"})).unwrap();
    let conflicts = a.conflicts("effort", &rid(&e)).unwrap();
    let mut reps: Vec<_> = conflicts[0].1.iter().map(|v| v["payload"]["metrics"]["reps"]["value"].clone()).collect();
    reps.sort_by_key(|r| r.as_i64());
    assert_eq!(reps, [json!(6), json!(7)]);
}

#[test]
fn a_removal_keeps_its_reason_only_when_there_is_one() {
    let d = Scratch::new("reason");
    let mut s = d.open("a");
    let e = log(&mut s, "effort", None, effort(5));
    let gone = commands::remove(&mut s, &me(), "effort", &rid(&e), Some("")).unwrap();
    assert_eq!(gone["payload"], json!({}));
    assert!(matches!(commands::remove(&mut s, &me(), "effort", &rid(&e), None), Err(Error::NotFound(_))));
}

#[test]
fn an_edit_checks_only_what_it_newly_names() {
    let d = Scratch::new("kept_refs");
    let mut s = d.open("a");
    log(&mut s, "activity", Some("x.cable_fly"), json!({"name": "Cable fly"}));
    let push = json!({"scheduled_on": "2026-03-04", "name": "Push", "blocks": [{"efforts": [{"activity_id": "x.cable_fly"}]}]});
    log(&mut s, "planned_session", Some(P), push);
    commands::remove(&mut s, &me(), "activity", "x.cable_fly", None).unwrap();
    commands::edit(&mut s, &me(), "planned_session", P, &json!({"name": "Push A"})).unwrap();
    let moved = commands::edit(&mut s, &me(), "planned_session", P, &json!({"location_id": "nowhere"}));
    assert!(matches!(moved, Err(Error::Hinted(m, d)) if m.contains("don't exist") && d[0]["id"] == "nowhere"));
}

#[test]
fn a_new_planned_effort_takes_the_next_unused_id() {
    let d = Scratch::new("unused");
    let mut s = d.open("a");
    let block = |ids: &[&str]| {
        let efforts: Vec<Value> =
            ids.iter().map(|i| json!({"id": format!("{P}.0.{i}"), "activity_id": "ab_wheel"})).collect();
        json!({"scheduled_on": "2026-03-04", "name": "Core", "blocks": [{"efforts": efforts}]})
    };
    log(&mut s, "planned_session", Some(P), block(&["0", "0.2", "0.3"]));
    let mut more = block(&["0", "0.2", "0.3"]);
    more["blocks"][0]["efforts"].as_array_mut().unwrap().insert(0, json!({"activity_id": "barbell_back_squat"}));
    let e = commands::replan(&mut s, &me(), P, more).unwrap();
    assert_eq!(e["payload"]["blocks"][0]["efforts"][0]["id"], format!("{P}.0.0.4"));
}

#[test]
fn undo_writes_a_version_back_at_the_kind_version_it_was_written_in() {
    let d = Scratch::new("kind_version");
    let mut s = d.open("a");
    let first = log(&mut s, "effort", None, effort(5));
    let second = commands::edit(&mut s, &me(), "effort", &rid(&first), &json!({"notes": "easy"})).unwrap();
    drop(s);
    let mut s = d.reopen_with_effort_v2("a");
    let undone = commands::undo(&mut s, &me(), second["id"].as_str().unwrap()).unwrap();
    assert_eq!(undone[0]["kind_version"], 1);
}

#[test]
fn undo_takes_back_only_the_current_version() {
    let d = Scratch::new("undo");
    let mut s = d.open("a");
    let first = log(&mut s, "effort", None, effort(5));
    let second = commands::edit(&mut s, &me(), "effort", &rid(&first), &json!({"notes": "easy"})).unwrap();
    assert!(matches!(commands::undo(&mut s, &me(), first["id"].as_str().unwrap()), Err(Error::Conflict(_))));
    let undone = commands::undo(&mut s, &me(), second["id"].as_str().unwrap()).unwrap();
    assert_eq!((&undone[0]["payload"], &undone[0]["reverts"]), (&first["payload"], &second["id"]));
    assert_eq!(undone[0]["prev"], json!([second["id"]]));
    let retracted = commands::undo(&mut s, &me(), undone[0]["id"].as_str().unwrap()).unwrap();
    assert_eq!(retracted[0]["payload"], second["payload"], "undoing an undo writes the version back");
    let target = workout(&mut s);
    let erased = commands::erase(&mut s, &me(), "source_record", &target, false).unwrap();
    assert!(
        invalid(commands::undo(&mut s, &me(), erased[0]["id"].as_str().unwrap())).contains("can be undone, not erase")
    );
    let put = s.history("source_record", &target).unwrap().remove(0);
    let m = invalid(commands::undo(&mut s, &me(), put["id"].as_str().unwrap()));
    assert!(m.contains("can be undone, not erase") || m.contains("isn't undone by hand"), "{m}");
    assert!(matches!(commands::undo(&mut s, &me(), "no-such-event"), Err(Error::NotFound(_))));
}

#[test]
fn undoing_a_log_retracts_the_record() {
    let d = Scratch::new("undo-log");
    let mut s = d.open("a");
    let first = log(&mut s, "effort", None, effort(5));
    assert!(first.get("batch").is_none(), "a write of one event is no batch");
    let undone = commands::undo(&mut s, &me(), first["id"].as_str().unwrap()).unwrap();
    assert_eq!((undone[0]["op"].as_str(), &undone[0]["payload"]), (Some("retract"), &json!({})));
    assert!(s.current("effort", &rid(&first)).unwrap().is_none());
}

#[test]
fn a_resolve_keeps_the_kind_version_of_the_version_it_picks() {
    let d = Scratch::new("resolve_version");
    let mut a = d.open("a");
    let mut b = d.peer(&a, "b");
    let r = rid(&log(&mut a, "effort", None, effort(5)));
    sync(&mut a, &mut b);
    let six = commands::edit(&mut a, &me(), "effort", &r, &json!({"metrics": {"reps": {"value": 6}}})).unwrap();
    let seven = commands::edit(&mut b, &me(), "effort", &r, &json!({"metrics": {"reps": {"value": 7}}})).unwrap();
    sync(&mut a, &mut b);
    drop(a);
    let mut a = d.reopen_with_effort_v2("a");
    let seen = json!([six["id"], seven["id"]]);
    let kept = commands::resolve(&mut a, &me(), "effort", &r, &six["id"], &seen).unwrap();
    assert_eq!(kept["kind_version"], 1);
}

#[test]
fn a_resolve_names_a_version_it_saw() {
    let d = Scratch::new("resolve");
    let mut a = d.open("a");
    let mut b = d.peer(&a, "b");
    let e = log(&mut a, "effort", None, effort(5));
    let r = rid(&e);
    sync(&mut a, &mut b);
    let six = commands::edit(&mut a, &me(), "effort", &r, &json!({"metrics": {"reps": {"value": 6}}})).unwrap();
    let seven = commands::edit(&mut b, &me(), "effort", &r, &json!({"metrics": {"reps": {"value": 7}}})).unwrap();
    sync(&mut a, &mut b);
    assert!(a.counts().unwrap().contains(&("conflicts", 1)));
    assert!(matches!(
        commands::resolve(&mut a, &me(), "effort", "other", &json!("remove"), &json!([e["id"]])),
        Err(Error::NotFound(_))
    ));
    let both = json!([six["id"], seven["id"]]);
    assert!(invalid(commands::resolve(&mut a, &me(), "effort", &r, &e["id"], &both)).contains("is not a version"));
    assert!(invalid(commands::resolve(&mut a, &me(), "effort", &r, &json!(5), &both)).contains("is not a version"));
    let seen = json!([six["id"]]);
    assert!(invalid(commands::resolve(&mut a, &me(), "effort", &r, &seven["id"], &seen)).contains("you saw"));
    for seen in [json!([]), json!(["nope"]), json!(null)] {
        assert!(invalid(commands::resolve(&mut a, &me(), "effort", &r, &six["id"], &seen)).contains("seen must"));
    }
    let kept = commands::resolve(&mut a, &me(), "effort", &r, &seven["id"], &both).unwrap();
    assert_eq!(kept["payload"], seven["payload"]);
    let mut prev: Vec<_> = kept["prev"].as_array().unwrap().clone();
    prev.sort_by(|x, y| x.as_str().cmp(&y.as_str()));
    let mut both = vec![six["id"].clone(), seven["id"].clone()];
    both.sort_by(|x, y| x.as_str().cmp(&y.as_str()));
    assert_eq!(prev, both);
    assert!(a.conflicts("effort", &r).unwrap().is_empty());
}

#[test]
fn a_resolve_can_remove_or_combine() {
    let d = Scratch::new("resolve-other");
    let mut a = d.open("a");
    let mut b = d.peer(&a, "b");
    let e = log(&mut a, "effort", None, effort(5));
    let r = rid(&e);
    sync(&mut a, &mut b);
    let six = commands::edit(&mut a, &me(), "effort", &r, &json!({"metrics": {"reps": {"value": 6}}})).unwrap();
    let removed = commands::remove(&mut b, &me(), "effort", &r, None).unwrap();
    sync(&mut a, &mut b);
    let seen = json!([six["id"], removed["id"]]);
    let mut combined = effort(8);
    combined["notes"] = "both".into();
    let written = commands::resolve(&mut a, &me(), "effort", &r, &combined, &seen).unwrap();
    assert_eq!(written["payload"]["notes"], "both");
    let edit = commands::edit(&mut b, &me(), "effort", &r, &json!({"notes": "again"}));
    assert!(matches!(edit, Err(Error::NotFound(_))), "a removed record isn't edited");
    let removed = commands::resolve(&mut b, &me(), "effort", &r, &json!("remove"), &seen).unwrap();
    assert_eq!(removed["op"], "retract");
}

#[test]
fn an_overlay_conflict_is_listed_and_resolved() {
    let d = Scratch::new("overlay_conflict");
    let mut a = d.open("a");
    let mut b = d.peer(&a, "b");
    let target = workout(&mut a);
    sync(&mut a, &mut b);
    let name = |n: &str| json!({"name": n}).as_object().unwrap().clone();
    commands::correct(&mut a, &me(), &target, &name("Morning lift")).unwrap();
    commands::correct(&mut b, &me(), &target, &name("Evening lift")).unwrap();
    sync(&mut a, &mut b);
    let run = |s: &mut Store, name: &str, args: Value| {
        command_named(name).unwrap().run(s, &me(), args.as_object().unwrap().clone())
    };
    let listed = run(&mut a, "conflicts", json!({"kind": "overlay"})).unwrap();
    assert_eq!(listed["count"], 1, "{listed}");
    let (oid, versions) = (&listed["items"][0]["id"], &listed["items"][0]["versions"]);
    let seen: Value = versions.as_array().unwrap().iter().map(|v| v["id"].clone()).collect();
    let combined = run(&mut a, "resolve", json!({"kind": "overlay", "id": oid, "choice": {}, "seen": seen}));
    assert!(invalid(combined).starts_with("keep one version of an overlay"));
    let args = json!({"kind": "overlay", "id": oid, "choice": versions[0]["id"], "seen": seen});
    let kept = run(&mut a, "resolve", args).unwrap();
    assert_eq!(kept["events"][0]["payload"], versions[0]["payload"]);
    assert_eq!(run(&mut a, "conflicts", json!({})).unwrap()["count"], 0);
}

#[test]
fn a_combined_planned_session_is_held_to_the_planned_session_rules() {
    let d = Scratch::new("resolve_planned");
    let mut a = d.open("a");
    let mut b = d.peer(&a, "b");
    let legs = json!({"scheduled_on": "2026-03-04", "name": "Legs",
        "blocks": [{"efforts": [{"activity_id": "barbell_back_squat"}]}]});
    log(&mut a, "planned_session", Some(P), legs.clone());
    sync(&mut a, &mut b);
    let one = commands::edit(&mut a, &me(), "planned_session", P, &json!({"name": "A"})).unwrap();
    let two = commands::edit(&mut b, &me(), "planned_session", P, &json!({"name": "B"})).unwrap();
    sync(&mut a, &mut b);
    let seen = json!([one["id"], two["id"]]);
    let mut nowhere = legs.clone();
    nowhere["location_id"] = "nowhere".into();
    let refused = commands::resolve(&mut a, &me(), "planned_session", P, &nowhere, &seen);
    assert!(matches!(&refused, Err(Error::Hinted(_, d)) if d[0]["id"] == "nowhere"), "{refused:?}");
    let kept = commands::resolve(&mut a, &me(), "planned_session", P, &legs, &seen).unwrap();
    assert_eq!(kept["payload"]["blocks"][0]["efforts"][0]["id"], format!("{P}.0.0"));
    assert!(a.conflicts("planned_session", P).unwrap().is_empty());
}

#[test]
fn a_session_erased_with_its_efforts_leaves_one_moved_away() {
    let d = Scratch::new("with_efforts");
    let mut s = d.open("a");
    let (one, two) =
        (log(&mut s, "session", None, json!({"name": "One"})), log(&mut s, "session", None, json!({"name": "Two"})));
    let in_session = |e: &Value| {
        let mut p = effort(5);
        p["links"] = json!({"part_of": {"kind": "session", "id": rid(e)}});
        p
    };
    let (kept, moved) = (log(&mut s, "effort", None, in_session(&one)), log(&mut s, "effort", None, in_session(&one)));
    commands::edit(&mut s, &me(), "effort", &rid(&moved), &json!({"links": {"part_of": {"id": rid(&two)}}})).unwrap();
    let erased: Vec<_> = commands::erase(&mut s, &me(), "session", &rid(&one), true).unwrap().iter().map(rid).collect();
    assert_eq!(erased, [rid(&one), rid(&kept)]);
}

#[test]
fn a_planned_session_can_be_removed_and_erased() {
    let d = Scratch::new("planned_gone");
    let mut s = d.open("a");
    let plan = || json!({"scheduled_on": "2026-03-04", "name": "Legs", "blocks": [{"efforts": [{"activity_id": "ab_wheel"}]}]});
    let removed = log(&mut s, "planned_session", None, plan());
    commands::remove(&mut s, &me(), "planned_session", &rid(&removed), None).unwrap();
    let erased = log(&mut s, "planned_session", None, plan());
    commands::erase(&mut s, &me(), "planned_session", &rid(&erased), false).unwrap();
}

#[test]
fn a_new_registry_rebuilds_what_is_read_from_the_logbook() {
    let d = Scratch::new("reshaped");
    let mut s = d.open("a");
    let zone = new("setting", Some("home_zone"), json!({"value": "Europe/Paris"}));
    commands::log(&mut s, &me(), &[zone]).unwrap();
    drop(s);
    let mut registry: Value = serde_json::from_str(REGISTRY).unwrap();
    registry["settings"].as_object_mut().unwrap().remove("home_zone");
    let wall = Box::new(|| Moment { micros: NOW, offset_minutes: -300 });
    let contract = Arc::new(Contract::new(registry).unwrap());
    let s = Store::open(&d.0.join("a.db"), contract, Library::shipped(), Some("a"), wall, None).unwrap();
    assert_eq!(s.current("setting", "home_zone").unwrap(), None);
    drop(s);
    assert!(d.open("a").current("setting", "home_zone").unwrap().is_some());
}

#[test]
fn a_new_library_rebuilds_its_activities() {
    let d = Scratch::new("relibrary");
    drop(d.open("a"));
    let activities: Vec<Map<String, Value>> = Library::shipped()
        .by_id()
        .iter()
        .filter(|(id, _)| *id != "ab_wheel")
        .map(|(id, p)| {
            let mut a = p.as_object().unwrap().clone();
            a.insert("id".into(), id.clone().into());
            a
        })
        .collect();
    let wall = Box::new(|| Moment { micros: NOW, offset_minutes: -300 });
    let contract = Arc::new(Contract::new(serde_json::from_str(REGISTRY).unwrap()).unwrap());
    let library = Arc::new(Library::new(activities));
    let s = Store::open(&d.0.join("a.db"), contract, library, Some("a"), wall, None).unwrap();
    assert!(reads::swap_list(&s, "ab_wheel", None, 5).is_err());
    drop(s);
    assert!(reads::swap_list(&d.open("a"), "ab_wheel", None, 5).is_ok());
}

#[test]
fn a_rebuild_clears_rows_no_record_wrote() {
    let d = Scratch::new("stray");
    drop(d.open("a"));
    let path = d.0.join("a.db");
    let stray = "INSERT INTO locations VALUES ('stray', 'Stray')";
    rusqlite::Connection::open(&path).unwrap().execute(stray, []).unwrap();
    d.open("a").rebuild().unwrap();
    let count = "SELECT count(*) FROM locations WHERE id = 'stray'";
    let left: i64 = rusqlite::Connection::open(&path).unwrap().query_row(count, [], |r| r.get(0)).unwrap();
    assert_eq!(left, 0);
}

#[test]
fn a_new_shape_remakes_the_derived_tables() {
    let d = Scratch::new("remade");
    let mut s = d.open("a");
    log(&mut s, "location", Some("home"), json!({"name": "Home"}));
    drop(s);
    let path = d.0.join("a.db");
    let older = "DROP TABLE locations; CREATE TABLE locations (id TEXT PRIMARY KEY);
        UPDATE meta SET value = 'older' WHERE key = 'shape'";
    rusqlite::Connection::open(&path).unwrap().execute_batch(older).unwrap();
    drop(d.open("a"));
    let name = "SELECT name FROM locations WHERE id = 'home'";
    let conn = rusqlite::Connection::open(&path).unwrap();
    assert_eq!(conn.query_row(name, [], |r| r.get::<_, String>(0)).unwrap(), "Home");
}

#[test]
fn a_corrected_start_drops_an_end_the_source_later_moves_before_it() {
    let d = Scratch::new("moved_end");
    let mut s = d.open("a");
    let target = workout(&mut s);
    let start = json!({"time": {"start": "2026-03-02T10:30:00-05:00"}});
    commands::correct(&mut s, &me(), &target, start.as_object().unwrap()).unwrap();
    let path = d.0.join("a.db");
    let ended = |s: &mut Store, end: &str, updated: &str| {
        let w = json!({"id": "w1", "start": "2026-03-02T15:00:00Z", "end": end, "timezone_offset": "-05:00",
            "sport_name": "weightlifting", "updated_at": updated, "score_state": "SCORED", "score": {"strain": 9.5}});
        sources::ingest(s, "whoop", &[("workout".into(), "w1".into(), w)], &[]).unwrap();
        let sql = "SELECT ended_at FROM source_sessions";
        rusqlite::Connection::open(&path).unwrap().query_row(sql, [], |r| r.get::<_, Option<String>>(0)).unwrap()
    };
    assert!(ended(&mut s, "2026-03-02T15:30:00Z", "2026-03-02T18:00:00Z").is_some());
    assert_eq!(ended(&mut s, "2026-03-02T15:10:00Z", "2026-03-02T19:00:00Z"), None);
    let by = "SELECT overlay_id IS NOT NULL FROM source_sessions";
    assert!(rusqlite::Connection::open(&path).unwrap().query_row(by, [], |r| r.get::<_, bool>(0)).unwrap());
}

#[test]
fn a_record_sent_twice_in_one_import_is_taken_once() {
    let d = Scratch::new("sent_twice");
    let mut s = d.open("a");
    let w = json!({"id": "w1", "start": "2026-03-02T15:00:00Z", "end": "2026-03-02T16:00:00Z",
        "timezone_offset": "-05:00", "sport_name": "weightlifting", "updated_at": "2026-03-02T17:00:00Z",
        "score_state": "SCORED", "score": {"strain": 9.5}});
    let twice = [("workout".to_string(), "w1".to_string(), w.clone()), ("workout".into(), "w1".into(), w)];
    assert_eq!(sources::ingest(&mut s, "whoop", &twice, &[]).unwrap().len(), 1);
}

#[test]
fn an_import_skips_what_was_erased_deleted_or_already_taken() {
    let d = Scratch::new("skipped");
    let mut s = d.open("a");
    let target = workout(&mut s);
    let sent = |id: &str, updated: &str| {
        let w = json!({"id": id, "start": "2026-03-02T15:00:00Z", "end": "2026-03-02T16:00:00Z",
            "timezone_offset": "-05:00", "sport_name": "weightlifting", "updated_at": updated,
            "score_state": "SCORED", "score": {"strain": 9.0}});
        [("workout".to_string(), id.to_string(), w)]
    };
    let gone = |id: &str| [("workout".to_string(), id.to_string())];
    let taken = |s: &mut Store, records: &[(String, String, Value)], deleted: &[(String, String)]| {
        sources::ingest(s, "whoop", records, deleted).unwrap().len()
    };
    assert_eq!(taken(&mut s, &[], &gone("w2")), 1);
    assert_eq!(taken(&mut s, &[], &gone("w2")), 0);
    assert_eq!(taken(&mut s, &sent("w2", "2026-03-01T17:00:00Z"), &[]), 0);
    assert_eq!(taken(&mut s, &sent("w2", "2026-03-03T17:00:00Z"), &[]), 1);
    assert_eq!(taken(&mut s, &[], &gone("w1")), 1);
    assert_eq!(taken(&mut s, &[], &gone("w1")), 0);
    commands::erase(&mut s, &me(), "source_record", &target, false).unwrap();
    assert_eq!(taken(&mut s, &sent("w1", "2026-03-03T17:00:00Z"), &[]), 0);
}

#[test]
fn a_workout_its_source_deleted_stays_gone_when_its_overlay_goes() {
    let d = Scratch::new("deleted_overlay");
    let mut s = d.open("a");
    let target = workout(&mut s);
    let overlay = commands::exclude(&mut s, &me(), &target, None).unwrap();
    sources::ingest(&mut s, "whoop", &[], &[("workout".into(), "w1".into())]).unwrap();
    commands::remove(&mut s, &me(), "overlay", &rid(&overlay), None).unwrap();
    assert_eq!(s.rows("SELECT id FROM source_records", &[]).unwrap(), Vec::<Vec<_>>::new());
}

#[test]
fn an_import_may_send_a_record_and_delete_it() {
    let d = Scratch::new("sent_and_gone");
    let mut s = d.open("a");
    let w = json!({"id": "w1", "start": "2026-03-02T15:00:00Z", "end": "2026-03-02T16:00:00Z",
        "timezone_offset": "-05:00", "sport_name": "weightlifting", "updated_at": "2026-03-01T17:00:00Z",
        "score_state": "SCORED", "score": {"strain": 9.5}});
    let sent = [("workout".to_string(), "w1".to_string(), w)];
    assert_eq!(sources::ingest(&mut s, "whoop", &sent, &[("workout".into(), "w1".into())]).unwrap().len(), 2);
    assert!(s.records("source_record").unwrap().is_empty());
}

#[test]
fn samples_go_in_one_batch_with_their_device_names_made_plain() {
    let d = Scratch::new("samples");
    let mut s = d.open("a");
    let sample = |id: &str, device: &str| {
        json!({"source": "apple_health", "source_id": id, "type": "HKQuantityTypeIdentifierStepCount",
            "start": "2026-03-01T00:00:00-05:00", "end": "2026-03-02T00:00:00-05:00", "value": 100,
            "device": device})
    };
    let written =
        sources::ingest_samples(&mut s, &[sample("a", "Example\nWatch"), sample("b", "\u{200b} ")], &[]).unwrap();
    let devices: Vec<Value> = written.iter().map(|e| e["payload"]["raw"]["device"].clone()).collect();
    assert_eq!(devices, [json!("Example Watch"), Value::Null]);
}

#[test]
fn a_changed_sample_without_a_revision_time_is_stamped_after_the_last_one() {
    let d = Scratch::new("stamps");
    let mut s = d.open("a");
    let stamps: Vec<Value> = [100, 200, 300]
        .map(|value| {
            let sample = json!({"source": "apple_health", "source_id": "a", "type": "HKQuantityTypeIdentifierStepCount",
                "start": "2026-03-01T00:00:00-05:00", "end": "2026-03-02T00:00:00-05:00", "value": value});
            let written = sources::ingest_samples(&mut s, &[sample], &[]).unwrap();
            written[0]["payload"]["raw"]["modified_at"].clone()
        })
        .into();
    assert_eq!(stamps, [Value::Null, json!("2026-03-02T15:00:00.000Z"), json!("2026-03-02T15:00:00.001Z")]);
}

#[test]
fn only_an_install_with_the_store_key_takes_an_import() {
    let d = Scratch::new("store_key");
    let mut a = d.open("a");
    workout(&mut a);
    let import = a.events(0).unwrap().pop().unwrap();
    let mut forged = d.open("forged");
    forged.adopt(&a.store_id(), &"0".repeat(64)).unwrap();
    let taken = [d.peer(&a, "b"), forged].map(|mut s| s.accept(&import).unwrap().0);
    assert_eq!(taken, [Outcome::Accepted, Outcome::Rejected]);
}

/// A WHOOP workout whose sport is a secret; its source record's id.
fn secret_workout(s: &mut Store) -> String {
    let w = json!({"id": "w1", "start": "2026-03-02T15:00:00Z", "end": "2026-03-02T16:00:00Z",
        "timezone_offset": "-05:00", "sport_name": "example_secret_sport", "updated_at": "2026-03-02T17:00:00Z",
        "score_state": "SCORED", "score": {"strain": 9.5}});
    sources::ingest(s, "whoop", &[("workout".into(), "w1".into(), w)], &[]).unwrap();
    s.records("source_record").unwrap().remove(0).0.id
}

/// Whether `name`'s database or WAL still holds the secret.
fn secret_on_disk(d: &Scratch, name: &str) -> bool {
    let read = |suffix: &str| std::fs::read(d.0.join(format!("{name}.db{suffix}"))).unwrap_or_default();
    [read(""), read("-wal")].concat().windows(20).any(|w| w == b"example_secret_sport")
}

#[test]
fn a_delivered_event_with_a_number_a_double_cant_hold_is_refused_for_it() {
    let d = Scratch::new("bad_number");
    let mut a = d.open("a");
    let mut b = d.peer(&a, "b");
    let mut event = log(&mut a, "effort", None, effort(5));
    event["payload"]["metrics"]["reps"]["value"] = serde_json::from_str("1e400").unwrap();
    let (outcome, reason) = b.accept(&event).unwrap();
    assert_eq!(outcome, Outcome::Rejected);
    assert!(reason.starts_with("numbers must be finite"), "{reason}");
}

#[test]
fn a_store_joins_another_only_by_a_store_id_and_key() {
    let d = Scratch::new("adopt");
    let a = d.open("a");
    let mut b = d.open("b");
    let (id, key) = (a.store_id(), "0".repeat(64));
    for (id, key) in
        [("not-a-uuid", key.as_str()), (&id.to_uppercase(), &key), (&id, "not-a-key"), (&id, &"A".repeat(64))]
    {
        let m = invalid(b.adopt(id, key));
        assert!(m.contains("64 lowercase hex digits"), "{m}");
    }
    assert_ne!(b.store_id(), a.store_id());
}

#[test]
fn an_erase_leaves_none_of_the_content_on_disk() {
    let d = Scratch::new("erase_disk");
    let mut s = d.open("a");
    let target = secret_workout(&mut s);
    assert!(secret_on_disk(&d, "a"));
    commands::erase(&mut s, &me(), "source_record", &target, false).unwrap();
    assert!(!s.compact_pending().unwrap());
    assert!(!secret_on_disk(&d, "a"));
}

#[test]
fn an_erase_while_another_program_reads_finishes_on_the_next_write() {
    let d = Scratch::new("erase_reader");
    let mut s = d.open("a");
    let target = secret_workout(&mut s);
    let reader = rusqlite::Connection::open(d.0.join("a.db")).unwrap();
    reader.execute_batch("BEGIN").unwrap();
    let _: i64 = reader.query_row("SELECT count(*) FROM events", [], |r| r.get(0)).unwrap();
    commands::erase(&mut s, &me(), "source_record", &target, false).unwrap();
    assert!(s.compact_pending().unwrap());
    reader.execute_batch("COMMIT").unwrap();
    drop(reader);
    assert!(s.compact_pending().unwrap(), "nothing has written since");
    log(&mut s, "location", Some("example_gym"), json!({"name": "Gym"}));
    assert!(!s.compact_pending().unwrap());
    assert!(!secret_on_disk(&d, "a"));
}

#[test]
fn a_second_erase_with_nothing_left_to_blank_leaves_nothing_pending() {
    let d = Scratch::new("erase_twice");
    let mut a = d.open("a");
    let mut b = d.peer(&a, "b");
    let id = rid(&log(&mut a, "effort", None, effort(5)));
    b.accept_many(&a.events(0).unwrap()).unwrap();
    commands::erase(&mut a, &me(), "effort", &id, false).unwrap();
    commands::erase(&mut b, &me(), "effort", &id, false).unwrap();
    let theirs: Vec<Value> = b.events(0).unwrap().into_iter().filter(|e| e["op"] == "erase").collect();
    let reader = rusqlite::Connection::open(d.0.join("a.db")).unwrap();
    reader.execute_batch("BEGIN").unwrap();
    let _: i64 = reader.query_row("SELECT count(*) FROM events", [], |r| r.get(0)).unwrap();
    a.accept_many(&theirs).unwrap();
    assert!(!a.compact_pending().unwrap(), "nothing was blanked, so nothing waits");
}

#[test]
fn a_list_marks_a_record_a_newer_byobot_also_wrote() {
    let d = Scratch::new("newer");
    let mut a = d.open("a");
    let b = d.peer(&a, "b");
    let (edited, kept) = (rid(&log(&mut a, "effort", None, effort(5))), rid(&log(&mut a, "effort", None, effort(6))));
    drop(b);
    let mut b = d.reopen_with_effort_v2("b");
    sync(&mut a, &mut b);
    commands::edit(&mut b, &me(), "effort", &edited, &json!({"notes": "easy"})).unwrap();
    sync(&mut a, &mut b);
    let listed = reads::list(&a, "effort", &Map::new(), true, 10).unwrap();
    let marked: Vec<(&str, bool)> =
        listed["items"].as_array().unwrap().iter().map(|e| (e["id"].as_str().unwrap(), e["newer"] == true)).collect();
    assert_eq!(marked.len(), 2);
    assert!(marked.contains(&(edited.as_str(), true)) && marked.contains(&(kept.as_str(), false)));
    let counts: std::collections::BTreeMap<_, _> = a.counts().unwrap().into_iter().collect();
    assert_eq!((counts["events"], counts["records"], counts["conflicts"], counts["newer"]), (3, 2, 0, 1));
}

#[test]
fn a_device_whose_clock_runs_days_ahead_is_named() {
    let d = Scratch::new("runaway");
    let mut a = d.open("a");
    let ahead = Box::new(|| Moment { micros: NOW + 2 * 86_400_000_000, offset_minutes: 0 });
    let contract = Arc::new(Contract::new(serde_json::from_str(REGISTRY).unwrap()).unwrap());
    let mut b = Store::open(&d.0.join("b.db"), contract, Library::shipped(), Some("b"), ahead, None).unwrap();
    let key: String = a.store_key().iter().map(|x| format!("{x:02x}")).collect();
    b.adopt(&a.store_id(), &key).unwrap();
    let written = log(&mut b, "effort", None, effort(5));
    a.accept(&written).unwrap();
    let hlc = written["hlc"].as_str().unwrap().to_string();
    let warned = [("b".into(), hlc, "2026-03-02T10:00:00.000-05:00".into())];
    assert_eq!(a.clock_warnings().unwrap(), warned);
    let dragged = log(&mut a, "effort", None, effort(6));
    let mut c = d.peer(&a, "c");
    c.accept(&dragged).unwrap();
    assert_eq!(a.clock_warnings().unwrap(), warned, "a's own write carries b's clock but a's wall time");
    assert!(c.clock_warnings().unwrap().is_empty(), "nor is a named where its write is relayed");
}

#[test]
fn a_paired_device_signs_in_with_its_token_until_unpaired() {
    let d = Scratch::new("devices");
    let mut s = d.open("a");
    let at = json!("2026-03-02T10:00:00.000-05:00");
    assert!(matches!(s.unpair("phone"), Err(Error::NotFound(_))));
    let paired = s.pair("phone", "Example iPhone", "hash1").unwrap().unwrap();
    let phone = json!({"device_id": "phone", "name": "Example iPhone", "paired_at": at, "last_seen_at": at,
        "revoked_at": null});
    assert_eq!(paired, phone);
    s.pair("tablet", "Example iPad", "hash2").unwrap();
    assert_eq!(s.peer_for_token("hash2").unwrap().unwrap()["device_id"], "tablet");
    assert!(s.peer_for_token("hash3").unwrap().is_none() && s.peer_for_token("hash").unwrap().is_none());
    assert_eq!(s.unpair("phone").unwrap().unwrap()["revoked_at"], at);
    assert!(s.peer_for_token("hash1").unwrap().is_none());
    assert_eq!(s.peers().unwrap().len(), 2);
    assert_eq!(s.pair("phone", "Example iPhone", "hash4").unwrap().unwrap(), phone);
    assert_eq!(s.peer_for_token("hash4").unwrap().unwrap(), phone);
}

#[test]
fn a_device_keeps_its_latest_refusals_until_they_are_taken() {
    let d = Scratch::new("refusals");
    let mut s = d.open("a");
    let refused: Vec<(String, Option<String>)> =
        (0..1001).map(|i| (format!("e{i:04}"), Some("bad".to_string()))).collect();
    s.note_rejections("phone", &refused).unwrap();
    assert_eq!(s.rejections("phone", 2000).unwrap().len(), 1000);
    s.note_rejections("phone", &[("e0001".into(), None)]).unwrap();
    let kept = s.rejections("phone", 2).unwrap();
    assert_eq!(kept, [("e0000".to_string(), "bad".to_string()), ("e0002".to_string(), "bad".to_string())]);
    assert!(s.rejections("tablet", 2).unwrap().is_empty());
    s.pair("phone", "Example iPhone", "hash1").unwrap();
    s.unpair("phone").unwrap();
    assert!(s.rejections("phone", 2).unwrap().is_empty());
}

#[test]
fn a_store_knows_the_latest_reading_it_holds_from_each_device() {
    let d = Scratch::new("received");
    let mut a = d.open("a");
    let mut b = d.peer(&a, "b");
    assert_eq!(a.received("b").unwrap(), None);
    log(&mut b, "effort", None, effort(5));
    let last = log(&mut b, "effort", None, effort(6));
    sync(&mut a, &mut b);
    assert_eq!(a.received("b").unwrap().as_deref(), last["hlc"].as_str());
}

#[test]
fn an_erased_event_sent_again_whole_is_a_duplicate() {
    let d = Scratch::new("erased_again");
    let mut a = d.open("a");
    let mut b = d.peer(&a, "b");
    let target = workout(&mut a);
    let effort = log(&mut a, "effort", None, effort(5));
    sync(&mut a, &mut b);
    let whole = b.events(0).unwrap();
    let put = whole.iter().find(|e| e["record"]["kind"] == "source_record").unwrap();
    let mut restamped = put.clone();
    restamped["hlc"] = json!("1795200000000-000000");
    assert_eq!(a.accept(&restamped).unwrap().0, Outcome::Duplicate, "a source event is the same whenever it was read");
    let mut other = put.clone();
    other["payload"]["source_id"] = json!("other");
    assert_eq!(a.accept(&other).unwrap().0, Outcome::Rejected);
    commands::erase(&mut a, &me(), "source_record", &target, false).unwrap();
    let taken: Vec<Outcome> = whole.iter().map(|e| a.accept(e).unwrap().0).collect();
    assert!(taken.iter().all(|o| *o == Outcome::Duplicate), "{taken:?}");
    let mut changed = effort.clone();
    changed["payload"]["notes"] = json!("other");
    assert_eq!(a.accept(&changed).unwrap().0, Outcome::Rejected);
}

#[cfg(unix)]
#[test]
fn a_store_is_readable_by_its_owner_alone() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let d = Scratch::new("private");
    let folder = d.0.join("nested");
    let path = folder.join("a.db");
    let contract = || Arc::new(Contract::new(serde_json::from_str(REGISTRY).unwrap()).unwrap());
    let wall = || Box::new(|| Moment { micros: NOW, offset_minutes: -300 });
    let mut first = Store::open(&path, contract(), Library::shipped(), Some("a"), wall(), None).unwrap();
    assert_eq!((mode(&folder), mode(&path)), (0o700, 0o600));
    log(&mut first, "effort", None, effort(5));
    let wal = folder.join("a.db-wal");
    for f in [&path, &wal] {
        std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o644)).unwrap();
    }
    let _second = Store::open(&path, contract(), Library::shipped(), Some("a"), wall(), None).unwrap();
    assert_eq!((mode(&path), mode(&wal)), (0o600, 0o600));
}

#[test]
fn each_new_store_gets_its_own_key_and_device_name() {
    let d = Scratch::new("fresh");
    let open = |name: &str| {
        let contract = Arc::new(Contract::new(serde_json::from_str(REGISTRY).unwrap()).unwrap());
        let wall = Box::new(|| Moment { micros: NOW, offset_minutes: -300 });
        Store::open(&d.0.join(name), contract, Library::shipped(), None, wall, None).unwrap()
    };
    let (a, b) = (open("a.db"), open("b.db"));
    assert_ne!(a.store_key(), b.store_key());
    assert_eq!(a.store_key().len(), 32);
    assert_ne!(a.device_id(), b.device_id());
    assert!(a.device_id().starts_with("device-"));
}

#[test]
fn a_planned_session_is_checked_whole_before_what_it_names() {
    let d = Scratch::new("refs_last");
    let mut s = d.open("a");
    let long = "a".repeat(200_000);
    let efforts: Vec<Value> = (0..5).map(|i| json!({"activity_id": format!("{long}{i}")})).collect();
    let plan = json!({"scheduled_on": "2026-11-25", "name": "Legs", "blocks": [{"efforts": efforts}]});
    let m = invalid(commands::log(&mut s, &me(), &[new("planned_session", None, plan)]));
    assert!(m.starts_with("blocks/0/efforts/0/activity_id: "), "the schema refuses it before any id is looked up");
}
