//! The writes' own rules: what each refuses and what it writes.

use std::sync::Arc;

use byobot_core::contract::{Contract, REGISTRY};
use byobot_core::error::Error;
use byobot_core::library::Library;
use byobot_core::store::{Change, MAX_PREV, Options, Outcome, Store};
use byobot_core::table::command_named;
use byobot_core::writes::{self, New};
use byobot_core::{reads, sources};
use serde_json::{Map, Value, json};

use crate::world::{Scratch, at};

const P: &str = "01a2147e-0000-7000-8000-000000000001";
const NOW: i64 = 1_772_463_600_000_000; // 2026-03-02T15:00:00Z

fn open(d: &Scratch, name: &str) -> Store {
    d.open(name, at(NOW, -300))
}

/// `name`'s store, opened by a byobot that ships effort at version 2.
fn reopen_with_effort_v2(d: &Scratch, name: &str) -> Store {
    let mut registry: Value = serde_json::from_str(REGISTRY).unwrap();
    registry["kinds"]["effort"]["version"] = json!(2);
    d.open(name, Options { contract: Arc::new(Contract::new(registry).unwrap()), ..at(NOW, -300) })
}

/// A second install of `of`'s store.
fn peer(d: &Scratch, of: &Store, name: &str) -> Store {
    let mut store = open(d, name);
    let key: String = of.store_key().iter().map(|b| format!("{b:02x}")).collect();
    store.adopt(&of.store_id(), &key).unwrap();
    store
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
    writes::log(s, &me(), &[new(kind, id, payload)]).unwrap().remove(0)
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
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let m = invalid(writes::log(&mut s, &me(), &[new("source_record", None, json!({}))]));
    assert!(m == "source_record isn't written by hand", "{m}");
    let m = invalid(writes::edit(&mut s, &me(), "overlay", "x", &json!({})));
    assert_eq!(m, "overlay isn't written by hand");
}

#[test]
fn an_activity_is_the_librarys_or_your_own() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let m = invalid(writes::log(&mut s, &me(), &[new("activity", Some("rowing_thing"), json!({"name": "Thing"}))]));
    assert!(m.contains("x.rowing_thing"), "{m}");
    log(&mut s, "activity", Some("x.rowing_thing"), json!({"name": "Thing"}));
    log(&mut s, "activity", Some("ab_wheel_rollout"), json!({"name": "Ab wheel, mine"}));
    log(&mut s, "location", Some("ab_wheel_rollout"), json!({"name": "Same id, other kind"}));
    writes::remove(&mut s, &me(), "location", "ab_wheel_rollout", None).unwrap();
    writes::remove(&mut s, &me(), "activity", "ab_wheel_rollout", None).unwrap();
    let library = "SELECT library FROM activities WHERE id = 'ab_wheel_rollout'";
    let conn = rusqlite::Connection::open(d.0.join("a.db")).unwrap();
    assert_eq!(conn.query_row(library, [], |r| r.get::<_, i64>(0)).unwrap(), 1);
}

#[test]
fn one_log_writes_a_record_once() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let twice = [new("location", Some("home"), json!({"name": "Home"})), new("location", Some("home"), json!({}))];
    assert!(invalid(writes::log(&mut s, &me(), &twice)).contains("twice"));
    assert!(s.is_empty().unwrap());
}

#[test]
fn a_null_setting_is_written_here_and_taken_from_a_peer() {
    let d = Scratch::new();
    let mut a = open(&d, "a");
    let mut b = peer(&d, &a, "b");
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
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let time = json!({"start": "2026-03-02T10:00:00", "end": "2026-03-02T11:00:00"});
    let before = log(&mut s, "session", None, json!({"name": "Before"}));
    log(&mut s, "setting", Some("home_zone"), json!({"value": "America/New_York"}));
    let after = log(&mut s, "session", None, json!({"name": "After", "time": time}));
    assert_eq!(
        after["payload"]["time"],
        json!({"start": "2026-03-02T10:00:00.000-05:00", "end": "2026-03-02T11:00:00.000-05:00"})
    );
    let edited = writes::edit(&mut s, &me(), "session", &rid(&before), &json!({"time": time})).unwrap();
    assert_eq!(edited["payload"]["time"], after["payload"]["time"]);
}

#[test]
fn a_batch_that_sets_the_home_zone_writes_its_times_there() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let time = json!({"start": "2026-03-02T00:00:00", "end": "2026-03-03T00:00:00"});
    let run = json!({"blocks": [{"efforts": [{"activity_id": "treadmill_run"}]}], "name": "Run", "time": time});
    let batch = [
        new("planned_session", None, run),
        new("setting", Some("equipment"), json!({"value": ["barbell"]})),
        new("setting", Some("home_zone"), json!({"value": "America/New_York"})),
    ];
    let written = writes::log(&mut s, &me(), &batch).unwrap();
    assert_eq!(written[0]["payload"]["time"]["start"], "2026-03-02T00:00:00.000-05:00");
}

#[test]
fn a_planned_day_stays_put_when_the_home_zone_is_set_after_it() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let time = json!({"start": "2026-03-02T00:00:00.000Z", "end": "2026-03-03T00:00:00.000Z"});
    let run = json!({"blocks": [{"efforts": [{"activity_id": "treadmill_run"}]}], "name": "Run", "time": time});
    let run = log(&mut s, "planned_session", None, run);
    log(&mut s, "setting", Some("home_zone"), json!({"value": "America/New_York"}));
    let edited = writes::edit(&mut s, &me(), "planned_session", &rid(&run), &json!({"name": "Easy run"})).unwrap();
    assert_eq!(edited["payload"]["time"], time);
}

#[test]
fn a_home_zone_naming_no_zone_is_refused_and_never_falls_back() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let refused = writes::log(&mut s, &me(), &[new("setting", Some("home_zone"), json!({"value": "Europe/Pariss"}))]);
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
    let refused = writes::log(&mut s, &me(), &[new("session", None, local)]);
    assert!(invalid(refused).starts_with("home_zone Europe/Pariss isn't a time zone"));
}

