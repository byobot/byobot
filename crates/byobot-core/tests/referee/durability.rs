//! Restoring from an export, and erasing.

use byobot_core::sources;
use byobot_core::store::EXPORT_VERSION;
use byobot_core::writes::{self, New};
use byobot_model::Source;
use serde_json::{Map, Value, json};

use crate::scenarios::{ROW, at, edit, effort, erase, key, reps, whoop_workout};
use crate::world::{Intent, World, rid};

fn mark(n: u32) -> String {
    format!("zq-erase-mark-{n}")
}

fn noted(id: &str, mark: &str) -> Intent {
    let payload =
        json!({"activity_id": ROW, "time": {"start": at(0)}, "metrics": {"reps": {"value": 5}}, "notes": mark});
    Intent::Log(vec![("effort".into(), rid("effort", id), payload)])
}

fn renote(id: &str, mark: &str) -> Intent {
    Intent::Edit("effort".into(), rid("effort", id), json!({"notes": mark}))
}

#[track_caller]
fn gone(w: &mut World, name: &str, marks: &[&str]) {
    let held = String::from_utf8_lossy(&w.held_bytes(name)).into_owned();
    let left: Vec<&&str> = marks.iter().filter(|m| held.contains(**m)).collect();
    assert!(left.is_empty(), "{name} still holds {left:?}");
}

fn records(w: &World, name: &str) -> Value {
    w.expected(name)["records"].clone()
}

#[test]
fn a_restored_install_is_the_store_it_came_from() {
    let mut w = World::new();
    w.replica("laptop");
    w.author("laptop", effort("e1", 5, &at(0)));
    w.author("laptop", edit("e1", 8));
    w.author("laptop", effort("e2", 3, &at(1)));
    w.author("laptop", Intent::Remove("effort".into(), rid("effort", "e2")));
    let backup = w.export("laptop");
    w.restore("new_laptop", &backup);
    w.check("new_laptop");
    assert_eq!(w.snapshot("new_laptop"), w.snapshot("laptop"));
    assert_eq!(w.log_digest("new_laptop"), w.log_digest("laptop"));
    w.rebuild("new_laptop");
    w.check("new_laptop");
}

#[test]
fn a_replaced_phone_gets_everything_the_laptop_had() {
    let mut w = World::new();
    w.replica("phone");
    w.replica("laptop");
    w.author("phone", effort("e1", 5, &at(0)));
    w.sync("phone", "laptop");
    w.author("phone", effort("e2", 3, &at(1))); // pending when the phone is lost
    let backup = w.export("laptop");
    w.restore("new_phone", &backup);
    w.check("new_phone");
    assert_eq!(reps(&w, "new_phone", "e1"), Some(5));
    assert!(records(&w, "new_phone").get(key("effort", "e2")).is_none());
    w.author("new_phone", edit("e1", 7));
    w.sync("new_phone", "laptop");
    assert_eq!(reps(&w, "laptop", "e1"), Some(7));
    w.check("laptop");
}

#[test]
fn a_week_old_backup_catches_up_from_the_phone() {
    let mut w = World::new();
    w.replica("laptop");
    w.replica("phone");
    w.author("laptop", effort("e1", 5, &at(0)));
    w.sync("laptop", "phone");
    let backup = w.export("laptop");
    for day in 0..7 {
        w.tick(86_400);
        w.author("phone", effort(&format!("p{day}"), day + 1, &at(day)));
        w.author("laptop", edit("e1", 10 + day));
        w.both_ways(&["laptop", "phone"]);
    }
    w.restore("restored", &backup);
    w.sync("phone", "restored");
    w.check("restored");
    assert_eq!(w.snapshot("restored"), w.snapshot("phone"));
}

fn place(store: &mut byobot_core::store::Store, n: u32) {
    let new =
        New { kind: "location".into(), id: Some(format!("place_{n}")), payload: json!({"name": format!("Place {n}")}) };
    writes::log(store, &json!({"kind": "human", "id": "me"}), &[new]).unwrap();
}

