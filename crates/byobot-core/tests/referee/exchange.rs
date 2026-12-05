//! The sync protocol: phones and their server as replicas of one store, over answers lost, repeated, late and
//! cut short, and a server restored from an older backup.

use byobot_core::error::Error;
use byobot_core::store::Store;
use byobot_core::sync::{self, Applied};
use byobot_core::writes::{self, New};
use rusqlite::types::Value as Sql;
use serde_json::{Value, json};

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
    assert_eq!(exchange(&mut phone, &mut server), Applied::Synced { more: false });
    assert_eq!(ask(&phone)["events"], json!([]));
}

#[test]
fn a_phone_brings_its_logbook_to_an_empty_server_and_others_join_it() {
    let d = Scratch::new();
    let (mut server, mut early, mut phone) = (open(&d, "server"), open(&d, "early"), open(&d, "phone"));
    settle(&mut early, &mut server);
    for reps in 1..8 {
        effort(&mut phone, reps);
    }
    let id = phone.store_id();
    settle(&mut phone, &mut server);
    assert_eq!((server.store_id(), server.store_key()), (id.clone(), phone.store_key()));
    same(&phone, &server);
    assert_eq!(ask(&phone).get("store_key"), None);
    settle(&mut early, &mut server);
    assert_eq!(early.store_id(), id);
    same(&early, &server);
}

#[test]
fn a_server_with_a_logbook_of_its_own_takes_up_no_other() {
    let d = Scratch::new();
    let (mut server, mut phone) = (open(&d, "server"), open(&d, "phone"));
    effort(&mut server, 5);
    effort(&mut phone, 6);
    let before = (server.store_id(), ids(&server), ids(&phone));
    assert_eq!(exchange(&mut phone, &mut server), Applied::OtherStore);
    assert_eq!((server.store_id(), ids(&server), ids(&phone)), before);
    assert!(ask(&phone).get("store_key").is_some());
}

#[test]
fn a_phone_of_another_store_is_told_so_and_nothing_changes() {
    let d = Scratch::new();
    let (mut server, mut other, mut phone) = (open(&d, "server"), open(&d, "other"), open(&d, "phone"));
    effort(&mut other, 5);
    settle(&mut phone, &mut other);
    effort(&mut phone, 6);
    let before = (ids(&server), ids(&phone));
    assert_eq!(exchange(&mut phone, &mut server), Applied::OtherStore);
    let stray = answer(&mut other, &ask(&phone));
    let mut wrong = phone_of(&d, &mut server, "wrong");
    assert_eq!(sync::apply(&mut wrong, &stray).unwrap(), Applied::OtherStore);
    assert_eq!((ids(&server), ids(&phone)), before);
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