#[test]
fn a_timed_record_without_a_time_is_now() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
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
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let first = log(&mut s, "effort", None, effort(5));
    assert_eq!(first["prev"], json!([]));
    let second = writes::edit(&mut s, &me(), "effort", &rid(&first), &json!({"notes": "easy"})).unwrap();
    assert_eq!(second["prev"], json!([first["id"]]));
    assert_eq!(second["payload"]["metrics"], first["payload"]["metrics"]);
}

#[test]
fn a_write_may_name_at_most_max_prev_versions() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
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
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let mut payload = effort(5);
    payload["metrics"]["future_code"] = json!({"value": 1});
    let change =
        Change { kind: "effort".into(), id: P.into(), op: "put".into(), payload: Some(payload), ..Change::default() };
    s.write(&me(), &[change]).unwrap();
    writes::edit(&mut s, &me(), "effort", P, &json!({"notes": "easy"})).unwrap();
    let patch = json!({"metrics": {"another_code": {"value": 1}}});
    assert!(invalid(writes::edit(&mut s, &me(), "effort", P, &patch)).contains("unknown code another_code"));
}

#[test]
fn a_number_past_what_every_reader_holds_is_refused() {
    let d = Scratch::new();
    let mut s = open(&d, "here");
    let file = |bytes: f64| {
        let mut payload = effort(5);
        payload["attachments"] =
            json!([{"id": "a1", "media_type": "image/png", "bytes": bytes, "sha256": "0".repeat(64)}]);
        payload
    };
    let mut far = effort(5);
    far["metrics"]["rest"] = json!({"value": 1e300, "unit": "s"});
    for (payload, at) in [(far, "/metrics/rest/value"), (file(3e20), "/attachments/0/bytes")] {
        let why = invalid(writes::log(&mut s, &me(), &[new("effort", None, payload)]));
        assert!(why.contains(at) && why.contains("too large"), "{why}");
    }
    let held = log(&mut s, "effort", None, file(9_007_199_254_740_992.0));
    let patch = json!({"metrics": {"reps": {"value": -1e20}}});
    assert!(invalid(writes::edit(&mut s, &me(), "effort", &rid(&held), &patch)).contains("too large"));
}

#[test]
fn a_planned_session_gets_ids_for_its_parts() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let plan = json!({"time": {"start": "2026-03-04T00:00:00", "end": "2026-03-05T00:00:00"}, "name": "Legs",
        "blocks": [{"efforts": [{"activity_id": "barbell_back_squat"}, {"activity_id": "ab_wheel_rollout"}]}]});
    let e = log(&mut s, "planned_session", Some(P), plan);
    assert_eq!(e["payload"]["blocks"][0]["id"], format!("{P}.0"));
    let ids: Vec<_> =
        e["payload"]["blocks"][0]["efforts"].as_array().unwrap().iter().map(|e| e["id"].clone()).collect();
    assert_eq!(ids, [json!(format!("{P}.0.0")), json!(format!("{P}.0.1"))]);
}

#[test]
fn a_correction_merges_and_is_refused_when_it_would_run_backwards() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let target = workout(&mut s);
    let fields = |v: Value| v.as_object().unwrap().clone();
    let m = invalid(writes::correct(
        &mut s,
        &me(),
        &target,
        &fields(json!({"time": {"start": "2026-03-02T12:00:00-05:00"}})),
    ));
    assert!(m.contains("end before it starts"), "{m}");
    let m = invalid(writes::correct(
        &mut s,
        &me(),
        &target,
        &fields(json!({"time": {"end": "2026-03-02T09:00:00-05:00"}})),
    ));
    assert!(m.contains("end before it starts"), "{m}");
    let both = json!({"time": {"start": "2026-03-02T12:00:00-05:00", "end": "2026-03-02T13:00:00-05:00"}});
    writes::correct(&mut s, &me(), &target, &fields(both.clone())).unwrap();
    let later = writes::correct(&mut s, &me(), &target, &fields(json!({"name": "Easy run"}))).unwrap();
    assert_eq!(later["payload"]["fields"], json!({"time": both["time"], "name": "Easy run"}));
    let m = invalid(writes::correct(&mut s, &me(), &target, &fields(json!({"time": null, "name": null}))));
    assert!(m.contains("nothing left to correct"), "{m}");
}

#[test]
fn a_corrected_time_may_end_as_it_starts_but_never_before() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let fields = |v: Value| v.as_object().unwrap().clone();
    let target = workout(&mut s);
    let instant = json!({"time": {"start": "2026-03-02T11:00:00-05:00"}});
    writes::correct(&mut s, &me(), &target, &fields(instant)).unwrap();
    let cycle = json!({"id": "c1", "start": "2026-03-02T05:00:00Z", "timezone_offset": "-05:00",
        "updated_at": "2026-03-02T17:00:00Z", "score_state": "SCORED", "score": {"strain": 9.5}});
    sources::ingest(&mut s, "whoop", &[("cycle".into(), "c1".into(), cycle)], &[]).unwrap();
    let (record, _) = s.records("source_record").unwrap().into_iter().find(|(r, _)| r.id != target).unwrap();
    let backwards = json!({"time": {"start": "2026-03-02T12:00:00-05:00", "end": "2026-03-02T09:00:00-05:00"}});
    let m = invalid(writes::correct(&mut s, &me(), &record.id, &fields(backwards)));
    assert!(m.contains("end before it starts"), "{m}");
}

#[test]
fn an_exclusion_keeps_its_notes_only_when_there_are_some() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let target = workout(&mut s);
    let e = writes::exclude(&mut s, &me(), &target, Some("")).unwrap();
    assert!(e["payload"].get("notes").is_none());
    let e = writes::exclude(&mut s, &me(), &target, Some("a duplicate")).unwrap();
    assert_eq!(e["payload"]["notes"], "a duplicate");
}

