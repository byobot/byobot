//! A kill at any write step loses nothing and the next run finishes the work. The test runs itself as a child that
//! kills itself just before its Nth statement that changes the store, then checks what the next start finds.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use byobot_core::sources;
use byobot_core::store::{Options, Store};
use byobot_core::time::Moment;
use byobot_core::writes::{self, New};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::world::{Scratch, ms, tables};

const WRITES: [&str; 10] =
    ["INSERT", "UPDATE", "DELETE", "REPLACE", "CREATE", "DROP", "ALTER", "COMMIT", "RELEASE", "PRAGMA USER"];
const SESSION: &str = "0193a0b0-0000-7000-a000-000000000100";
const PHONE: &str = "0193a0b0-0000-7000-8000-00000000ab01";
const OPS: [&str; 6] = ["import", "rebuild", "reshape", "erase", "sync", "restore"];
static STEPS: AtomicU64 = AtomicU64::new(0);

fn me() -> Value {
    json!({"kind": "human", "id": "me"})
}

/// Open the store so that it dies just before write step `kill_at` (never, if 0), with ids and a clock an
/// uninterrupted run would use: a new id names the position last committed and how many ids came since.
fn open(db: &Path, kill_at: u64) -> Store {
    let trace = Box::new(move |sql: &str| {
        let sql = sql.trim_start().to_uppercase();
        if WRITES.iter().any(|w| sql.starts_with(w)) && STEPS.fetch_add(1, Ordering::SeqCst) + 1 == kill_at {
            std::process::abort();
        }
    });
    let wall = Box::new(|| Moment { micros: ms("2026-11-27T09:00:00Z") * 1000, offset_minutes: 0 });
    let path = db.to_path_buf();
    let mut last = (-1, 0);
    let new_id = Box::new(move || {
        let reader = rusqlite::Connection::open(&path).unwrap();
        let at: i64 = reader.query_row("SELECT coalesce(max(seq), 0) FROM events", [], |r| r.get(0)).unwrap();
        last = if last.0 == at { (at, last.1 + 1) } else { (at, 0) };
        Uuid::new_v5(&Uuid::NAMESPACE_URL, format!("byobot-crash:{at}:{}", last.1).as_bytes()).to_string()
    });
    let options = Options {
        device_id: Some(crate::world::device("laptop")),
        wall,
        new_id,
        trace: Some(trace),
        ..Options::new().unwrap()
    };
    Store::open(db, options).unwrap()
}

fn workouts(n: usize, revision: u32) -> Vec<(String, String, Value)> {
    (0..n)
        .map(|i| {
            let day = 1 + i % 28;
            let raw = json!({"id": format!("w{i}"), "start": format!("2026-03-{day:02}T15:00:00.000Z"),
                "end": format!("2026-03-{day:02}T16:00:00.000Z"), "timezone_offset": "-05:00", "sport_name": "running",
                "updated_at": format!("2026-03-29T1{revision}:00:00Z"), "score_state": "SCORED",
                "score": {"average_heart_rate": 130 + i as u32 + revision, "distance_meter": 5000 + i}});
            ("workout".to_string(), format!("w{i}"), raw)
        })
        .collect()
}

fn phone_events(n: usize, offset: usize) -> Vec<Value> {
    (offset..offset + n)
        .map(|i| {
            json!({"id": format!("0193a0b0-0000-7000-8000-0000000{i:05}"), "schema_version": 1, "op": "put",
                "record": {"kind": "effort", "id": format!("0193a0b0-0000-7000-9000-0000000{i:05}")},
                "hlc": format!("{}-000000", 1_795_400_000_000u64 + 1000 * i as u64), "ts": "2026-11-23T08:00:00-05:00",
                "device_id": PHONE, "actor": me(), "prev": [], "kind_version": 1,
                "payload": {"activity_id": "barbell_back_squat", "time": {"start": "2026-11-23T07:40:00-05:00"},
                    "metrics": {"reps": {"value": 5}}}})
        })
        .collect()
}

/// What the child does to the store in `root`.
fn work(op: &str, root: &Path, kill_at: u64) {
    let db = root.join("byobot.db");
    let mut store = open(&db, kill_at);
    match op {
        "import" => {
            sources::ingest(&mut store, "whoop", &workouts(30, 0), &[]).unwrap();
            let gone = [("workout".to_string(), "w3".to_string())];
            sources::ingest(&mut store, "whoop", &workouts(30, 1), &gone).unwrap();
        }
        "rebuild" => store.rebuild().unwrap(),
        "reshape" => {} // opening rebuilt it
        "erase" => {
            if !store.record("session", SESSION).unwrap().unwrap().erased {
                writes::erase(&mut store, &me(), "session", SESSION, true).unwrap();
            }
        }
        "sync" => _ = store.accept_many(&phone_events(20, 100)).unwrap(),
        "restore" => {
            let lines = std::fs::read_to_string(root.join("export.jsonl")).unwrap();
            if store.is_empty().unwrap() {
                store.restore(lines.lines()).unwrap();
            }
        }
        _ => panic!("no op {op}"),
    }
}