#[test]
fn restoring_needs_an_empty_store() {
    let mut w = World::new();
    let (mut a, mut b) = (w.fresh("a"), w.fresh("b"));
    place(&mut a, 0);
    place(&mut b, 0);
    let lines = a.export().unwrap();
    let err = b.restore(lines.iter().map(String::as_str)).unwrap_err();
    assert!(err.to_string().contains("empty"), "{err}");
}

fn whoop(store: &mut byobot_core::store::Store, id: &str, strain: f64, deleted: &[&str]) -> Vec<Value> {
    let (start, end) = ("2026-03-02T10:00:00.000Z", "2026-03-02T10:50:00.000Z");
    let records = [(
        "workout".to_string(),
        id.to_string(),
        whoop_workout(id, start, end, "2026-03-02T11:00:00.000Z", strain, None),
    )];
    let deleted: Vec<(String, String)> = deleted.iter().map(|d| ("workout".into(), d.to_string())).collect();
    sources::ingest(store, "whoop", &records, &deleted).unwrap()
}

#[test]
fn importing_another_logbook_twice_brings_its_events_in_once() {
    let (mut a, mut b) = (World::new().fresh("a"), World::new().fresh("b"));
    assert_ne!(a.store_key(), b.store_key());
    let (kept, gone, erased) = (
        "9a1b0000-0000-4000-8000-0000000000e1",
        "9a1b0000-0000-4000-8000-0000000000e2",
        "9a1b0000-0000-4000-8000-0000000000e3",
    );
    place(&mut a, 0);
    place(&mut b, 1);
    whoop(&mut a, kept, 11.0, &[]);
    whoop(&mut a, gone, 12.0, &[]);
    whoop(&mut a, erased, 13.0, &[]);
    whoop(&mut a, gone, 14.0, &[]);
    whoop(&mut a, kept, 11.0, &[gone, "9a1b0000-0000-4000-8000-0000000000e4"]);
    let me = json!({"kind": "human", "id": "me"});
    let rid = sources::record_id(&a, "whoop", "workout", erased).unwrap();
    writes::erase(&mut a, &me, "source_record", &rid, false).unwrap();
    let lines = a.export().unwrap();

    let before = b.head().unwrap();
    let err = b.import(lines[..lines.len() - 1].iter().map(String::as_str)).unwrap_err();
    assert!(err.to_string().contains("nothing imported"), "{err}");
    assert_eq!(b.head().unwrap(), before);
    let first = b.import(lines.iter().map(String::as_str)).unwrap();
    assert_eq!(first["events"], json!({"accepted": lines.len() - 1}));
    for line in &lines[1..] {
        let e: Value = serde_json::from_str(line).unwrap();
        let signed = e["record"]["kind"] == "source_record" && e.get("erased_by").is_none();
        assert!(signed || b.event(e["id"].as_str().unwrap()).unwrap().is_some(), "{} keeps its id", e["id"]);
    }
    let again = b.import(lines.iter().map(String::as_str)).unwrap();
    assert_eq!(again["events"], json!({"duplicate": lines.len() - 1}));
    assert_ne!(b.head().unwrap(), before);

    let live = |s: &byobot_core::store::Store, id: &str| {
        s.record("source_record", &sources::record_id(s, "whoop", "workout", id).unwrap())
            .unwrap()
            .map(|r| (r.live, r.erased))
    };
    assert_eq!([kept, gone, erased].map(|id| live(&b, id)), [kept, gone, erased].map(|id| live(&a, id)));
    let current = |s: &byobot_core::store::Store| {
        let rid = sources::record_id(s, "whoop", "workout", gone).unwrap();
        s.current("source_record", &rid).unwrap().map(|e| e["payload"].clone())
    };
    assert_eq!(current(&b), current(&a), "revisions made at one time are current alike");
    assert_eq!([0, 1].map(|n| b.record("location", &format!("place_{n}")).unwrap().is_some()), [true; 2]);
    assert!(whoop(&mut b, kept, 11.0, &[]).is_empty(), "the revision is held as this store signs it");
}

