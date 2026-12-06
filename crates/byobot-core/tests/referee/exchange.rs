//! The sync protocol: phones and their server as replicas of one store, over answers lost, repeated, late and
//! cut short, and a server restored from an older backup.

use byobot_core::error::Error;
use byobot_core::sources;
use byobot_core::store::Store;
use byobot_core::sync::{self, Applied};
use byobot_core::writes::{self, New};
use rusqlite::types::Value as Sql;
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
fn a_new_phone_joins_and_both_sides_end_with_everything() {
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
    assert_eq!(exchange(&mut phone, &mut server), Applied::Joined);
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
fn a_phone_with_a_logbook_joins_a_server_with_one_and_both_end_with_everything() {
    let d = Scratch::new();
    let (mut server, mut phone) = (open(&d, "server"), open(&d, "phone"));
    logbook(&mut server, "9a1b0000-0000-4000-8000-0000000000e1", 1..4);
    logbook(&mut phone, "9a1b0000-0000-4000-8000-0000000000e2", 4..8);
    let (id, mine) = (server.store_id(), snapshot(&phone)["records"].clone());
    assert_eq!(exchange(&mut phone, &mut server), Applied::Joined);
    assert_eq!((phone.store_id(), phone.store_key()), (id.clone(), server.store_key()));
    assert_eq!(snapshot(&phone)["records"], mine, "the phone keeps what it holds");
    settle(&mut phone, &mut server);
    assert_eq!(server.store_id(), id);
    same(&phone, &server);
    assert_eq!(server.records("effort").unwrap().len(), 7);
    assert_eq!(server.records("source_record").unwrap().len(), 2);
    let mut empty = open(&d, "empty");
    settle(&mut empty, &mut server);
    same(&empty, &server);
}

#[test]
fn a_phone_brings_its_logbook_to_an_empty_server_and_others_share_it() {
    let d = Scratch::new();
    let (mut server, mut early, mut phone) = (open(&d, "server"), open(&d, "early"), open(&d, "phone"));
    settle(&mut early, &mut server);
    logbook(&mut phone, "9a1b0000-0000-4000-8000-0000000000e1", 1..8);
    settle(&mut phone, &mut server);
    assert_eq!(phone.store_id(), early.store_id());
    same(&phone, &server);
    settle(&mut early, &mut server);
    same(&early, &server);
}

#[test]
fn a_phone_that_moves_to_another_server_brings_everything_it_holds() {
    let d = Scratch::new();
    let (mut old, mut new) = (open(&d, "old"), open(&d, "new"));
    effort(&mut old, 5);
    effort(&mut new, 6);
    let mut phone = phone_of(&d, &mut old, "phone");
    effort(&mut phone, 7);
    let stray = answer(&mut old, &ask(&phone));
    settle(&mut phone, &mut new);
    assert!(matches!(sync::apply(&mut phone, &stray), Err(Error::Invalid(_))), "an answer from the old server");
    assert_eq!(ids(&new).len(), 3);
    same(&phone, &new);
}

#[test]
fn interrupting_a_join_at_any_exchange_loses_nothing() {
    for cut in 0..8 {
        let d = Scratch::new();
        let (mut server, mut phone) = (open(&d, "server"), open(&d, "phone"));
        logbook(&mut server, "9a1b0000-0000-4000-8000-0000000000e1", 1..4);
        logbook(&mut phone, "9a1b0000-0000-4000-8000-0000000000e2", 4..8);
        let mut late = vec![];
        for n in 0..8 {
            let a = answer(&mut server, &ask(&phone));
            if n == cut {
                late.push(a);
                effort(&mut phone, 50 + n);
            } else {
                sync::apply(&mut phone, &a).unwrap();
            }
        }
        for a in late {
            sync::apply(&mut phone, &a).unwrap();
        }
        settle(&mut phone, &mut server);
        same(&phone, &server);
        assert_eq!(server.records("effort").unwrap().len(), 8, "cut at exchange {cut}");
        assert_eq!(server.records("source_record").unwrap().len(), 2, "cut at exchange {cut}");
    }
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
    let refused = |phone: &Store| -> Vec<(String, String)> {
        let rows = phone.rows("SELECT event_id, reason FROM refused", &[]).unwrap();
        let text = |v: &Sql| match v {
            Sql::Text(t) => t.clone(),
            other => panic!("{other:?}"),
        };
        rows.iter().map(|r| (text(&r[0].1), text(&r[1].1))).collect()
    };
    let id = mine["id"].as_str().unwrap().to_string();
    assert_eq!(refused(&phone), [(id.clone(), "id reused with other content".to_string())]);
    let mut long = answer(&mut server, &ask(&phone));
    long["refused"] = json!([{"id": id, "reason": "y".repeat(1000)}]);
    sync::apply(&mut phone, &long).unwrap();
    assert_eq!(refused(&phone)[0].1.len(), 200);
}

#[test]
fn a_refusal_outlives_a_join_back_to_the_store_that_refused() {
    let d = Scratch::new();
    let mut server = open(&d, "server");
    effort(&mut server, 1);
    let mut phone = open(&d, "phone");
    assert_eq!(exchange(&mut phone, &mut server), Applied::Joined);
    let mine = effort(&mut phone, 5);
    let mut forged = mine.clone();
    forged["payload"]["notes"] = json!("other");
    server.accept(&forged).unwrap();
    let backup = server.export().unwrap();
    assert_eq!(exchange(&mut phone, &mut server), Applied::Synced { more: false });
    let late = answer(&mut server, &sync::request(&phone, 0).unwrap());
    let mut moved = open(&d, "moved");
    assert_eq!(exchange(&mut phone, &mut moved), Applied::Joined);
    let mut restored = open(&d, "restored");
    restored.restore(backup.iter().map(String::as_str)).unwrap();
    assert_eq!(exchange(&mut phone, &mut restored), Applied::Joined);
    sync::apply(&mut phone, &late).unwrap();
    settle(&mut phone, &mut restored);
    let refused = phone.rows("SELECT event_id FROM refused", &[]).unwrap();
    assert_eq!(refused.len(), 1, "the phone still shows its refused event");
}

#[test]
fn a_phone_whose_logbook_was_imported_then_joins_and_adds_nothing_twice() {
    let d = Scratch::new();
    let (mut server, mut phone) = (open(&d, "server"), open(&d, "phone"));
    logbook(&mut server, "9a1b0000-0000-4000-8000-0000000000e1", 1..3);
    logbook(&mut phone, "9a1b0000-0000-4000-8000-0000000000e2", 3..6);
    server.import(phone.export().unwrap().iter().map(String::as_str)).unwrap();
    let imported = ids(&server);
    settle(&mut phone, &mut server);
    assert_eq!(ids(&server), imported, "every event the phone brings is one the import brought");
    same(&phone, &server);
}

#[test]
fn an_exchange_stops_adding_events_past_four_mib() {
    let d = Scratch::new();
    let mut phone = open(&d, "phone");
    let text = "💪".repeat(3999);
    let plan = json!({"name": "Example plan", "goal": text, "notes": text, "starts_on": "2026-03-02"});
    let plans: Vec<New> = (0..200).map(|_| New { kind: "plan".into(), id: None, payload: plan.clone() }).collect();
    writes::log(&mut phone, &json!({"kind": "human", "id": "me"}), &plans).unwrap();
    let request = sync::request(&phone, sync::BATCH).unwrap();
    let sent = request["events"].as_array().unwrap();
    let bytes: usize = sent.iter().map(|e| e.to_string().len()).sum();
    assert!(sent.len() < 200 && (4 << 20..5 << 20).contains(&bytes), "{} events, {bytes} bytes", sent.len());
}
