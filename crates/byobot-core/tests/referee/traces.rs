//! The sync model's walks (spec/traces, from `cargo xtask traces`) replayed in the core: each step the model takes,
//! the core takes too, and after each step every replica holds the same log and blanks, each phone the same store,
//! cursors and refusals, and every answer in flight is one the model sent.

use std::collections::BTreeMap;
use std::sync::Arc;

use byobot_core::contract::{Contract, REGISTRY, SCHEMAS};
use byobot_core::error::Error;
use byobot_core::store::{Options, Outcome, Store};
use byobot_core::sync;
use byobot_core::writes::{self, New};
use rusqlite::types::Value as Sql;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::world::{Scratch, at};

const NOW: i64 = 1_772_463_600_000_000; // 2026-03-02T15:00:00Z
const BATCH: usize = 2;
const PHONES: [&str; 2] = ["p1", "p2"];
const RECORD: &str = "0190a000-0000-7000-8000-000000000001";
const OTHER: &str = "0190a000-0000-7000-8000-000000000002";

/// An ITF value as plain JSON: numbers for big integers, arrays for sets and tuples, objects for maps.
fn plain(v: &Value) -> Value {
    match v {
        Value::Object(o) if o.contains_key("#bigint") => o["#bigint"].as_str().unwrap().parse::<i64>().unwrap().into(),
        Value::Object(o) if o.contains_key("#set") || o.contains_key("#tup") => {
            let items = o.get("#set").or(o.get("#tup")).unwrap().as_array().unwrap();
            let mut items: Vec<Value> = items.iter().map(plain).collect();
            if o.contains_key("#set") {
                items.sort_by_key(Value::to_string);
            }
            items.into()
        }
        Value::Object(o) if o.contains_key("#map") => {
            let key = |k: Value| if let Value::String(k) = k { k } else { k.to_string() };
            o["#map"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| (key(plain(&p[0])), plain(&p[1])))
                .collect::<Map<_, _>>()
                .into()
        }
        Value::Object(o) => o.iter().map(|(k, v)| (k.clone(), plain(v))).collect::<Map<_, _>>().into(),
        Value::Array(a) => a.iter().map(plain).collect::<Vec<_>>().into(),
        other => other.clone(),
    }
}

/// A server's checks: reps above 10 are refused, so a phone can write an event its server won't take.
fn strict() -> Arc<Contract> {
    let mut registry: Value = serde_json::from_str(REGISTRY).unwrap();
    registry["codes"]["reps"]["maximum"] = 10.into();
    let schemas = SCHEMAS.iter().map(|s| serde_json::from_str(s).unwrap()).collect();
    Arc::new(Contract::with_schemas(registry, schemas).unwrap())
}

/// The running hash of event ids in arrival order that a log's head carries.
fn chain(ids: &[String]) -> String {
    ids.iter().fold(String::new(), |prev, id| Sha256::digest(prev + id).iter().map(|b| format!("{b:02x}")).collect())
}

struct Replay {
    dir: Scratch,
    stores: BTreeMap<&'static str, Store>,
    opened: usize,
    names: BTreeMap<String, String>,
    /// The core's id for the model's event n, at n - 1.
    ids: Vec<String>,
    /// A write and an erase of one effort, then what a server refuses: a write to another, and an erase of a setting.
    templates: [Value; 4],
    inflight: Vec<(Value, Value)>,
    backup: Vec<String>,
}

impl Replay {
    fn new() -> Replay {
        let dir = Scratch::new();
        let mut author = dir.open("author", at(NOW, -300));
        let me = json!({"kind": "human", "id": "me"});
        let effort = |id: &str, reps: i64| New {
            kind: "effort".into(),
            id: Some(id.into()),
            payload: json!({"activity_id": "barbell_back_squat", "time": {"start": "2026-03-02T10:00:00-05:00"},
                "metrics": {"reps": {"value": reps}}}),
        };
        let write = writes::log(&mut author, &me, &[effort(RECORD, 5)]).unwrap().remove(0);
        let erase = writes::erase(&mut author, &me, "effort", RECORD, false).unwrap().remove(0);
        let bad = writes::log(&mut author, &me, &[effort(OTHER, 50)]).unwrap().remove(0);
        let mut barred = erase.clone();
        barred["record"] = json!({"kind": "setting", "id": "home_zone"});
        let mut replay = Replay {
            dir,
            stores: BTreeMap::new(),
            opened: 0,
            names: BTreeMap::new(),
            ids: vec![],
            templates: [write, erase, bad, barred],
            inflight: vec![],
            backup: vec![],
        };
        replay.start("A");
        let p1 = replay.dir.open("p1", at(NOW, -300));
        let p2 = replay.dir.open("p2", at(NOW, -300));
        replay.names.insert(p2.store_id(), "P".into());
        replay.stores.insert("p1", p1);
        replay.stores.insert("p2", p2);
        replay.exchange("p1");
        replay
    }