#[test]
fn a_cut_short_export_restores_nothing() {
    let mut w = World::new();
    w.replica("a");
    let mut b = World::new().fresh("b");
    for n in 0..3 {
        place(w.store("a"), n);
    }
    let lines = w.store("a").export().unwrap();
    let err = b.restore(lines[..lines.len() - 1].iter().map(String::as_str)).unwrap_err();
    assert!(err.to_string().contains("cut short"), "{err}");
    assert!(b.is_empty().unwrap());
    assert_ne!(b.store_id(), w.store("a").store_id());
}

#[test]
fn a_damaged_export_restores_nothing() {
    let mut w = World::new();
    w.replica("a");
    for n in 0..3 {
        place(w.store("a"), n);
    }
    let lines = w.store("a").export().unwrap();
    let head: Value = serde_json::from_str(&lines[0]).unwrap();
    let with_head = |change: &dyn Fn(&mut Map<String, Value>)| {
        let mut head = head.as_object().unwrap().clone();
        change(&mut head);
        let mut out = lines.clone();
        out[0] = Value::Object(head).to_string();
        out
    };
    let mut garbled = lines.clone();
    garbled[2] = "{\"id\": ".into();
    let mut repeated = lines.clone();
    repeated[3] = lines[2].clone();
    let cases = [
        (garbled, "line 3 of the export was refused (not an event)"),
        (repeated, "line 4 of the export was refused (the same event as an earlier line)"),
        (with_head(&|h| _ = h.insert("byobot_export".into(), json!(EXPORT_VERSION + 1))), "this version can read"),
        (with_head(&|h| _ = h.remove("store_id")), "the header has no store_id or store_key"),
        (with_head(&|h| _ = h.remove("store_key")), "the header has no store_id or store_key"),
        (with_head(&|h| _ = h.remove("events")), "the header has no events count"),
        (with_head(&|h| _ = h.insert("store_key".into(), json!("not-a-key"))), "64 lowercase hex digits"),
    ];
    let mut elsewhere = World::new();
    for (n, (export, expected)) in cases.into_iter().enumerate() {
        let mut b = elsewhere.fresh(&format!("b{n}"));
        let err = b.restore(export.iter().map(String::as_str)).unwrap_err();
        assert!(err.to_string().contains(expected), "{err}");
        assert!(b.is_empty().unwrap());
        assert_ne!(b.store_id(), w.store("a").store_id());
    }
}

#[test]
fn an_export_with_a_blank_event_and_no_erase_restores_nothing() {
    let mut w = World::new();
    w.replica("a");
    w.author("a", noted("e1", &mark(1)));
    w.author("a", erase("e1"));
    let mut lines = w.store("a").export().unwrap();
    lines.retain(|l| !l.contains("\"op\":\"erase\""));
    let mut head: Value = serde_json::from_str(&lines[0]).unwrap();
    head["events"] = json!(lines.len() - 1);
    lines[0] = head.to_string();
    let mut b = World::new().fresh("b");
    let err = b.restore(lines.iter().map(String::as_str)).unwrap_err();
    assert!(err.to_string().contains("without its erase"), "{err}");
    assert!(b.is_empty().unwrap());
}

#[test]
fn an_erased_record_with_edits_leaves_nothing_anywhere() {
    let mut w = World::new();
    for name in ["phone", "laptop", "old"] {
        w.replica(name);
    }
    w.author("phone", noted("e1", &mark(1)));
    w.author("phone", renote("e1", &mark(2)));
    w.both_ways(&["phone", "laptop", "old"]);
    assert!(String::from_utf8_lossy(&w.held_bytes("laptop")).contains(&mark(1)), "the search would find it");
    w.author("phone", erase("e1"));
    w.sync("phone", "laptop");
    for name in ["phone", "laptop"] {
        w.check(name);
        assert_eq!(w.expected(name)["erased"], json!([key("effort", "e1")]));
        gone(&mut w, name, &[&mark(1), &mark(2)]);
        w.rebuild(name);
        w.check(name);
    }
    w.sync("laptop", "old"); // synced before the erase, and gets it later
    w.check("old");
    gone(&mut w, "old", &[&mark(1), &mark(2)]);
}

