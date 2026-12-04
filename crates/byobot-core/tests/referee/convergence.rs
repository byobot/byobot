//! I1 to I5 on generated histories: offline edits, undos, removes and resolves on several devices, delivered in
//! any order.

use byobot_model::Choice;
use proptest::prelude::*;

use crate::scenarios::{edit, effort, erase, remove};
use crate::world::{Intent, World};

const REPLICAS: [&str; 3] = ["laptop", "phone", "tablet"];
const IDS: [&str; 2] = ["e1", "e2"];
const START: &str = "2026-03-02T10:00:00.000Z";

#[derive(Debug, Clone)]
enum Step {
    Log(usize, usize, i64),
    Edit(usize, usize, i64),
    /// Undo one of the effort changes the replica holds.
    Undo(usize, usize),
    Remove(usize, usize),
    Sync(usize, usize),
    /// Set the replica's clock this many hours off.
    Skew(usize, i64),
    /// Resolve one conflict the replica shows: keep a version, or remove.
    Resolve(usize, usize, usize),
    /// Undo the replica's own last effort change.
    UndoLast(usize),
    Erase(usize, usize),
}

use Step::*;

fn step() -> impl Strategy<Value = Step> {
    let edit = (0..3usize, 0..2usize, 1..10i64).prop_map(|(r, i, n)| Edit(r, i, n));
    let sync = (0..3usize, 0..3usize).prop_map(|(a, b)| Sync(a, b));
    prop_oneof![
        1 => (0..3usize, 0..2usize, 1..10i64).prop_map(|(r, i, n)| Log(r, i, n)),
        3 => edit,
        1 => (0..3usize, 0..51usize).prop_map(|(r, n)| Undo(r, n)),
        1 => (0..3usize, 0..2usize).prop_map(|(r, i)| Remove(r, i)),
        2 => sync,
        1 => (0..3usize, -48..49i64).prop_map(|(r, h)| Skew(r, h)),
    ]
}

fn programs() -> impl Strategy<Value = Vec<Step>> {
    prop::collection::vec(step(), 1..15)
}

fn with_resolves() -> impl Strategy<Value = Vec<Step>> {
    let resolve = (0..3usize, 0..10usize, 0..4usize).prop_map(|(r, t, c)| Resolve(r, t, c));
    let one = prop_oneof![
        8 => step(),
        2 => resolve,
        1 => (0..3usize).prop_map(UndoLast),
        1 => (0..3usize, 0..2usize).prop_map(|(r, i)| Erase(r, i)),
    ];
    prop::collection::vec(one, 1..21)
}

/// An undo synced before the event it undoes.
fn undo_first() -> Vec<Step> {
    vec![Log(0, 0, 5), Sync(0, 1), Edit(1, 0, 9), Undo(1, 1), Sync(1, 2)]
}

/// The phone, three hours fast, edits first; the laptop edits later having seen it.
fn fast_clock() -> Vec<Step> {
    vec![Log(0, 0, 5), Sync(0, 1), Skew(1, 3), Edit(1, 0, 5), Sync(1, 0), Edit(0, 0, 9)]
}

/// Two devices edit one effort while apart.
fn apart() -> Vec<Step> {
    vec![Log(0, 0, 5), Sync(0, 1), Edit(0, 0, 6), Edit(1, 0, 9)]
}

/// Two devices log the same effort alike, then one undoes its own: the other's still stands.
fn same_log_undone() -> Vec<Step> {
    vec![Log(0, 0, 2), Log(2, 0, 2), Sync(2, 0), Undo(0, 1)]
}

/// An effort logged again while its removal is in conflict keeps the conflict.
fn relog_over_conflict() -> Vec<Step> {
    vec![Log(0, 0, 1), Log(2, 0, 2), Undo(0, 0), Sync(2, 0), Log(0, 0, 1)]
}

/// A small seeded generator, so a failing delivery order replays.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            items.swap(i, self.below(i + 1));
        }
    }
}

/// The effort changes a replica holds, in change order; with `own`, only those it made.
fn effort_changes(w: &World, name: &str, own: bool) -> Vec<usize> {
    w.replicas[name]
        .held
        .iter()
        .copied()
        .filter(|&c| {
            let c = &w.changes[c];
            !c.events.is_empty() && !c.writes.is_empty() && c.writes.iter().all(|x| x.kind == "effort")
                && (!own || c.replica == name)
        })
        .collect()
}