#[test]
fn only_authored_kinds_and_overlays_are_removed() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let target = workout(&mut s);
    let m = invalid(writes::remove(&mut s, &me(), "source_record", &target, None));
    assert!(m.contains("isn't removed by hand"), "{m}");
    let overlay = writes::exclude(&mut s, &me(), &target, None).unwrap();
    let gone = writes::remove(&mut s, &me(), "overlay", &rid(&overlay), Some("changed my mind")).unwrap();
    assert_eq!(
        (gone["op"].as_str(), &gone["payload"], &gone["reason"]),
        (Some("retract"), &json!({}), &json!("changed my mind"))
    );
}

#[test]
fn what_can_be_erased() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    log(&mut s, "setting", Some("home_zone"), json!({"value": "America/New_York"}));
    log(&mut s, "activity", Some("ab_wheel_rollout"), json!({"name": "Mine"}));
    assert!(invalid(writes::erase(&mut s, &me(), "setting", "home_zone", false)).contains("a setting can't be erased"));
    assert!(invalid(writes::erase(&mut s, &me(), "activity", "ab_wheel_rollout", false)).contains("library activity"));
    let target = workout(&mut s);
    let overlay = writes::exclude(&mut s, &me(), &target, None).unwrap();
    assert!(invalid(writes::erase(&mut s, &me(), "overlay", &rid(&overlay), false)).contains("on its own"));
    let e = log(&mut s, "effort", None, effort(5));
    assert!(invalid(writes::erase(&mut s, &me(), "effort", &rid(&e), true)).contains("only a session"));
    let erased = writes::erase(&mut s, &me(), "source_record", &target, false).unwrap();
    let ops: Vec<_> =
        erased.iter().map(|e| (e["record"]["kind"].as_str().unwrap(), e["op"].as_str().unwrap())).collect();
    assert_eq!(ops, [("source_record", "erase"), ("overlay", "erase")]);
}

#[test]
fn an_overlay_needs_its_targets() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let missing = |r: Result<Value, Error>| assert!(matches!(r, Err(Error::NotFound(_))), "{r:?}");
    missing(writes::exclude(&mut s, &me(), P, None));
    missing(writes::correct(&mut s, &me(), P, &Map::new()));
    let target = workout(&mut s);
    missing(writes::same_as(&mut s, &me(), &target, "session", P));
    writes::erase(&mut s, &me(), "source_record", &target, false).unwrap();
    let r = writes::exclude(&mut s, &me(), &target, None);
    assert!(matches!(&r, Err(Error::Conflict(m)) if m.ends_with("was erased")), "{r:?}");
}

#[test]
fn an_edit_of_a_conflicted_record_keeps_the_conflict() {
    let d = Scratch::new();
    let mut a = open(&d, "a");
    let mut b = peer(&d, &a, "b");
    let e = log(&mut a, "effort", None, effort(5));
    sync(&mut a, &mut b);
    writes::edit(&mut a, &me(), "effort", &rid(&e), &json!({"metrics": {"reps": {"value": 6}}})).unwrap();
    writes::edit(&mut b, &me(), "effort", &rid(&e), &json!({"metrics": {"reps": {"value": 7}}})).unwrap();
    sync(&mut a, &mut b);
    writes::edit(&mut a, &me(), "effort", &rid(&e), &json!({"notes": "easy"})).unwrap();
    let conflicts = a.conflicts("effort", &rid(&e)).unwrap();
    let mut reps: Vec<_> = conflicts[0].1.iter().map(|v| v["payload"]["metrics"]["reps"]["value"].clone()).collect();
    reps.sort_by_key(|r| r.as_i64());
    assert_eq!(reps, [json!(6), json!(7)]);
}

#[test]
fn a_removal_keeps_its_reason_only_when_there_is_one() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let e = log(&mut s, "effort", None, effort(5));
    let gone = writes::remove(&mut s, &me(), "effort", &rid(&e), Some("")).unwrap();
    assert_eq!((&gone["payload"], gone.get("reason")), (&json!({}), None));
    assert!(matches!(writes::remove(&mut s, &me(), "effort", &rid(&e), None), Err(Error::NotFound(_))));
}

#[test]
fn an_edit_checks_only_what_it_newly_names() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    log(&mut s, "activity", Some("x.cable_fly"), json!({"name": "Cable fly"}));
    let push = json!({"time": {"start": "2026-03-04T00:00:00", "end": "2026-03-05T00:00:00"}, "name": "Push", "blocks": [{"efforts": [{"activity_id": "x.cable_fly"}]}]});
    log(&mut s, "planned_session", Some(P), push);
    writes::remove(&mut s, &me(), "activity", "x.cable_fly", None).unwrap();
    writes::edit(&mut s, &me(), "planned_session", P, &json!({"name": "Push A"})).unwrap();
    let moved = writes::edit(&mut s, &me(), "planned_session", P, &json!({"location_id": "nowhere"}));
    assert!(matches!(moved, Err(Error::Hinted(m, d)) if m.contains("don't exist") && d[0]["id"] == "nowhere"));
}

#[test]
fn a_new_planned_effort_takes_the_next_unused_id() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let block = |ids: &[&str]| {
        let efforts: Vec<Value> =
            ids.iter().map(|i| json!({"id": format!("{P}.0.{i}"), "activity_id": "ab_wheel_rollout"})).collect();
        json!({"time": {"start": "2026-03-04T00:00:00", "end": "2026-03-05T00:00:00"}, "name": "Core", "blocks": [{"efforts": efforts}]})
    };
    log(&mut s, "planned_session", Some(P), block(&["0", "0.2", "0.3"]));
    let mut more = block(&["0", "0.2", "0.3"]);
    more["blocks"][0]["efforts"].as_array_mut().unwrap().insert(0, json!({"activity_id": "barbell_back_squat"}));
    let e = writes::replan(&mut s, &me(), P, more).unwrap();
    assert_eq!(e["payload"]["blocks"][0]["efforts"][0]["id"], format!("{P}.0.0.4"));
}

#[test]
fn undo_writes_a_version_back_at_the_kind_version_it_was_written_in() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let first = log(&mut s, "effort", None, effort(5));
    let second = writes::edit(&mut s, &me(), "effort", &rid(&first), &json!({"notes": "easy"})).unwrap();
    drop(s);
    let mut s = reopen_with_effort_v2(&d, "a");
    let undone = writes::undo(&mut s, &me(), second["id"].as_str().unwrap()).unwrap();
    assert_eq!(undone[0]["kind_version"], 1);
}