    /// A new, empty server store in place of the old.
    fn server(&mut self) -> &mut Store {
        self.opened += 1;
        let server = self.dir.open(&format!("server{}", self.opened), Options { contract: strict(), ..at(NOW, -300) });
        self.stores.insert("server", server);
        self.stores.get_mut("server").unwrap()
    }

    /// A new, empty server store of the model's store `name`.
    fn start(&mut self, name: &str) {
        let id = self.server().store_id();
        self.names.insert(id, name.into());
    }

    fn store(&mut self, name: &str) -> &mut Store {
        self.stores.get_mut(name).unwrap()
    }

    fn exchange(&mut self, phone: &str) {
        let request = sync::request(&self.stores[phone], BATCH).unwrap();
        let answer = sync::serve(self.store("server"), &request, BATCH).unwrap();
        sync::apply(self.store(phone), &answer).unwrap();
    }

    fn n(&self, id: &str) -> i64 {
        self.ids.iter().position(|i| i == id).unwrap_or_else(|| panic!("{id} is no event of the model's")) as i64 + 1
    }

    fn log(&self, name: &str) -> Vec<String> {
        self.stores[name].events(0).unwrap().iter().map(|e| e["id"].as_str().unwrap().into()).collect()
    }

    fn rows(&self, name: &str, sql: &str) -> Vec<String> {
        let rows = self.stores[name].rows(sql, &[]).unwrap();
        rows.into_iter().map(|r| if let Sql::Text(t) = &r[0].1 { t.clone() } else { panic!("{sql}") }).collect()
    }

    /// A phone's place in its server's log, as the model keeps it: head, pulled, pushed.
    fn cursors(&self, phone: &str) -> Option<Value> {
        let state = self.rows(phone, "SELECT value FROM meta WHERE key = 'sync'");
        state.first().map(|s| serde_json::from_str(s).unwrap())
    }

    /// An answer as the model writes it. Only one that went through sends the server's head; any other
    /// echoes the phone's own place, `head` in the model's terms.
    fn as_model(&self, to: &str, answer: &Value, head: &Value) -> Value {
        let n = |e: &Value| self.n(e.as_str().unwrap());
        let kind = answer["status"].as_str().unwrap();
        let mut model = json!({"to": to, "kind": kind, "store": self.names[answer["store_id"].as_str().unwrap()],
            "events": [], "refused": []});
        if kind != "ok" {
            let cursors = self.cursors(to).unwrap_or(json!({"pulled": 0, "pushed": 0}));
            model["head"] = head.clone();
            model["pulled"] = cursors["pulled"].clone();
            model["pushed"] = cursors["pushed"].clone();
            return model;
        }
        let seq = answer["head"]["seq"].as_u64().unwrap_or(0) as usize;
        let log = self.log("server")[..seq].to_vec();
        assert_eq!(answer["head"]["chain"].as_str().unwrap_or(""), chain(&log), "the head's chain");
        model["head"] = log.iter().map(|id| self.n(id)).collect::<Vec<_>>().into();
        model["pulled"] = answer["pulled"].clone();
        model["pushed"] = answer["pushed"].clone();
        let events = answer["events"].as_array().unwrap();
        model["events"] = events.iter().map(|e| json!([n(&e["id"]), e.get("erased_by").is_some()])).collect();
        let mut refused: Vec<i64> = answer["refused"].as_array().unwrap().iter().map(|r| n(&r["id"])).collect();
        refused.sort();
        model["refused"] = refused.into();
        model
    }

