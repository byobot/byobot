//! The sync protocol: phones and their server as replicas of one store, over answers lost, repeated, late and
//! cut short, and a server restored from an older backup.

use byobot_core::error::Error;
use byobot_core::sources;
use byobot_core::store::Store;
use byobot_core::sync::{self, Applied};
use byobot_core::table::command_named;
use byobot_core::writes::{self, New};
use serde_json::{Value, json};

use crate::scenarios::whoop_workout;
use crate::world::{Scratch, at, snapshot};

const NOW: i64 = 1_772_463_600_000_000; // 2026-03-02T15:00:00Z
const LIMIT: usize = 3;

fn open(d: &Scratch, name: &str) -> Store {
    d.open(name, at(NOW, -300))
}

fn effort(s: &mut Store, reps: i64) -> Value {
    let payload = json!({"activity_id": "barbell_back_squat", "time": {"start": "2026-03-02T10:00:00-05:00"},
        "metrics": {"reps": {"value": reps}}});
    let new = New { kind: "effort".into(), id: None, payload };
    writes::log(s, &json!({"kind": "human", "id": "me"}), &[new]).unwrap().remove(0)
}

fn ask(phone: &Store) -> Value {
    sync::request(phone, LIMIT).unwrap()
}

fn answer(server: &mut Store, request: &Value) -> Value {
    sync::serve(server, request, LIMIT).unwrap()
}

/// One exchange.
fn exchange(phone: &mut Store, server: &mut Store) -> Applied {
    let a = answer(server, &ask(phone));
    sync::apply(phone, &a).unwrap()
}

/// Exchanges until neither side has anything the other lacks.
fn settle(phone: &mut Store, server: &mut Store) {
    for _ in 0..100 {
        if exchange(phone, server) == (Applied::Synced { more: false }) {
            return;
        }
    }
    panic!("sync didn't settle");
}

fn ids(s: &Store) -> Vec<String> {
    let mut ids: Vec<String> = s.events(0).unwrap().iter().map(|e| e["id"].as_str().unwrap().into()).collect();
    ids.sort();
    ids
}

#[track_caller]
fn same(a: &Store, b: &Store) {
    assert_eq!(ids(a), ids(b));
    assert_eq!(snapshot(a)["records"], snapshot(b)["records"]);
}

#[test]
fn a_new_phone_takes_the_servers_store_and_both_sides_end_with_everything() {
    let d = Scratch::new();
    let (mut server, mut phone) = (open(&d, "server"), open(&d, "phone"));
    for reps in 1..8 {
        effort(&mut server, reps);
    }
    settle(&mut phone, &mut server);
    assert_eq!(phone.store_id(), server.store_id());
    assert_eq!(phone.store_key(), server.store_key());
    for reps in 8..12 {
        effort(&mut phone, reps);
    }
    settle(&mut phone, &mut server);
    same(&phone, &server);
}

#[test]
fn events_a_phone_pulled_are_not_sent_back() {
    let d = Scratch::new();
    let (mut server, mut phone) = (open(&d, "server"), open(&d, "phone"));
    effort(&mut server, 5);
    assert_eq!(exchange(&mut phone, &mut server), Applied::Synced { more: false });
    assert_eq!(ask(&phone)["events"], json!([]));
}

/// A WHOOP workout and an erased effort beside `reps` efforts, so a logbook holds signed and blank events.
fn logbook(s: &mut Store, workout: &str, reps: std::ops::Range<i64>) {
    let raw = whoop_workout(workout, "2026-03-02T10:00:00Z", "2026-03-02T10:50:00Z", "2026-03-02T11:00:00Z", 9.0, None);
    sources::ingest(s, "whoop", &[("workout".into(), workout.into(), raw)], &[]).unwrap();
    let gone = effort(s, 99);
    writes::erase(s, &json!({"kind": "human", "id": "me"}), "effort", gone["record"]["id"].as_str().unwrap(), false)
        .unwrap();
    for n in reps {
        effort(s, n);
    }
}

