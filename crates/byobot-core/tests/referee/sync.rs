//! Sync and ordering: offline edits, clocks that lie, undo racing an edit, repeated and forged deliveries.

use byobot_model::Choice;
use serde_json::json;

use crate::scenarios::{at, edit, effort, key, remove, reps};
use crate::world::{Change, Clock, Intent, World, device, ms, rid};

fn apart(names: &[&str]) -> World {
    let mut w = World::new();
    for name in names {
        w.replica(name);
    }
    w.author(names[0], effort("e1", 5, &at(0)));
    w.both_ways(names);
    w
}

#[track_caller]
fn converged(w: &World, names: &[&str]) {
    for name in names {
        w.check(name);
        assert_eq!(w.expected(name), w.expected(names[0]), "{name} and {} differ", names[0]);
    }
}

fn conflicts(w: &World, name: &str) -> usize {
    w.expected(name)["conflicts"].get(key("effort", "e1")).and_then(|v| v.as_array()).map_or(0, Vec::len)
}

fn resolve(choice: usize) -> Intent {
    Intent::Resolve("effort".into(), rid("effort", "e1"), Choice::Version(choice))
}

#[test]
fn an_edit_made_after_seeing_another_wins_whatever_the_clocks() {
    let to_2001 = ms("2001-01-01T00:00:00Z") - ms(crate::world::START);
    let clocks: [&[(&str, i64)]; 5] = [
        &[],
        &[("phone", 3 * 3_600_000)],
        &[("phone", -3 * 3_600_000)],
        &[("phone", to_2001)],
        &[("laptop", -40 * 86_400_000)],
    ];
    for skews in clocks {
        let mut w = apart(&["phone", "laptop"]);
        for (name, skew) in skews {
            w.clock(name).skew_ms = *skew;
        }
        w.author("phone", edit("e1", 9));
        w.sync("phone", "laptop");
        w.tick(3600);
        w.author("laptop", edit("e1", 12));
        w.both_ways(&["phone", "laptop"]);
        assert_eq!(reps(&w, "phone", "e1"), Some(12), "{skews:?}");
        assert_eq!(reps(&w, "laptop", "e1"), Some(12), "{skews:?}");
        converged(&w, &["phone", "laptop"]);
    }
}

#[test]
fn a_clock_years_ahead_leaves_the_others_theirs() {
    let mut w = apart(&["phone", "laptop", "adrift"]);
    let last = ms("2200-01-01T00:00:00Z") - 1;
    w.clock("adrift").frozen = Some(last);
    w.author("adrift", edit("e1", 7));
    w.both_ways(&["phone", "laptop", "adrift"]);
    let week = 7 * 86_400_000;
    for (n, name) in ["laptop", "phone", "laptop"].into_iter().enumerate() {
        let now = w.now_ms;
        let written = w.author(name, edit("e1", 10 + n as i64));
        let hlc = w.changes[written].events[0]["hlc"].as_str().unwrap()[..13].parse::<i64>().unwrap();
        assert!(hlc <= now + week, "{name} keeps to a week ahead");
        w.both_ways(&["phone", "laptop"]);
        assert_eq!(reps(&w, "phone", "e1"), Some(10 + n as i64), "an edit of the far version replaces it");
    }
    converged(&w, &["phone", "laptop"]);
    let warned = w.store("laptop").clock_warnings().unwrap();
    assert_eq!(warned.iter().map(|(d, ..)| d.as_str()).collect::<Vec<_>>(), [device("adrift")]);
}

#[test]
fn a_far_clock_hides_none_of_the_others_seen() {
    let mut w = apart(&["laptop", "ahead", "adrift"]);
    w.clock("ahead").skew_ms = 7 * 86_400_000 + 3_600_000;
    w.clock("adrift").skew_ms = 365 * 86_400_000;
    let hlc = |w: &World, i: usize| w.changes[i].events[0]["hlc"].as_str().unwrap().to_string();
    let seen = w.author("ahead", edit("e1", 7));
    w.author("adrift", edit("e1", 8));
    w.both_ways(&["laptop", "ahead", "adrift"]);
    w.author("laptop", edit("e1", 9));
    w.tick(2 * 3600);
    let last = w.author("laptop", edit("e1", 10));
    assert!(hlc(&w, last) > hlc(&w, seen), "a write comes after what its author saw within the week");
    w.both_ways(&["laptop", "ahead", "adrift"]);
    converged(&w, &["laptop", "ahead", "adrift"]);
}

#[test]
fn a_clock_jumping_back_mid_session_keeps_the_device_order() {
    let mut w = apart(&["phone", "laptop"]);
    w.author("phone", edit("e1", 7));
    w.clock("phone").skew_ms = -2 * 3_600_000;
    w.author("phone", edit("e1", 8));
    w.both_ways(&["phone", "laptop"]);
    assert_eq!(reps(&w, "laptop", "e1"), Some(8));
    converged(&w, &["phone", "laptop"]);
}