/// The store each run starts from.
fn seed(root: &Path, op: &str) {
    let db = root.join("byobot.db");
    let mut store = open(&db, 0);
    sources::ingest(&mut store, "whoop", &workouts(5, 0), &[]).unwrap();
    let mut news = vec![New {
        kind: "session".into(),
        id: Some(SESSION.into()),
        payload: json!({"name": "Example session", "time": {"start": "2026-03-02T07:30:00-05:00"}}),
    }];
    news.extend((0..4).map(|i| New {
        kind: "effort".into(),
        id: Some(format!("0193a0b0-0000-7000-a000-00000000000{i}")),
        payload: json!({"activity_id": "barbell_back_squat", "time": {"start": format!("2026-03-02T07:4{i}:00-05:00")},
            "notes": "example-secret-note", "links": {"part_of": {"kind": "session", "id": SESSION}},
            "metrics": {"reps": {"value": 5}, "load": {"value": 100 + i, "unit": "kg"}}}),
    }));
    writes::log(&mut store, &me(), &news).unwrap();
    store.accept_many(&phone_events(5, 0)).unwrap();
    let export = store.export().unwrap();
    drop(store);
    if op == "reshape" {
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute("UPDATE meta SET value = 'older' WHERE key = 'shape'", []).unwrap();
    }
    if op == "restore" {
        std::fs::write(root.join("export.jsonl"), export.join("\n")).unwrap();
        for f in std::fs::read_dir(root).unwrap() {
            let p = f.unwrap().path();
            if p.file_name().unwrap().to_string_lossy().starts_with("byobot.db") {
                std::fs::remove_file(p).unwrap();
            }
        }
    }
}

/// Run `op` in a child, killed at `kill_at`; the steps it took, or None if it was killed.
fn child(op: &str, root: &Path, kill_at: u64) -> Option<u64> {
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "crash::run_as_child", "--nocapture", "--test-threads", "1"])
        .env("BYOBOT_CRASH", format!("{op} {} {kill_at}", root.display()))
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() {
        assert!(kill_at > 0, "{op}: the run failed: {}", String::from_utf8_lossy(&out.stderr));
        return None;
    }
    let (_, steps) = text.split_once("steps ").unwrap_or_else(|| panic!("{op}: no steps reported"));
    Some(steps.split_whitespace().next().unwrap().parse().unwrap())
}

#[test]
fn run_as_child() {
    let Ok(args) = std::env::var("BYOBOT_CRASH") else { return };
    let mut parts = args.splitn(3, ' ');
    let (op, root, kill_at) = (parts.next().unwrap(), parts.next().unwrap(), parts.next().unwrap());
    let (root, kill_at) = (PathBuf::from(root), kill_at.parse().unwrap());
    work(op, &root, kill_at);
    println!("steps {}", STEPS.load(Ordering::SeqCst));
}

/// The events a store holds and its tables, read from a copy; the tables read as a rebuild from the log says.
fn held(root: &Path) -> (Vec<String>, BTreeMap<String, Vec<String>>) {
    let copy = Scratch::new();
    for f in std::fs::read_dir(root).unwrap() {
        let p = f.unwrap().path();
        std::fs::copy(&p, copy.0.join(p.file_name().unwrap())).unwrap();
    }
    let mut store = open(&copy.0.join("byobot.db"), 0);
    let mut events: Vec<String> = store.events(0).unwrap().iter().map(|e| e["id"].to_string()).collect();
    events.sort();
    let before = tables(&store);
    store.rebuild().unwrap();
    assert_eq!(before, tables(&store), "the tables don't read as the log says");
    (events, before)
}

fn fresh(template: &Path) -> Scratch {
    let root = Scratch::new();
    for f in std::fs::read_dir(template).unwrap() {
        let p = f.unwrap().path();
        std::fs::copy(&p, root.0.join(p.file_name().unwrap())).unwrap();
    }
    root
}

#[test]
fn a_kill_at_any_write_step_loses_nothing_and_finishes_on_the_next_run() {
    let soak = std::env::var("BYOBOT_SOAK").is_ok();
    for op in OPS {
        let template = Scratch::new();
        seed(&template.0, op);
        let clean = fresh(&template.0);
        let start = if clean.0.join("byobot.db").exists() { held(&clean.0).0 } else { vec![] };
        let total = child(op, &clean.0, 0).unwrap();
        let (end, want) = held(&clean.0);
        assert!(total > 0, "{op}");
        let picks: Vec<u64> = if soak {
            (1..=total).collect()
        } else {
            let mut p: Vec<u64> = (1..=total).step_by((total as usize / 12).max(1)).collect();
            p.push(total);
            p
        };
        for n in picks {
            let root = fresh(&template.0);
            assert_eq!(child(op, &root.0, n), None, "{op}: no kill at step {n} of {total}");
            if root.0.join("byobot.db").exists() {
                let (events, _) = held(&root.0);
                assert!(start.iter().all(|e| events.contains(e)), "{op}: killed at {n} of {total}, events lost");
                assert!(events.iter().all(|e| end.contains(e)), "{op}: killed at {n} of {total}, events gained");
            }
            child(op, &root.0, 0).unwrap();
            let (events, after) = held(&root.0);
            assert_eq!(events, end, "{op}: killed at {n} of {total}, the next run ended with other events");
            assert_eq!(after, want, "{op}: killed at {n} of {total}, the next run reads differently");
            if op == "erase" {
                let raw: Vec<u8> = std::fs::read_dir(&root.0)
                    .unwrap()
                    .flat_map(|f| std::fs::read(f.unwrap().path()).unwrap())
                    .collect();
                assert!(
                    !String::from_utf8_lossy(&raw).contains("example-secret-note"),
                    "killed at {n}: the erased note is left"
                );
            }
        }
    }
}