#[test]
fn a_store_that_has_never_synced_names_no_store_and_holds_nothing() {
    let d = Scratch::new();
    let (mut server, mut phone) = (open(&d, "server"), open(&d, "phone"));
    assert!(!sync::synced(&phone).unwrap());
    let first = ask(&phone);
    assert_eq!(first, json!({"sync": 1, "pulled": 0, "pushed": 0, "events": []}));
    assert_eq!(answer(&mut server, &first)["store_key"].as_str().unwrap().len(), 64);
    effort(&mut phone, 5);
    assert!(matches!(sync::request(&phone, LIMIT), Err(Error::Conflict(_))));
    let mut sneaky = first.clone();
    sneaky["events"] = json!([effort(&mut server, 6)]);
    assert!(matches!(sync::serve(&mut server, &sneaky, LIMIT), Err(Error::Invalid(_))));
    let mut ahead = first;
    ahead["pulled"] = json!(1);
    assert!(matches!(sync::serve(&mut server, &ahead, LIMIT), Err(Error::Invalid(_))));
}

#[test]
fn a_new_phone_takes_its_store_once_however_its_first_answers_arrive() {
    let d = Scratch::new();
    let mut server = open(&d, "server");
    for reps in 1..8 {
        effort(&mut server, reps);
    }
    let mut phone = open(&d, "phone");
    let (first, second) = (answer(&mut server, &ask(&phone)), answer(&mut server, &ask(&phone)));
    let mut moved = open(&d, "moved");
    let other = answer(&mut moved, &ask(&phone));
    assert_eq!(sync::apply(&mut phone, &second).unwrap(), Applied::Synced { more: true });
    assert!(sync::synced(&phone).unwrap());
    sync::apply(&mut phone, &first).unwrap();
    assert!(matches!(sync::apply(&mut phone, &other), Err(Error::Invalid(_))), "a first answer from another store");
    assert_eq!(phone.store_id(), server.store_id());
    settle(&mut phone, &mut server);
    same(&phone, &server);
}

#[test]
fn a_phone_whose_server_holds_another_store_keeps_everything_and_counts_it_unsent() {
    let d = Scratch::new();
    let mut old = open(&d, "old");
    effort(&mut old, 5);
    let mut phone = phone_of(&d, &mut old, "phone");
    logbook(&mut phone, "9a1b0000-0000-4000-8000-0000000000e1", 1..3);
    assert_eq!(sync::unsent(&phone).unwrap(), ids(&phone).len() as i64 - 1);
    settle(&mut phone, &mut old);
    assert_eq!(sync::unsent(&phone).unwrap(), 0);
    let held = ids(&phone);
    let mut new = open(&d, "new");
    effort(&mut new, 7);
    assert_eq!(exchange(&mut phone, &mut new), Applied::OtherStore);
    assert_eq!((ids(&phone), ids(&new).len()), (held.clone(), 1));
    assert_eq!(sync::unsent(&phone).unwrap(), held.len() as i64, "the new server holds none of it");
    let mut restored = open(&d, "restored");
    restored.restore(phone.export().unwrap().iter().map(String::as_str)).unwrap();
    settle(&mut phone, &mut restored);
    assert_eq!(sync::unsent(&phone).unwrap(), 0);
    same(&phone, &restored);
}

#[test]
fn a_malformed_request_or_answer_is_refused_and_nothing_changes() {
    let d = Scratch::new();
    let (mut server, mut phone) = (open(&d, "server"), open(&d, "phone"));
    effort(&mut server, 5);
    let mut request = ask(&phone);
    request["extra"] = json!(1);
    assert!(matches!(sync::serve(&mut server, &request, LIMIT), Err(Error::Invalid(_))));
    let mut reply = answer(&mut server, &ask(&phone));
    reply["status"] = json!("maybe");
    let before = ids(&phone);
    assert!(matches!(sync::apply(&mut phone, &reply), Err(Error::Invalid(_))));
    assert_eq!(ids(&phone), before);
    assert_ne!(phone.store_id(), server.store_id());
}