#[test]
fn undo_takes_back_only_the_current_version() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let first = log(&mut s, "effort", None, effort(5));
    let second = writes::edit(&mut s, &me(), "effort", &rid(&first), &json!({"notes": "easy"})).unwrap();
    assert!(matches!(writes::undo(&mut s, &me(), first["id"].as_str().unwrap()), Err(Error::Conflict(_))));
    let undone = writes::undo(&mut s, &me(), second["id"].as_str().unwrap()).unwrap();
    assert_eq!((&undone[0]["payload"], &undone[0]["reverts"]), (&first["payload"], &second["id"]));
    assert_eq!(undone[0]["prev"], json!([second["id"]]));
    let retracted = writes::undo(&mut s, &me(), undone[0]["id"].as_str().unwrap()).unwrap();
    assert_eq!(retracted[0]["payload"], second["payload"], "undoing an undo writes the version back");
    let target = workout(&mut s);
    let erased = writes::erase(&mut s, &me(), "source_record", &target, false).unwrap();
    assert!(
        invalid(writes::undo(&mut s, &me(), erased[0]["id"].as_str().unwrap())).contains("can be undone, not erase")
    );
    let put = s.history("source_record", &target).unwrap().remove(0);
    let m = invalid(writes::undo(&mut s, &me(), put["id"].as_str().unwrap()));
    assert!(m.contains("can be undone, not erase") || m.contains("isn't undone by hand"), "{m}");
    assert!(matches!(writes::undo(&mut s, &me(), "no-such-event"), Err(Error::NotFound(_))));
}

#[test]
fn undoing_a_log_retracts_the_record() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let first = log(&mut s, "effort", None, effort(5));
    assert!(first.get("batch").is_none(), "a write of one event is no batch");
    let undone = writes::undo(&mut s, &me(), first["id"].as_str().unwrap()).unwrap();
    assert_eq!((undone[0]["op"].as_str(), &undone[0]["payload"]), (Some("retract"), &json!({})));
    assert!(s.current("effort", &rid(&first)).unwrap().is_none());
}

#[test]
fn undoing_the_undo_of_a_remove_removes_it_again() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let r = rid(&log(&mut s, "effort", None, effort(5)));
    let removed = writes::remove(&mut s, &me(), "effort", &r, None).unwrap();
    let back = writes::undo(&mut s, &me(), removed["id"].as_str().unwrap()).unwrap();
    assert!(s.current("effort", &r).unwrap().is_some());
    let again = writes::undo(&mut s, &me(), back[0]["id"].as_str().unwrap()).unwrap();
    assert_eq!(again[0]["op"], "retract");
    assert!(s.current("effort", &r).unwrap().is_none());
}

#[test]
fn a_resolve_keeps_the_kind_version_of_the_version_it_picks() {
    let d = Scratch::new();
    let mut a = open(&d, "a");
    let mut b = peer(&d, &a, "b");
    let r = rid(&log(&mut a, "effort", None, effort(5)));
    sync(&mut a, &mut b);
    let six = writes::edit(&mut a, &me(), "effort", &r, &json!({"metrics": {"reps": {"value": 6}}})).unwrap();
    let seven = writes::edit(&mut b, &me(), "effort", &r, &json!({"metrics": {"reps": {"value": 7}}})).unwrap();
    sync(&mut a, &mut b);
    drop(a);
    let mut a = reopen_with_effort_v2(&d, "a");
    let seen = json!([six["id"], seven["id"]]);
    let kept = writes::resolve(&mut a, &me(), "effort", &r, &six["id"], &seen).unwrap();
    assert_eq!(kept["kind_version"], 1);
}

#[test]
fn a_resolve_names_a_version_it_saw() {
    let d = Scratch::new();
    let mut a = open(&d, "a");
    let mut b = peer(&d, &a, "b");
    let e = log(&mut a, "effort", None, effort(5));
    let r = rid(&e);
    sync(&mut a, &mut b);
    let six = writes::edit(&mut a, &me(), "effort", &r, &json!({"metrics": {"reps": {"value": 6}}})).unwrap();
    let seven = writes::edit(&mut b, &me(), "effort", &r, &json!({"metrics": {"reps": {"value": 7}}})).unwrap();
    sync(&mut a, &mut b);
    assert!(a.counts().unwrap().contains(&("conflicts", 1)));
    assert!(matches!(
        writes::resolve(&mut a, &me(), "effort", "other", &json!("remove"), &json!([e["id"]])),
        Err(Error::NotFound(_))
    ));
    let both = json!([six["id"], seven["id"]]);
    assert!(invalid(writes::resolve(&mut a, &me(), "effort", &r, &e["id"], &both)).contains("is not a version"));
    assert!(invalid(writes::resolve(&mut a, &me(), "effort", &r, &json!(5), &both)).contains("is not a version"));
    let seen = json!([six["id"]]);
    assert!(invalid(writes::resolve(&mut a, &me(), "effort", &r, &seven["id"], &seen)).contains("you saw"));
    for seen in [json!([]), json!(["nope"]), json!(null)] {
        assert!(invalid(writes::resolve(&mut a, &me(), "effort", &r, &six["id"], &seen)).contains("seen must"));
    }
    let kept = writes::resolve(&mut a, &me(), "effort", &r, &seven["id"], &both).unwrap();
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
    let d = Scratch::new();
    let mut a = open(&d, "a");
    let mut b = peer(&d, &a, "b");
    let e = log(&mut a, "effort", None, effort(5));
    let r = rid(&e);
    sync(&mut a, &mut b);
    let six = writes::edit(&mut a, &me(), "effort", &r, &json!({"metrics": {"reps": {"value": 6}}})).unwrap();
    let removed = writes::remove(&mut b, &me(), "effort", &r, None).unwrap();
    sync(&mut a, &mut b);
    let seen = json!([six["id"], removed["id"]]);
    let mut combined = effort(8);
    combined["notes"] = "both".into();
    let written = writes::resolve(&mut a, &me(), "effort", &r, &combined, &seen).unwrap();
    assert_eq!(written["payload"]["notes"], "both");
    let edit = writes::edit(&mut b, &me(), "effort", &r, &json!({"notes": "again"}));
    assert!(matches!(edit, Err(Error::NotFound(_))), "a removed record isn't edited");
    let removed = writes::resolve(&mut b, &me(), "effort", &r, &json!("remove"), &seen).unwrap();
    assert_eq!(removed["op"], "retract");
}