fn run(w: &mut World, program: &[Step], seeded: bool) {
    for name in REPLICAS {
        w.replica(name);
    }
    if seeded {
        for id in IDS {
            w.author("laptop", effort(id, 5, START));
        }
    }
    for name in &REPLICAS[1..] {
        w.sync("laptop", name);
    }
    for s in program {
        w.tick(60);
        match *s {
            Log(r, i, n) => _ = w.author(REPLICAS[r], effort(IDS[i], n, START)),
            Edit(r, i, n) => _ = w.author(REPLICAS[r], edit(IDS[i], n)),
            Remove(r, i) => _ = w.author(REPLICAS[r], remove(IDS[i])),
            Erase(r, i) => _ = w.author(REPLICAS[r], erase(IDS[i])),
            Undo(r, n) => {
                let held = effort_changes(w, REPLICAS[r], false);
                if !held.is_empty() {
                    w.author(REPLICAS[r], Intent::Undo(held[n % held.len()]));
                }
            }
            UndoLast(r) => {
                if let Some(&last) = effort_changes(w, REPLICAS[r], true).last() {
                    w.author(REPLICAS[r], Intent::Undo(last));
                }
            }
            Sync(a, b) => _ = w.sync(REPLICAS[a], REPLICAS[b]),
            Skew(r, h) => w.clock(REPLICAS[r]).skew_ms = h * 3_600_000,
            Resolve(r, t, c) => {
                let shown = w.expected(REPLICAS[r])["conflicts"].as_object().cloned().unwrap_or_default();
                let Some((target, versions)) = shown.iter().nth(t % shown.len().max(1)) else { continue };
                let n = versions.as_array().unwrap().len();
                let choice = if c == n || c > 2 { Choice::Remove } else { Choice::Version(c % n) };
                let rid = target.split_once('/').unwrap().1.to_string();
                w.author(REPLICAS[r], Intent::Resolve("effort".into(), rid, choice));
            }
        }
    }
}

/// Deliver everything everywhere, each replica in its own random order and batches; `check` compares each replica
/// with the model after every batch. Returns every outcome.
fn settle(w: &mut World, seed: u64, check: bool) -> Vec<&'static str> {
    let mut rng = Rng(seed);
    let mut outcomes = vec![];
    for name in REPLICAS {
        let mut todo: Vec<usize> = (0..w.changes.len()).filter(|c| !w.replicas[name].held.contains(c)).collect();
        rng.shuffle(&mut todo);
        while !todo.is_empty() {
            let n = 1 + rng.below(todo.len());
            outcomes.extend(w.deliver(name, &todo[..n]));
            todo.drain(..n);
            if check {
                w.check(name);
            }
        }
    }
    outcomes
}

fn history(program: &[Step], seed: u64, seeded: bool, check: bool) -> (World, Vec<&'static str>) {
    let mut w = World::new();
    run(&mut w, program, seeded);
    let outcomes = settle(&mut w, seed, check);
    (w, outcomes)
}

fn i1_converge(program: &[Step], seed: u64) {
    let (w, _) = history(program, seed, false, false);
    for name in &REPLICAS[1..] {
        crate::world::assert_same(&w.snapshot(name), &w.snapshot(REPLICAS[0]), name);
    }
}

fn i2_rebuild(program: &[Step], seed: u64) {
    let (mut w, _) = history(program, seed, false, false);
    for name in REPLICAS {
        let before = w.tables(name);
        w.rebuild(name);
        assert_eq!(before, w.tables(name), "{name}: a rebuild changed the derived tables");
    }
}

fn i3_match_model(program: &[Step], seed: u64) {
    let (w, _) = history(program, seed, false, false);
    w.check_all();
}

fn i5_total_and_idempotent(program: &[Step], seed: u64) {
    let (mut w, outcomes) = history(program, seed, false, false);
    assert!(!outcomes.contains(&"rejected"));
    let before: Vec<_> = REPLICAS.iter().map(|n| w.tables(n)).collect();
    let every: Vec<usize> = (0..w.changes.len()).collect();
    for name in REPLICAS {
        assert!(w.deliver(name, &every).iter().all(|o| *o == "duplicate"));
    }
    assert_eq!(before, REPLICAS.iter().map(|n| w.tables(n)).collect::<Vec<_>>());
}

fn i17_resolutions(program: &[Step], seed: u64) {
    let (w, outcomes) = history(program, seed, true, true);
    assert!(!outcomes.contains(&"rejected"));
    w.check_all();
}

#[test]
fn examples() {
    i1_converge(&undo_first(), 1);
    i5_total_and_idempotent(&undo_first(), 1);
    for (p, seed) in [(apart(), 1), (fast_clock(), 1), (same_log_undone(), 0), (relog_over_conflict(), 0)] {
        i3_match_model(&p, seed);
    }
    let mut resolved = apart();
    resolved.extend([Sync(0, 1), Sync(1, 0), Resolve(0, 0, 1), Resolve(1, 0, 0)]);
    i17_resolutions(&resolved, 1);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn i1_replicas_converge_whatever_the_delivery_order(program in programs(), seed in any::<u64>()) {
        i1_converge(&program, seed);
    }

    #[test]
    fn i2_rebuild_equals_incremental_state(program in programs(), seed in any::<u64>()) {
        i2_rebuild(&program, seed);
    }

    #[test]
    fn i3_i4_every_replica_matches_the_model(program in programs(), seed in any::<u64>()) {
        i3_match_model(&program, seed);
    }

    #[test]
    fn i5_delivery_is_total_and_idempotent(program in programs(), seed in any::<u64>()) {
        i5_total_and_idempotent(&program, seed);
    }

    #[test]
    fn i17_resolutions_converge_and_match_the_model(program in with_resolves(), seed in any::<u64>()) {
        i17_resolutions(&program, seed);
    }
}