#[test]
fn an_edit_arriving_after_the_erase_is_stored_blank() {
    let mut w = World::new();
    w.replica("phone");
    w.replica("laptop");
    w.author("phone", noted("e1", &mark(1)));
    w.sync("phone", "laptop");
    w.author("laptop", renote("e1", &mark(3)));
    w.author("phone", erase("e1"));
    w.both_ways(&["phone", "laptop"]);
    for name in ["phone", "laptop"] {
        w.check(name);
        gone(&mut w, name, &[&mark(1), &mark(3)]);
    }
    assert_eq!(w.log_digest("phone"), w.log_digest("laptop"));
}

#[test]
fn erasing_a_record_in_conflict_ends_the_conflict() {
    let mut w = World::new();
    w.replica("phone");
    w.replica("laptop");
    w.author("phone", noted("e1", &mark(1)));
    w.sync("phone", "laptop");
    w.author("phone", renote("e1", &mark(4)));
    w.author("laptop", renote("e1", &mark(5)));
    w.both_ways(&["phone", "laptop"]);
    assert!(w.expected("phone")["conflicts"].get(key("effort", "e1")).is_some());
    w.author("laptop", erase("e1"));
    w.both_ways(&["phone", "laptop"]);
    for name in ["phone", "laptop"] {
        w.check(name);
        assert_eq!(w.expected(name)["conflicts"], json!({}));
        gone(&mut w, name, &[&mark(1), &mark(4), &mark(5)]);
    }
}

#[test]
fn two_erases_of_one_record_name_the_first_everywhere() {
    let mut w = World::new();
    w.replica("phone");
    w.replica("laptop");
    w.author("phone", noted("e1", &mark(1)));
    w.sync("phone", "laptop");
    let first = w.author("phone", erase("e1"));
    w.author("laptop", renote("e1", &mark(6)));
    w.author("laptop", erase("e1"));
    w.both_ways(&["phone", "laptop"]);
    let first = w.changes[first].events[0]["id"].clone();
    for name in ["phone", "laptop"] {
        w.check(name);
        gone(&mut w, name, &[&mark(1), &mark(6)]);
        // Every replica names the same erase on what it blanked.
        let named: Vec<Value> = w
            .store(name)
            .events(0)
            .unwrap()
            .into_iter()
            .filter(|e| e["op"] != "erase")
            .map(|e| e["erased_by"].clone())
            .collect();
        assert!(!named.is_empty() && named.iter().all(|n| *n == first), "{name}: {named:?}");
    }
}

#[test]
fn an_export_restored_after_an_erase_holds_nothing_of_it() {
    let mut w = World::new();
    w.replica("laptop");
    w.author("laptop", noted("e1", &mark(6)));
    w.author("laptop", erase("e1"));
    let backup = w.export("laptop");
    w.restore("restored", &backup);
    w.check("restored");
    gone(&mut w, "restored", &[&mark(6)]);
}

#[test]
fn an_erased_source_record_and_its_correction_leave_nothing() {
    let mut w = World::new();
    w.replica("laptop");
    w.replica("phone");
    let wid = "9a1b0000-0000-4000-8000-0000000000e1";
    let mut workout = whoop_workout(
        wid,
        "2026-03-02T10:00:00.000Z",
        "2026-03-02T10:50:00.000Z",
        "2026-03-02T11:00:00.000Z",
        12.0,
        None,
    );
    workout["sport_name"] = mark(7).into();
    w.ingest("laptop", "whoop", &[("workout", wid, workout)], &[]);
    let s = Source::new("whoop", "workout", wid);
    w.author("laptop", Intent::Correct(s.clone(), json!({"metrics": {"distance": {"value": 4321.5, "unit": "m"}}})));
    w.sync("laptop", "phone");
    let held = String::from_utf8_lossy(&w.held_bytes("phone")).into_owned();
    assert!(held.contains(&mark(7)) && held.contains("4321.5"));
    w.author("laptop", Intent::EraseSource(s));
    w.sync("laptop", "phone");
    for name in ["laptop", "phone"] {
        w.check(name);
        assert_eq!(w.expected(name)["workouts"], json!([]));
        assert!(w.source_history(name, "whoop", wid).is_empty());
        gone(&mut w, name, &[&mark(7), "4321.5"]);
    }
}