#[test]
fn an_overlay_conflict_is_listed_and_resolved() {
    let d = Scratch::new();
    let mut a = open(&d, "a");
    let mut b = peer(&d, &a, "b");
    let target = workout(&mut a);
    sync(&mut a, &mut b);
    let name = |n: &str| json!({"name": n}).as_object().unwrap().clone();
    writes::correct(&mut a, &me(), &target, &name("Morning lift")).unwrap();
    writes::correct(&mut b, &me(), &target, &name("Evening lift")).unwrap();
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
    run(&mut a, "resolve", args).unwrap();
    let kept = a.current("overlay", oid.as_str().unwrap()).unwrap().unwrap();
    assert_eq!(kept["payload"], versions[0]["payload"]);
    assert_eq!(run(&mut a, "conflicts", json!({})).unwrap()["count"], 0);
}

#[test]
fn a_combined_planned_session_is_held_to_the_planned_session_rules() {
    let d = Scratch::new();
    let mut a = open(&d, "a");
    let mut b = peer(&d, &a, "b");
    let legs = json!({"time": {"start": "2026-03-04T00:00:00", "end": "2026-03-05T00:00:00"}, "name": "Legs",
        "blocks": [{"efforts": [{"activity_id": "barbell_back_squat"}]}]});
    log(&mut a, "planned_session", Some(P), legs.clone());
    sync(&mut a, &mut b);
    let one = writes::edit(&mut a, &me(), "planned_session", P, &json!({"name": "A"})).unwrap();
    let two = writes::edit(&mut b, &me(), "planned_session", P, &json!({"name": "B"})).unwrap();
    sync(&mut a, &mut b);
    let seen = json!([one["id"], two["id"]]);
    let mut nowhere = legs.clone();
    nowhere["location_id"] = "nowhere".into();
    let refused = writes::resolve(&mut a, &me(), "planned_session", P, &nowhere, &seen);
    assert!(matches!(&refused, Err(Error::Hinted(_, d)) if d[0]["id"] == "nowhere"), "{refused:?}");
    let kept = writes::resolve(&mut a, &me(), "planned_session", P, &legs, &seen).unwrap();
    assert_eq!(kept["payload"]["blocks"][0]["efforts"][0]["id"], format!("{P}.0.0"));
    assert!(a.conflicts("planned_session", P).unwrap().is_empty());
}

#[test]
fn a_session_erased_with_its_efforts_leaves_one_moved_away() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let (one, two) =
        (log(&mut s, "session", None, json!({"name": "One"})), log(&mut s, "session", None, json!({"name": "Two"})));
    let in_session = |e: &Value| {
        let mut p = effort(5);
        p["links"] = json!({"part_of": {"kind": "session", "id": rid(e)}});
        p
    };
    let (kept, moved) = (log(&mut s, "effort", None, in_session(&one)), log(&mut s, "effort", None, in_session(&one)));
    writes::edit(&mut s, &me(), "effort", &rid(&moved), &json!({"links": {"part_of": {"id": rid(&two)}}})).unwrap();
    let erased: Vec<_> = writes::erase(&mut s, &me(), "session", &rid(&one), true).unwrap().iter().map(rid).collect();
    assert_eq!(erased, [rid(&one), rid(&kept)]);
}

#[test]
fn a_planned_session_can_be_removed_and_erased() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let plan = || json!({"time": {"start": "2026-03-04T00:00:00", "end": "2026-03-05T00:00:00"}, "name": "Legs", "blocks": [{"efforts": [{"activity_id": "ab_wheel_rollout"}]}]});
    let removed = log(&mut s, "planned_session", None, plan());
    writes::remove(&mut s, &me(), "planned_session", &rid(&removed), None).unwrap();
    let erased = log(&mut s, "planned_session", None, plan());
    writes::erase(&mut s, &me(), "planned_session", &rid(&erased), false).unwrap();
}

#[test]
fn a_new_registry_rebuilds_what_is_read_from_the_logbook() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let zone = new("setting", Some("home_zone"), json!({"value": "Europe/Paris"}));
    writes::log(&mut s, &me(), &[zone]).unwrap();
    drop(s);
    let mut registry: Value = serde_json::from_str(REGISTRY).unwrap();
    registry["settings"].as_object_mut().unwrap().remove("home_zone");
    let s = d.open("a", Options { contract: Arc::new(Contract::new(registry).unwrap()), ..at(NOW, -300) });
    assert_eq!(s.current("setting", "home_zone").unwrap(), None);
    drop(s);
    assert!(open(&d, "a").current("setting", "home_zone").unwrap().is_some());
}

#[test]
fn a_new_library_rebuilds_its_activities() {
    let d = Scratch::new();
    drop(open(&d, "a"));
    let activities: Vec<Map<String, Value>> = Library::shipped()
        .unwrap()
        .by_id()
        .iter()
        .filter(|(id, _)| *id != "ab_wheel_rollout")
        .map(|(id, p)| {
            let mut a = p.as_object().unwrap().clone();
            a.insert("id".into(), id.clone().into());
            a
        })
        .collect();
    let s = d.open("a", Options { library: Arc::new(Library::new(activities).unwrap()), ..at(NOW, -300) });
    assert!(reads::swap_list(&s, "ab_wheel_rollout", None, 5).is_err());
    drop(s);
    assert!(reads::swap_list(&open(&d, "a"), "ab_wheel_rollout", None, 5).is_ok());
}