fn phone_of(d: &Scratch, server: &mut Store, name: &str) -> Store {
    let mut phone = open(d, name);
    settle(&mut phone, server);
    phone
}

#[test]
fn lost_repeated_and_late_answers_still_settle() {
    let d = Scratch::new();
    let mut server = open(&d, "server");
    effort(&mut server, 1);
    let (mut p1, mut p2) = (phone_of(&d, &mut server, "p1"), phone_of(&d, &mut server, "p2"));
    let mut kept = vec![];
    for reps in 2..10 {
        effort(&mut p1, reps);
        effort(&mut p2, reps + 100);
        let a = answer(&mut server, &ask(&p1));
        if reps % 3 == 0 {
            kept.push(a); // lost now, delivered late
        } else {
            sync::apply(&mut p1, &a).unwrap();
            sync::apply(&mut p1, &a).unwrap();
        }
        exchange(&mut p2, &mut server);
    }
    for a in kept {
        sync::apply(&mut p1, &a).unwrap();
    }
    for _ in 0..2 {
        settle(&mut p1, &mut server);
        settle(&mut p2, &mut server);
    }
    same(&p1, &server);
    same(&p2, &server);
}

#[test]
fn a_server_restored_from_an_older_backup_gets_back_what_its_phones_hold() {
    let d = Scratch::new();
    let mut server = open(&d, "server");
    effort(&mut server, 1);
    let mut phone = phone_of(&d, &mut server, "phone");
    let backup = server.export().unwrap();
    for reps in 2..6 {
        effort(&mut server, reps);
    }
    effort(&mut phone, 50);
    settle(&mut phone, &mut server);
    let mut restored = open(&d, "restored");
    restored.restore(backup.iter().map(String::as_str)).unwrap();
    assert_eq!(exchange(&mut phone, &mut restored), Applied::Reset);
    settle(&mut phone, &mut restored);
    same(&phone, &server);
    same(&restored, &server);
}

#[test]
fn a_restore_that_lost_nothing_keeps_the_phones_place() {
    let d = Scratch::new();
    let mut server = open(&d, "server");
    effort(&mut server, 1);
    let mut phone = phone_of(&d, &mut server, "phone");
    let mut restored = open(&d, "restored");
    restored.restore(server.export().unwrap().iter().map(String::as_str)).unwrap();
    assert_eq!(exchange(&mut phone, &mut restored), Applied::Synced { more: false });
}

#[test]
fn an_erase_reaches_every_replica_and_blank_copies_follow_it() {
    let d = Scratch::new();
    let mut server = open(&d, "server");
    let mut p1 = phone_of(&d, &mut server, "p1");
    for reps in 1..6 {
        effort(&mut p1, reps);
    }
    let target = effort(&mut p1, 6);
    let rid = target["record"]["id"].as_str().unwrap();
    writes::erase(&mut p1, &json!({"kind": "human", "id": "me"}), "effort", rid, false).unwrap();
    settle(&mut p1, &mut server);
    let p2 = phone_of(&d, &mut server, "p2");
    for s in [&server, &p2] {
        let held = s.event(target["id"].as_str().unwrap()).unwrap().unwrap();
        assert_eq!((held["payload"].clone(), held.get("erased_by").is_some()), (json!({}), true));
    }
    same(&p2, &p1);
}