#[test]
fn identical_timestamps_still_order_by_causality() {
    let mut w = apart(&["phone", "laptop"]);
    let frozen = Clock { frozen: Some(ms("2026-03-02T12:00:00Z")), ..Clock::default() };
    *w.clock("phone") = frozen;
    *w.clock("laptop") = frozen;
    w.author("phone", edit("e1", 7));
    w.sync("phone", "laptop");
    w.author("laptop", edit("e1", 8));
    w.both_ways(&["phone", "laptop"]);
    assert_eq!(reps(&w, "phone", "e1"), Some(8));
    converged(&w, &["phone", "laptop"]);
}

#[test]
fn concurrent_edits_are_a_visible_conflict_whichever_syncs_first() {
    for (first, other) in [("phone", "laptop"), ("laptop", "phone")] {
        let mut w = apart(&["phone", "laptop"]);
        w.author("phone", edit("e1", 7));
        w.author("laptop", edit("e1", 8));
        w.sync(first, other);
        w.sync(other, first);
        let snap = w.expected("phone");
        let shown: Vec<&String> = snap["conflicts"].as_object().unwrap().keys().collect();
        assert_eq!(shown, [&key("effort", "e1")]);
        converged(&w, &["phone", "laptop"]);
    }
}

#[test]
fn identical_concurrent_edits_do_not_conflict() {
    let mut w = apart(&["phone", "laptop"]);
    w.author("phone", edit("e1", 6));
    w.author("phone", edit("e1", 7));
    w.author("laptop", edit("e1", 7));
    w.both_ways(&["phone", "laptop"]);
    assert_eq!(w.expected("phone")["conflicts"], json!({}));
    converged(&w, &["phone", "laptop"]);
}

#[test]
fn sequential_edits_on_one_device_never_conflict() {
    let mut w = apart(&["phone", "laptop"]);
    for n in [6, 7, 8] {
        w.author("phone", edit("e1", n));
    }
    w.both_ways(&["phone", "laptop"]);
    assert_eq!(w.expected("laptop")["conflicts"], json!({}));
    assert_eq!(reps(&w, "laptop", "e1"), Some(8));
    converged(&w, &["phone", "laptop"]);
}

#[test]
fn edits_on_three_devices_are_one_conflict() {
    let names = ["phone", "laptop", "tablet"];
    let mut w = apart(&names);
    for (n, name) in names.iter().enumerate() {
        w.author(name, edit("e1", 7 + n as i64));
    }
    w.both_ways(&names);
    assert_eq!(conflicts(&w, "tablet"), 3);
    converged(&w, &names);
}

#[test]
fn resolving_while_a_third_edit_is_in_flight_conflicts_again() {
    let names = ["phone", "laptop", "tablet"];
    let mut w = apart(&names);
    w.author("phone", edit("e1", 7));
    w.author("laptop", edit("e1", 8));
    w.both_ways(&["phone", "laptop"]);
    w.author("phone", resolve(0));
    w.author("tablet", edit("e1", 9));
    w.both_ways(&names);
    assert_eq!(conflicts(&w, "laptop"), 2);
    converged(&w, &names);
}

#[test]
fn undoing_a_resolve_brings_the_conflict_back() {
    let mut w = apart(&["phone", "laptop"]);
    w.author("phone", edit("e1", 7));
    w.author("laptop", edit("e1", 8));
    w.both_ways(&["phone", "laptop"]);
    let fixed = w.author("phone", resolve(0));
    w.author("phone", Intent::Undo(fixed));
    w.both_ways(&["phone", "laptop"]);
    assert_eq!(conflicts(&w, "laptop"), 2);
    converged(&w, &["phone", "laptop"]);
}

#[test]
fn undoing_the_undo_of_a_resolve_resolves_again() {
    let mut w = apart(&["phone", "laptop"]);
    w.author("phone", edit("e1", 7));
    w.author("laptop", edit("e1", 8));
    w.both_ways(&["phone", "laptop"]);
    let fixed = w.author("phone", resolve(0));
    let chosen = reps(&w, "phone", "e1");
    let undo = w.author("phone", Intent::Undo(fixed));
    assert!(!w.refuses("phone", Intent::Undo(undo)));
    w.both_ways(&["phone", "laptop"]);
    assert_eq!(conflicts(&w, "laptop"), 0);
    assert_eq!(reps(&w, "laptop", "e1"), chosen);
    converged(&w, &["phone", "laptop"]);
}

#[test]
fn two_devices_resolving_differently_conflict_and_converge() {
    let mut w = apart(&["phone", "laptop"]);
    w.author("phone", edit("e1", 7));
    w.author("laptop", edit("e1", 8));
    w.both_ways(&["phone", "laptop"]);
    w.author("phone", resolve(0));
    w.author("laptop", resolve(1));
    w.both_ways(&["phone", "laptop"]);
    assert!(conflicts(&w, "phone") > 0);
    converged(&w, &["phone", "laptop"]);
}