#[test]
fn a_rebuild_clears_rows_no_record_wrote() {
    let d = Scratch::new();
    drop(open(&d, "a"));
    let path = d.0.join("a.db");
    let stray = "INSERT INTO locations VALUES ('stray', 'Stray')";
    rusqlite::Connection::open(&path).unwrap().execute(stray, []).unwrap();
    open(&d, "a").rebuild().unwrap();
    let count = "SELECT count(*) FROM locations WHERE id = 'stray'";
    let left: i64 = rusqlite::Connection::open(&path).unwrap().query_row(count, [], |r| r.get(0)).unwrap();
    assert_eq!(left, 0);
}

#[test]
fn a_new_shape_remakes_the_derived_tables() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    log(&mut s, "location", Some("home"), json!({"name": "Home"}));
    drop(s);
    let path = d.0.join("a.db");
    let older = "DROP TABLE locations; CREATE TABLE locations (id TEXT PRIMARY KEY);
        UPDATE meta SET value = 'older' WHERE key = 'shape'";
    rusqlite::Connection::open(&path).unwrap().execute_batch(older).unwrap();
    drop(open(&d, "a"));
    let name = "SELECT name FROM locations WHERE id = 'home'";
    let conn = rusqlite::Connection::open(&path).unwrap();
    assert_eq!(conn.query_row(name, [], |r| r.get::<_, String>(0)).unwrap(), "Home");
}

#[test]
fn a_corrected_start_drops_an_end_the_source_later_moves_before_it() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let target = workout(&mut s);
    let start = json!({"time": {"start": "2026-03-02T10:30:00-05:00"}});
    writes::correct(&mut s, &me(), &target, start.as_object().unwrap()).unwrap();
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
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let w = json!({"id": "w1", "start": "2026-03-02T15:00:00Z", "end": "2026-03-02T16:00:00Z",
        "timezone_offset": "-05:00", "sport_name": "weightlifting", "updated_at": "2026-03-02T17:00:00Z",
        "score_state": "SCORED", "score": {"strain": 9.5}});
    let twice = [("workout".to_string(), "w1".to_string(), w.clone()), ("workout".into(), "w1".into(), w)];
    assert_eq!(sources::ingest(&mut s, "whoop", &twice, &[]).unwrap().len(), 1);
}

#[test]
fn an_import_skips_what_was_erased_deleted_or_already_taken() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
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
    writes::erase(&mut s, &me(), "source_record", &target, false).unwrap();
    assert_eq!(taken(&mut s, &sent("w1", "2026-03-03T17:00:00Z"), &[]), 0);
}

#[test]
fn a_workout_its_source_deleted_stays_gone_when_its_overlay_goes() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let target = workout(&mut s);
    let overlay = writes::exclude(&mut s, &me(), &target, None).unwrap();
    sources::ingest(&mut s, "whoop", &[], &[("workout".into(), "w1".into())]).unwrap();
    writes::remove(&mut s, &me(), "overlay", &rid(&overlay), None).unwrap();
    assert_eq!(s.rows("SELECT id FROM source_records", &[]).unwrap(), Vec::<Vec<_>>::new());
}

#[test]
fn an_import_may_send_a_record_and_delete_it() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let w = json!({"id": "w1", "start": "2026-03-02T15:00:00Z", "end": "2026-03-02T16:00:00Z",
        "timezone_offset": "-05:00", "sport_name": "weightlifting", "updated_at": "2026-03-01T17:00:00Z",
        "score_state": "SCORED", "score": {"strain": 9.5}});
    let sent = [("workout".to_string(), "w1".to_string(), w)];
    assert_eq!(sources::ingest(&mut s, "whoop", &sent, &[("workout".into(), "w1".into())]).unwrap().len(), 2);
    assert!(s.records("source_record").unwrap().is_empty());
}

#[test]
fn samples_go_in_one_batch_with_their_device_names_made_plain() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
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
    let d = Scratch::new();
    let mut s = open(&d, "a");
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
    let d = Scratch::new();
    let mut a = open(&d, "a");
    workout(&mut a);
    let import = a.events(0).unwrap().pop().unwrap();
    let mut forged = open(&d, "forged");
    forged.adopt(&a.store_id(), &"0".repeat(64)).unwrap();
    let taken = [peer(&d, &a, "b"), forged].map(|mut s| s.accept(&import).unwrap().0);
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
    let d = Scratch::new();
    let mut a = open(&d, "a");
    let mut b = peer(&d, &a, "b");
    let mut event = log(&mut a, "effort", None, effort(5));
    event["payload"]["metrics"]["reps"]["value"] = serde_json::from_str("1e400").unwrap();
    let (outcome, reason) = b.accept(&event).unwrap();
    assert_eq!(outcome, Outcome::Rejected);
    assert!(reason.starts_with("numbers must be finite"), "{reason}");
}

#[test]
fn a_store_joins_another_only_by_a_store_id_and_key() {
    let d = Scratch::new();
    let a = open(&d, "a");
    let mut b = open(&d, "b");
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
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let target = secret_workout(&mut s);
    assert!(secret_on_disk(&d, "a"));
    writes::erase(&mut s, &me(), "source_record", &target, false).unwrap();
    assert!(!s.compact_pending().unwrap());
    assert!(!secret_on_disk(&d, "a"));
}

#[test]
fn an_erase_while_another_program_reads_finishes_on_the_next_write() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let target = secret_workout(&mut s);
    let reader = rusqlite::Connection::open(d.0.join("a.db")).unwrap();
    reader.execute_batch("BEGIN").unwrap();
    let _: i64 = reader.query_row("SELECT count(*) FROM events", [], |r| r.get(0)).unwrap();
    writes::erase(&mut s, &me(), "source_record", &target, false).unwrap();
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
    let d = Scratch::new();
    let mut a = open(&d, "a");
    let mut b = peer(&d, &a, "b");
    let id = rid(&log(&mut a, "effort", None, effort(5)));
    b.accept_many(&a.events(0).unwrap()).unwrap();
    writes::erase(&mut a, &me(), "effort", &id, false).unwrap();
    writes::erase(&mut b, &me(), "effort", &id, false).unwrap();
    let theirs: Vec<Value> = b.events(0).unwrap().into_iter().filter(|e| e["op"] == "erase").collect();
    let reader = rusqlite::Connection::open(d.0.join("a.db")).unwrap();
    reader.execute_batch("BEGIN").unwrap();
    let _: i64 = reader.query_row("SELECT count(*) FROM events", [], |r| r.get(0)).unwrap();
    a.accept_many(&theirs).unwrap();
    assert!(!a.compact_pending().unwrap(), "nothing was blanked, so nothing waits");
}