#[test]
fn a_refused_event_is_kept_on_the_phone_with_a_short_reason() {
    let d = Scratch::new();
    let mut server = open(&d, "server");
    let mut phone = phone_of(&d, &mut server, "phone");
    let mine = effort(&mut phone, 5);
    let mut forged = mine.clone();
    forged["payload"]["notes"] = json!("other");
    server.accept(&forged).unwrap();
    settle(&mut phone, &mut server);
    let refused = |phone: &mut Store| -> Value {
        let me = json!({"kind": "agent", "id": "coach"});
        command_named("sync refused").unwrap().run(phone, &me, Default::default()).unwrap()
    };
    let id = mine["id"].clone();
    assert_eq!(refused(&mut phone)["items"], json!([{"id": id, "reason": "id reused with other content"}]));
    let mut long = answer(&mut server, &ask(&phone));
    long["refused"] = json!([{"id": id, "reason": "y".repeat(1000)}]);
    sync::apply(&mut phone, &long).unwrap();
    assert_eq!(refused(&mut phone)["items"][0]["reason"].as_str().unwrap().len(), 200);
    assert_eq!(refused(&mut server)["count"], 0, "a server keeps no refusals");
}

#[test]
fn a_refusal_outlives_another_store_and_a_restore() {
    let d = Scratch::new();
    let mut server = open(&d, "server");
    effort(&mut server, 1);
    let mut phone = phone_of(&d, &mut server, "phone");
    let mine = effort(&mut phone, 5);
    let mut forged = mine.clone();
    forged["payload"]["notes"] = json!("other");
    server.accept(&forged).unwrap();
    let backup = server.export().unwrap();
    assert_eq!(exchange(&mut phone, &mut server), Applied::Synced { more: false });
    assert_eq!(sync::unsent(&phone).unwrap(), 1, "the refused event");
    let late = answer(&mut server, &sync::request(&phone, 0).unwrap());
    let mut moved = open(&d, "moved");
    assert_eq!(exchange(&mut phone, &mut moved), Applied::OtherStore);
    let mut restored = open(&d, "restored");
    restored.restore(backup.iter().map(String::as_str)).unwrap();
    sync::apply(&mut phone, &late).unwrap();
    settle(&mut phone, &mut restored);
    let refused = phone.rows("SELECT event_id FROM refused", &[]).unwrap();
    assert_eq!(refused.len(), 1, "the phone still shows its refused event");
    assert_eq!(sync::unsent(&phone).unwrap(), 1);
}

#[test]
fn an_event_over_one_mib_is_refused_by_the_server_and_the_phone() {
    let d = Scratch::new();
    let mut server = open(&d, "server");
    let mut phone = phone_of(&d, &mut server, "phone");
    // a later kind version, so only its size is wrong
    let mut big = effort(&mut open(&d, "author"), 5);
    big["kind_version"] = json!(2);
    big["payload"]["x_pad"] = json!("x".repeat(1 << 20));
    let id = big["id"].clone();
    let mut request = ask(&phone);
    request["events"] = json!([big]);
    let refused = answer(&mut server, &request)["refused"].clone();
    assert_eq!(refused, json!([{"id": id, "reason": "the event is over 1048576 bytes"}]));
    let mut sent = answer(&mut server, &ask(&phone));
    sent["events"] = json!([big]);
    sync::apply(&mut phone, &sent).unwrap();
    for s in [&server, &phone] {
        assert_eq!(s.event(id.as_str().unwrap()).unwrap(), None);
    }
}

#[test]
fn an_exchange_stops_adding_events_past_four_mib() {
    let d = Scratch::new();
    let mut server = open(&d, "server");
    let mut phone = phone_of(&d, &mut server, "phone");
    let text = "💪".repeat(3999);
    let plan = json!({"name": "Example plan", "goal": text, "notes": text, "starts_on": "2026-03-02"});
    let plans: Vec<New> = (0..200).map(|_| New { kind: "plan".into(), id: None, payload: plan.clone() }).collect();
    writes::log(&mut phone, &json!({"kind": "human", "id": "me"}), &plans).unwrap();
    let request = sync::request(&phone, sync::BATCH).unwrap();
    let sent = request["events"].as_array().unwrap();
    let bytes: usize = sent.iter().map(|e| e.to_string().len()).sum();
    assert!(sent.len() < 200 && (4 << 20..5 << 20).contains(&bytes), "{} events, {bytes} bytes", sent.len());
}