    /// Take the step the model took from `before` to `after`, with the values it picked.
    fn step(&mut self, action: &str, picks: &Value, before: &Value, after: &Value) {
        let pick = |name: &str| &picks[name]["value"];
        if after["settled"] == true && before["settled"] == false {
            for _ in 0..4 {
                for phone in PHONES {
                    self.exchange(phone);
                }
            }
            return;
        }
        match action {
            "writeAny" => {
                let (r, k) = (pick("r").as_str().unwrap(), pick("k").as_str().unwrap());
                let which = 2 * usize::from(pick("isBad") == true) + usize::from(k == "erase");
                let mut event = self.templates[which].clone();
                self.ids.push(format!("0190b000-0000-7000-8000-{:012}", self.ids.len() + 1));
                event["id"] = self.ids.last().unwrap().clone().into();
                let (outcome, why) = self.store(r).accept(&event).unwrap();
                assert_eq!(outcome, Outcome::Accepted, "{why}");
            }
            "askAny" => {
                let p = pick("p").as_str().unwrap();
                let request = sync::request(&self.stores[p], pick("taken").as_u64().unwrap() as usize).unwrap();
                let answer =
                    sync::serve(self.store("server"), &request, pick("given").as_u64().unwrap() as usize).unwrap();
                let model = self.as_model(p, &answer, &before["head"][p]);
                assert!(
                    after["inflight"].as_array().unwrap().contains(&model),
                    "an answer the model didn't send: {model}"
                );
                self.inflight.push((model, answer));
            }
            "answerAny" => {
                let a = pick("a");
                let (_, answer) = self.inflight.iter().find(|(m, _)| m == a).expect("an answer in flight").clone();
                // one from another store is refused, as the model ignores it
                if let Err(e) = sync::apply(self.store(a["to"].as_str().unwrap()), &answer) {
                    assert!(matches!(e, Error::Invalid(_)), "{e}");
                }
            }
            "loseAny" => {}
            "backUp" => self.backup = self.store("server").export().unwrap(),
            "restore" => {
                let backup = std::mem::take(&mut self.backup);
                self.server().restore(backup.iter().map(String::as_str)).unwrap();
            }
            "move" => self.start("B"),
            other => panic!("a step the replay doesn't know: {other}"),
        }
        let inflight = after["inflight"].as_array().unwrap();
        self.inflight.retain(|(m, _)| inflight.contains(m));
    }

    /// The core and the model agree on every replica.
    fn check(&self, model: &Value) {
        let ns = |ids: &[String]| ids.iter().map(|id| self.n(id)).collect::<Vec<_>>();
        for r in ["server", "p1", "p2"] {
            assert_eq!(json!(ns(&self.log(r))), model["log"][r], "{r}'s log");
            let mut blank = ns(&self.rows(r, "SELECT id FROM events WHERE erased_by IS NOT NULL"));
            blank.sort();
            assert_eq!(json!(blank), model["blank"][r], "{r}'s blanks");
        }
        assert_eq!(self.names[&self.stores["server"].store_id()], model["store"]["server"], "the server's store");
        for p in PHONES {
            assert_eq!(self.names[&self.stores[p].store_id()], model["store"][p], "{p}'s store");
            let cursors = self.cursors(p).unwrap_or(json!({"head": null, "pulled": 0, "pushed": 0}));
            let head: Vec<String> = model["head"][p]
                .as_array()
                .unwrap()
                .iter()
                .map(|n| self.ids[n.as_u64().unwrap() as usize - 1].clone())
                .collect();
            let expect = (!head.is_empty()).then(|| json!({"seq": head.len(), "chain": chain(&head)}));
            assert_eq!(cursors["head"], expect.unwrap_or(Value::Null), "{p}'s head");
            assert_eq!(cursors["pulled"], model["pulled"][p], "{p}'s pulled");
            assert_eq!(cursors["pushed"], model["pushed"][p], "{p}'s pushed");
            let mut refused = ns(&self.rows(p, "SELECT event_id FROM refused"));
            refused.sort();
            assert_eq!(json!(refused), model["refused"][p], "{p}'s refused");
        }
    }
}

#[test]
fn the_core_takes_every_step_the_sync_model_takes() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spec/traces");
    let mut paths: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
    paths.sort();
    assert!(!paths.is_empty(), "no traces in {}", dir.display());
    for path in paths {
        let trace: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let name = path.file_name().unwrap().to_string_lossy();
        let states: Vec<(&Value, Value)> =
            trace["states"].as_array().unwrap().iter().map(|st| (st, plain(&st["traces::m::s"]))).collect();
        let mut replay = Replay::new();
        replay.check(&states[0].1);
        for (i, pair) in states.windows(2).enumerate() {
            let ((_, before), (step, after)) = (&pair[0], &pair[1]);
            let action = step["mbt::actionTaken"].as_str().unwrap();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                replay.step(action, &plain(&step["mbt::nondetPicks"]), before, after);
                replay.check(after);
            }));
            assert!(result.is_ok(), "{name}, step {} ({action}) went another way in the core", i + 1);
        }
    }
}