#[test]
fn a_list_marks_a_record_a_newer_byobot_also_wrote() {
    let d = Scratch::new();
    let mut a = open(&d, "a");
    let b = peer(&d, &a, "b");
    let (edited, kept) = (rid(&log(&mut a, "effort", None, effort(5))), rid(&log(&mut a, "effort", None, effort(6))));
    drop(b);
    let mut b = reopen_with_effort_v2(&d, "b");
    sync(&mut a, &mut b);
    writes::edit(&mut b, &me(), "effort", &edited, &json!({"notes": "easy"})).unwrap();
    sync(&mut a, &mut b);
    let listed = reads::list(&a, "effort", &Map::new(), reads::Detail::Full, 10).unwrap();
    let marked: Vec<(&str, bool)> =
        listed["items"].as_array().unwrap().iter().map(|e| (e["id"].as_str().unwrap(), e["newer"] == true)).collect();
    assert_eq!(marked.len(), 2);
    assert!(marked.contains(&(edited.as_str(), true)) && marked.contains(&(kept.as_str(), false)));
    let counts: std::collections::BTreeMap<_, _> = a.counts().unwrap().into_iter().collect();
    assert_eq!((counts["events"], counts["records"], counts["conflicts"], counts["newer"]), (3, 2, 0, 1));
}

#[test]
fn a_record_a_newer_byobot_wrote_can_be_erased_but_not_changed() {
    let d = Scratch::new();
    let mut a = open(&d, "a");
    let id = rid(&log(&mut a, "effort", None, effort(5)));
    let b = peer(&d, &a, "b");
    drop(b);
    let mut b = reopen_with_effort_v2(&d, "b");
    sync(&mut a, &mut b);
    writes::edit(&mut b, &me(), "effort", &id, &json!({"notes": "easy"})).unwrap();
    sync(&mut a, &mut b);
    let refused = |r: Result<Value, Error>| matches!(r, Err(Error::Conflict(m)) if m.contains("newer byobot"));
    assert!(refused(writes::edit(&mut a, &me(), "effort", &id, &json!({"notes": "hard"}))));
    assert!(refused(writes::remove(&mut a, &me(), "effort", &id, None)));
    writes::erase(&mut a, &me(), "effort", &id, false).unwrap();
    assert!(a.record("effort", &id).unwrap().is_some_and(|r| r.erased));
}

#[test]
fn a_setting_is_set_again_over_versions_nothing_here_reads() {
    let d = Scratch::new();
    let mut a = open(&d, "a");
    let zone = |name: &str| json!({"value": name});
    let first = log(&mut a, "setting", Some("home_zone"), zone("Europe/Oslo"));
    let mut b = peer(&d, &a, "b");
    let unread: Vec<Value> = (0..MAX_PREV + 6)
        .map(|n| {
            let mut e = first.clone();
            (e["id"], e["schema_version"]) = (format!("018f0000-0000-7000-8000-0000000000{n:02}").into(), json!(1000));
            e
        })
        .collect();
    b.accept(&first).unwrap();
    for store in [&mut a, &mut b] {
        store.accept_many(&unread).unwrap();
    }
    let newer = |s: &Store| s.counts().unwrap().into_iter().find(|(k, _)| *k == "newer").unwrap().1;
    let now = |s: &Store| s.current("setting", "home_zone").unwrap().unwrap()["payload"]["value"].clone();

    writes::edit(&mut b, &me(), "setting", "home_zone", &zone("Europe/Rome")).unwrap();
    assert_eq!(newer(&b), 1, "one write names only so many versions");
    writes::edit(&mut b, &me(), "setting", "home_zone", &zone("Europe/Paris")).unwrap();
    assert_eq!(newer(&b), 0);
    sync(&mut a, &mut b);
    assert_eq!([now(&a), now(&b)], ["Europe/Paris", "Europe/Paris"]);
    assert!(a.conflicts("setting", "home_zone").unwrap().is_empty());
}

#[test]
fn a_setting_only_a_newer_byobot_wrote_can_still_be_set() {
    let d = Scratch::new();
    let mut a = open(&d, "a");
    let mut unread = log(&mut a, "setting", Some("home_zone"), json!({"value": "Europe/Oslo"}));
    let mut b = peer(&d, &a, "b");
    unread["schema_version"] = json!(1000);
    b.accept(&unread).unwrap();
    assert!(b.current("setting", "home_zone").unwrap().is_none());
    let set = log(&mut b, "setting", Some("home_zone"), json!({"value": "Europe/Rome"}));
    assert_eq!(set["prev"], json!([unread["id"]]));
    assert_eq!(b.current("setting", "home_zone").unwrap().unwrap()["id"], set["id"]);
}

#[test]
fn a_device_whose_clock_runs_days_ahead_is_named() {
    let d = Scratch::new();
    let mut a = open(&d, "a");
    let mut b = d.open("b", at(NOW + 2 * 86_400_000_000, 0));
    let key: String = a.store_key().iter().map(|x| format!("{x:02x}")).collect();
    b.adopt(&a.store_id(), &key).unwrap();
    let written = log(&mut b, "effort", None, effort(5));
    a.accept(&written).unwrap();
    let hlc = written["hlc"].as_str().unwrap().to_string();
    let warned = [(crate::world::device("b"), hlc, "2026-03-02T10:00:00.000-05:00".into())];
    assert_eq!(a.clock_warnings().unwrap(), warned);
    let dragged = log(&mut a, "effort", None, effort(6));
    let mut c = peer(&d, &a, "c");
    c.accept(&dragged).unwrap();
    assert_eq!(a.clock_warnings().unwrap(), warned, "a's own write carries b's clock but a's wall time");
    assert!(c.clock_warnings().unwrap().is_empty(), "nor is a named where its write is relayed");
}