#[test]
fn a_full_store_takes_erases_and_reads_and_its_phones_wait() {
    let d = Scratch::new();
    let mut server = open(&d, "server");
    let mut phone = phone_of(&d, &mut server, "phone");
    let held = effort(&mut phone, 5);
    settle(&mut phone, &mut server);
    server.limit(1);
    let full = |e: Error| matches!(e, Error::Conflict(m) if m.contains("this logbook is full"));

    let me = json!({"kind": "human", "id": "me"});
    let new = New { kind: "effort".into(), id: None, payload: held["payload"].clone() };
    assert!(full(writes::log(&mut server, &me, &[new]).unwrap_err()));
    effort(&mut phone, 6);
    assert!(full(sync::serve(&mut server, &ask(&phone), LIMIT).unwrap_err()));
    let erase = |rid: &str, id: &str| {
        let mut e = held.clone();
        e.as_object_mut().unwrap().remove("kind_version");
        for (key, value) in [("id", json!(id)), ("op", json!("erase")), ("payload", json!({}))] {
            e[key] = value;
        }
        e["record"]["id"] = rid.into();
        e
    };
    let other = "018f0000-0000-7000-8000-000000000001";
    let unknown = erase(other, "018f0000-0000-7000-8000-000000000002");
    assert!(full(server.accept(&unknown).unwrap_err()), "erases of anything else would still fill it");
    assert_eq!(answer(&mut server, &sync::request(&phone, 0).unwrap())["status"], "ok", "it still sends what it holds");
    assert_eq!(server.export().unwrap().len(), 2);
    let rid = held["record"]["id"].as_str().unwrap();
    writes::erase(&mut server, &me, "effort", rid, false).unwrap();
    let again = erase(rid, "018f0000-0000-7000-8000-000000000003");
    assert!(full(server.accept(&again).unwrap_err()), "a record is erased once");

    server.limit(1 << 30);
    settle(&mut phone, &mut server);
    same(&phone, &server);
}

#[test]
fn a_server_refuses_an_erase_no_command_can_write() {
    let d = Scratch::new();
    let mut server = open(&d, "server");
    let mut phone = phone_of(&d, &mut server, "phone");
    let held = effort(&mut phone, 5);
    let records = [("setting", "home_zone"), ("activity", "barbell_back_squat"), ("activity", "x.example_row")];
    let mut request = ask(&phone);
    request["events"] = records
        .iter()
        .enumerate()
        .map(|(n, (kind, rid))| {
            let mut e = held.clone();
            e.as_object_mut().unwrap().remove("kind_version");
            e["id"] = format!("018f0000-0000-7000-8000-00000000000{n}").into();
            (e["op"], e["payload"], e["record"]) = (json!("erase"), json!({}), json!({"kind": kind, "id": rid}));
            e
        })
        .chain([held.clone()])
        .collect();
    let refused = answer(&mut server, &request)["refused"].clone();
    let reasons: Vec<&str> = refused.as_array().unwrap().iter().map(|r| r["reason"].as_str().unwrap()).collect();
    assert_eq!(refused[0]["id"], request["events"][0]["id"]);
    assert!(reasons.len() == 2 && reasons[0].contains("a setting can't be erased"), "{reasons:?}");
    assert!(reasons[1].contains("a library activity can't be erased"), "{reasons:?}");
    assert_eq!(server.erased().unwrap(), [("activity".to_string(), "x.example_row".to_string())]);
    assert!(server.event(held["id"].as_str().unwrap()).unwrap().is_some(), "the rest of the exchange is taken");
    let zone = New { kind: "setting".into(), id: Some("home_zone".into()), payload: json!({"value": "Europe/Oslo"}) };
    writes::log(&mut server, &json!({"kind": "human", "id": "me"}), &[zone]).unwrap();
}
