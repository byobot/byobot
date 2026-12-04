//! S15: one late event, one undo and one 30-set offline sync cost no more as history grows. Each cost is taken
//! above the same operation on a small history, so a fixed cost per write can't hide growth.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use byobot_core::commands::{self, New};
use byobot_core::library::Library;
use byobot_core::store::Store;
use byobot_core::wall::Moment;
use serde_json::{Value, json};

use crate::world::{Scratch, ms, shipped};

const BASE: usize = 50;
const N: usize = 1000;
const TRIES: usize = 5;
const ROUNDS: usize = 3;
const GROWTH: f64 = 1.3;
const SLACK: f64 = 0.003;
const NOISE: f64 = 0.25;

struct Install {
    store: Store,
    now: Rc<Cell<i64>>,
    n: usize,
}

fn me() -> Value {
    json!({"kind": "human", "id": "me"})
}

impl Install {
    fn open(dir: &Scratch, name: &str, skew_ms: i64, of: Option<&Store>) -> Install {
        let now = Rc::new(Cell::new(ms("2026-03-01T00:00:00Z")));
        let clock = now.clone();
        let wall = Box::new(move || Moment { micros: (clock.get() + skew_ms) * 1000, offset_minutes: 0 });
        let path = dir.0.join(format!("{name}.db"));
        let mut store = Store::open(&path, shipped(), Library::shipped(), Some(name), true, wall, None).unwrap();
        if let Some(of) = of {
            let key: String = of.store_key().iter().map(|b| format!("{b:02x}")).collect();
            store.adopt(&of.store_id(), &key).unwrap();
        }
        Install { store, now, n: 0 }
    }

    /// Log one set; its events.
    fn log(&mut self) -> Vec<Value> {
        self.n += 1;
        self.now.set(self.now.get() + 60_000);
        let id = crate::world::rid("effort", &format!("{}-{}", self.store.device_id(), self.n));
        let payload = json!({"activity_id": "x.row", "time": {"start": "2026-03-02T10:00:00.000Z"},
            "metrics": {"reps": {"value": 5}}});
        commands::log(&mut self.store, &me(), &[New { kind: "effort".into(), id: Some(id), payload }]).unwrap()
    }
}

type Op = fn(&mut History) -> f64;

struct History {
    _dir: Scratch,
    hub: Install,
    late: Install,
    phones: Vec<Install>,
    logged: Vec<String>,
}

fn history(n: usize) -> History {
    let dir = Scratch::new();
    let mut hub = Install::open(&dir, "hub", 0, None);
    let late = Install::open(&dir, "late", -30 * 86_400_000, Some(&hub.store));
    let phones = (0..TRIES).map(|i| Install::open(&dir, &format!("phone{i}"), -3_600_000, Some(&hub.store))).collect();
    let logged = (0..n).map(|_| hub.log()[0]["id"].as_str().unwrap().to_string()).collect();
    History { _dir: dir, hub, late, phones, logged }
}

fn timed(f: impl FnOnce()) -> f64 {
    let start = Instant::now();
    f();
    start.elapsed().as_secs_f64()
}

fn late_event(h: &mut History) -> f64 {
    let events: Vec<Vec<Value>> = (0..TRIES).map(|_| h.late.log()).collect();
    events.iter().map(|e| timed(|| _ = h.hub.store.accept_many(e).unwrap())).fold(f64::MAX, f64::min)
}

fn undo(h: &mut History) -> f64 {
    let picks: Vec<String> = (0..TRIES).filter_map(|_| h.logged.pop()).collect();
    picks.iter().map(|id| timed(|| _ = commands::undo(&mut h.hub.store, &me(), id).unwrap())).fold(f64::MAX, f64::min)
}

fn offline_sync(h: &mut History) -> f64 {
    let mut costs = vec![];
    for i in 0..TRIES {
        let workout: Vec<Value> = (0..30).flat_map(|_| h.phones[i].log()).collect();
        costs.push(timed(|| _ = h.hub.store.accept_many(&workout).unwrap()));
    }
    costs.into_iter().fold(f64::MAX, f64::min)
}

#[test]
fn cost_does_not_grow_with_history() {
    let mut worlds: Vec<History> = [BASE, N, 2 * N].map(history).into();
    let ops: [(&str, Op); 3] = [("late_event", late_event), ("undo", undo), ("offline_sync", offline_sync)];
    for (name, op) in ops {
        let rounds: Vec<Vec<f64>> = (0..ROUNDS).map(|_| worlds.iter_mut().map(op).collect()).collect();
        let [base, small, large] = [0, 1, 2].map(|i| rounds.iter().map(|r| r[i]).fold(f64::MAX, f64::min));
        let bound = GROWTH * (small - base).max(0.0) + SLACK + NOISE * base.max(small);
        assert!(large - base < bound, "{name}: {base:.4}s at {BASE}, {small:.4}s at {N}, {large:.4}s at {}", 2 * N);
    }
}