#[test]
fn an_erased_event_sent_again_whole_is_a_duplicate() {
    let d = Scratch::new();
    let mut a = open(&d, "a");
    let mut b = peer(&d, &a, "b");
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
    writes::erase(&mut a, &me(), "source_record", &target, false).unwrap();
    let taken: Vec<Outcome> = whole.iter().map(|e| a.accept(e).unwrap().0).collect();
    assert!(taken.iter().all(|o| *o == Outcome::Duplicate), "{taken:?}");
    let mut changed = effort.clone();
    changed["payload"]["notes"] = json!("other");
    assert_eq!(a.accept(&changed).unwrap().0, Outcome::Rejected);
}

#[test]
fn a_blank_copy_is_taken_only_with_its_erase() {
    let d = Scratch::new();
    let mut a = open(&d, "a");
    let mut b = peer(&d, &a, "b");
    let written = log(&mut a, "effort", None, effort(5));
    writes::erase(&mut a, &me(), "effort", written["record"]["id"].as_str().unwrap(), false).unwrap();
    let held = a.events(0).unwrap();
    let (blank, erase) = (&held[0], &held[1]);
    assert_eq!(b.accept(blank).unwrap().0, Outcome::Rejected, "nothing is blanked without an erase");
    let taken: Vec<Outcome> =
        b.accept_many(&[erase.clone(), blank.clone()]).unwrap().into_iter().map(|t| t.0).collect();
    assert_eq!(taken, [Outcome::Accepted, Outcome::Accepted]);
}

#[cfg(unix)]
#[test]
fn a_store_is_readable_by_its_owner_alone() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let d = Scratch::new();
    let folder = d.0.join("nested");
    let path = folder.join("a.db");
    let mut first = Store::open(&path, Options::new().unwrap()).unwrap();
    assert_eq!((mode(&folder), mode(&path)), (0o700, 0o600));
    log(&mut first, "effort", None, effort(5));
    let wal = folder.join("a.db-wal");
    for f in [&path, &wal] {
        std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o644)).unwrap();
    }
    let _second = Store::open(&path, Options::new().unwrap()).unwrap();
    assert_eq!((mode(&path), mode(&wal)), (0o600, 0o600));
}

#[test]
fn each_new_store_gets_its_own_key_and_device_id() {
    let d = Scratch::new();
    let open = |name: &str| Store::open(d.0.join(name), Options::new().unwrap()).unwrap();
    let (a, b) = (open("a.db"), open("b.db"));
    assert_ne!(a.store_key(), b.store_key());
    assert_eq!(a.store_key().len(), 32);
    assert_ne!(a.device_id(), b.device_id());
    assert_eq!(uuid::Uuid::parse_str(&a.device_id()).unwrap().get_version_num(), 7);
}

#[test]
fn a_planned_session_is_checked_whole_before_what_it_names() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let long = "a".repeat(200_000);
    let efforts: Vec<Value> = (0..5).map(|i| json!({"activity_id": format!("{long}{i}")})).collect();
    let plan = json!({"time": {"start": "2026-11-25T00:00:00", "end": "2026-11-26T00:00:00"}, "name": "Legs", "blocks": [{"efforts": efforts}]});
    let m = invalid(writes::log(&mut s, &me(), &[new("planned_session", None, plan)]));
    assert!(m.starts_with("blocks/0/efforts/0/activity_id: "), "the schema refuses it before any id is looked up");
}

#[test]
fn a_parent_of_any_kind_is_kept_and_reads_as_unattached() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let class = json!({"part_of": {"kind": "class", "id": "019aa000-0000-7000-8000-000000000199"}});
    let mut set = effort(5);
    set["links"] = class.clone();
    let set = rid(&log(&mut s, "effort", None, set));
    let day = json!({"time": {"start": "2026-03-04T00:00:00", "end": "2026-03-05T00:00:00"}, "name": "Legs", "links": class,
        "blocks": [{"efforts": [{"activity_id": "ab_wheel_rollout"}]}]});
    log(&mut s, "planned_session", None, day);
    let listed = reads::list(&s, "effort", &Map::new(), reads::Detail::Full, 10).unwrap();
    let found = &listed["items"][0];
    assert_eq!((found["id"].as_str(), &found["session_id"]), (Some(set.as_str()), &Value::Null));
}

#[test]
fn an_observation_keeps_its_reference_range() {
    let d = Scratch::new();
    let mut s = open(&d, "a");
    let range = json!({"max": 99, "text": "Fasting"});
    log(
        &mut s,
        "observation",
        None,
        json!({"code": "blood_glucose", "value": 94, "unit": "mg/dL",
        "modality": "sensed", "reference": range}),
    );
    let listed = reads::list(&s, "observation", &Map::new(), reads::Detail::Full, 10).unwrap();
    assert_eq!(listed["items"][0]["reference"], range);
}

#[test]
fn an_erase_blanks_each_reason_and_a_whole_copy_after_it_is_a_duplicate() {
    let d = Scratch::new();
    let mut a = open(&d, "a");
    let mut b = peer(&d, &a, "b");
    let e = log(&mut a, "effort", None, effort(5));
    let gone = writes::remove(&mut a, &me(), "effort", &rid(&e), Some("example_secret_sport")).unwrap();
    assert!(secret_on_disk(&d, "a"));
    writes::erase(&mut a, &me(), "effort", &rid(&e), false).unwrap();
    assert!(!secret_on_disk(&d, "a"));
    let held = a.event(gone["id"].as_str().unwrap()).unwrap().unwrap();
    assert_eq!((held.get("reason"), &held["erased_by"].is_string()), (None, &true));
    assert_eq!(a.accept(&gone).unwrap().0, Outcome::Duplicate);
    sync(&mut a, &mut b);
    assert!(b.events(0).unwrap().iter().all(|e| e.get("reason").is_none()));
}
