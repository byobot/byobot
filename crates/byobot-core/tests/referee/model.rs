//! Single scenarios: each ends with the store showing what the model says it should.

use byobot_model::Choice;
use serde_json::json;

use crate::world::{Intent, World, day, rid};

fn log(kind: &str, id: &str, payload: serde_json::Value) -> Intent {
    Intent::Log(vec![(kind.into(), rid(kind, id), payload)])
}

fn session(id: &str, start: &str) -> Intent {
    log("session", id, json!({"time": {"start": start}}))
}

#[test]
fn a_session_logged_shows() {
    let mut w = World::new();
    w.replica("a");
    w.author("a", session("s1", &day(1, 10, 0)));
    w.check("a");
}

#[test]
fn concurrent_edits_conflict_and_resolve() {
    let mut w = World::new();
    w.replica("a");
    w.replica("b");
    w.author("a", session("s1", &day(1, 10, 0)));
    w.both_ways(&["a", "b"]);
    w.author("a", Intent::Edit("session".into(), rid("session", "s1"), json!({"notes": "from a"})));
    w.author("b", Intent::Edit("session".into(), rid("session", "s1"), json!({"notes": "from b"})));
    w.both_ways(&["a", "b"]);
    w.check_all();
    w.author("a", Intent::Resolve("session".into(), rid("session", "s1"), Choice::Version(0)));
    w.both_ways(&["a", "b"]);
    w.check_all();
}