fn permutations(items: &[usize]) -> Vec<Vec<usize>> {
    if items.len() <= 1 {
        return vec![items.to_vec()];
    }
    (0..items.len())
        .flat_map(|i| {
            let mut rest = items.to_vec();
            let first = rest.remove(i);
            permutations(&rest).into_iter().map(move |mut p| {
                p.insert(0, first);
                p
            })
        })
        .collect()
}

#[test]
fn undo_racing_an_edit_converges_in_every_delivery_order() {
    let mut w = World::new();
    w.replica("a");
    w.replica("b");
    let log = w.author("a", effort("e1", 5, &at(0)));
    w.sync("a", "b");
    let mine = w.author("a", edit("e1", 6));
    let theirs = w.author("b", edit("e1", 7));
    let undo = w.author("a", Intent::Undo(mine));
    let mut seen = std::collections::BTreeSet::new();
    for (i, order) in permutations(&[log, mine, theirs, undo]).into_iter().enumerate() {
        let name = format!("r{i}");
        w.replica(&name);
        for c in order {
            assert!(!w.deliver(&name, &[c]).contains(&"rejected"));
        }
        w.check(&name);
        seen.insert(w.expected(&name)["records"].to_string());
    }
    assert_eq!(seen.len(), 1);
}

#[test]
fn remove_after_several_edits_leaves_nothing() {
    let mut w = World::new();
    w.replica("phone");
    w.replica("laptop");
    w.author("phone", effort("e1", 5, &at(0)));
    w.author("phone", edit("e1", 6));
    w.author("laptop", effort("e2", 5, &at(0)));
    w.author("phone", edit("e1", 7));
    w.author("phone", remove("e1"));
    w.both_ways(&["phone", "laptop"]);
    assert_eq!(reps(&w, "laptop", "e1"), None);
    assert_eq!(reps(&w, "laptop", "e2"), Some(5));
    converged(&w, &["phone", "laptop"]);
}

#[test]
fn undoing_an_undo_brings_the_edit_back() {
    let mut w = World::new();
    w.replica("phone");
    w.replica("laptop");
    w.author("phone", effort("e1", 5, &at(0)));
    let change = w.author("phone", edit("e1", 6));
    let undo = w.author("phone", Intent::Undo(change));
    assert_eq!(reps(&w, "phone", "e1"), Some(5));
    w.author("phone", Intent::Undo(undo));
    w.both_ways(&["phone", "laptop"]);
    assert_eq!(reps(&w, "laptop", "e1"), Some(6));
    converged(&w, &["phone", "laptop"]);
}

#[test]
fn two_devices_undoing_one_edit_agree_without_a_conflict() {
    let mut w = apart(&["phone", "laptop"]);
    let change = w.author("phone", edit("e1", 6));
    w.sync("phone", "laptop");
    w.author("phone", Intent::Undo(change));
    w.author("laptop", Intent::Undo(change));
    let mut outcomes = w.sync("phone", "laptop");
    outcomes.extend(w.sync("laptop", "phone"));
    assert!(!outcomes.contains(&"rejected"));
    assert_eq!(w.expected("phone")["conflicts"], json!({}));
    assert_eq!(reps(&w, "phone", "e1"), Some(5));
    converged(&w, &["phone", "laptop"]);
}

#[test]
fn redelivery_is_a_reported_no_op() {
    let mut w = World::new();
    w.replica("phone");
    w.replica("laptop");
    let sent: Vec<usize> = (1..4).map(|n| w.author("phone", effort(&format!("e{n}"), 5, &at(0)))).collect();
    w.deliver("laptop", &sent[..2]);
    let mut outcomes = w.deliver("laptop", &sent[1..]);
    outcomes.extend(w.deliver("laptop", &sent));
    assert_eq!(outcomes, ["duplicate", "accepted", "duplicate", "duplicate", "duplicate"]);
    w.check("laptop");
}

#[test]
fn an_id_reused_with_other_content_is_rejected_and_its_neighbours_kept() {
    let mut w = World::new();
    w.replica("phone");
    w.replica("laptop");
    let first = w.author("phone", effort("e1", 5, &at(0)));
    let second = w.author("phone", effort("e2", 5, &at(0)));
    w.deliver("laptop", &[first]);
    let Change { replica, mut events, mut writes, .. } = w.changes[first].clone();
    for e in &mut events {
        e["payload"]["metrics"] = json!({"reps": {"value": 50}});
    }
    for x in &mut writes {
        x.content["metrics"] = json!({"reps": {"value": 50}});
    }
    w.changes.push(Change { replica, events, writes, refused: false });
    let forged = w.changes.len() - 1;
    assert_eq!(w.deliver("laptop", &[forged, second]), ["rejected", "accepted"]);
    assert_eq!(reps(&w, "laptop", "e1"), Some(5));
    assert_eq!(reps(&w, "laptop", "e2"), Some(5));
}
