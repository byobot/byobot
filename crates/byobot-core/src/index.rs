//! A record's index row, worked out from its events alone: its heads (the versions no other event has seen
//! through `prev`), the one that shows, and whether it's live, conflicted or erased.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use crate::canonical::{NotFinite, jcs};
use crate::contract::later;

#[derive(Debug, PartialEq, Eq)]
pub struct Index {
    pub current: Option<String>,
    pub live: bool,
    pub conflict: bool,
    pub erased: bool,
    /// The versions this build understands that nothing has seen, oldest first.
    pub heads: Vec<String>,
    /// The same over every version, newer kinds and schemas included.
    pub tips: Vec<String>,
}

impl Index {
    /// One record's events as held (redacted ones with `redacted_by`), and which of them this build understands.
    pub fn of(events: &[Value], understands: impl Fn(&Value) -> bool) -> Result<Index, NotFinite> {
        let held: BTreeMap<&str, &Value> = events.iter().map(|e| (id(e), e)).collect();
        let erased = events.iter().any(|e| e["op"] == "erase");
        // a redacted event whose erase isn't held yet takes no part, so a forged one can't blank a live record
        let versions: Vec<&Value> = held
            .values()
            .filter(|e| {
                !erased && (e["op"] == "put" || e["op"] == "retract" || later(e)) && e.get("redacted_by").is_none()
            })
            .copied()
            .collect();
        let understood: Vec<&Value> = versions.iter().copied().filter(|e| understands(e)).collect();
        let tips = unseen(&versions, &held);
        let heads = unseen(&understood, &held);
        let current = heads.last();
        let shown: BTreeSet<String> = heads.iter().map(|h| version(h)).collect::<Result<_, _>>()?;
        Ok(Index {
            current: current.map(|e| id(e).to_owned()),
            live: current.is_some_and(|e| e["op"] == "put"),
            conflict: shown.len() > 1,
            erased,
            heads: heads.iter().map(|e| id(e).to_owned()).collect(),
            tips: tips.iter().map(|e| id(e).to_owned()).collect(),
        })
    }
}

/// The events among `among` that none of them has seen, by clock reading then id.
fn unseen<'a>(among: &[&'a Value], held: &BTreeMap<&str, &'a Value>) -> Vec<&'a Value> {
    let seen = ancestors(among, held);
    let mut out: Vec<&Value> = among.iter().copied().filter(|e| !seen.contains(id(e))).collect();
    out.sort_by_key(|e| (e["hlc"].as_str().unwrap_or_default(), id(e)));
    out
}

/// Every event id reachable through `prev` from `starts`, held or not.
fn ancestors<'a>(starts: &[&'a Value], held: &BTreeMap<&str, &'a Value>) -> BTreeSet<&'a str> {
    let mut seen = BTreeSet::new();
    let mut stack: Vec<&str> = starts.iter().flat_map(|e| prev(e)).collect();
    while let Some(i) = stack.pop() {
        if seen.insert(i) {
            if let Some(e) = held.get(i) {
                stack.extend(prev(e));
            }
        }
    }
    seen
}

/// What two heads must share to be the same version.
fn version(event: &Value) -> Result<String, NotFinite> {
    let put = event["op"] == "put";
    jcs(&json!([event["op"], if put { &event["payload"] } else { &Value::Null }]))
}

fn id(event: &Value) -> &str {
    event["id"].as_str().unwrap_or_default()
}

fn prev(event: &Value) -> impl Iterator<Item = &str> {
    event["prev"].as_array().into_iter().flatten().filter_map(Value::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(id: &str, op: &str, hlc: &str, prev: &[&str], value: i64) -> Value {
        json!({"id": id, "op": op, "hlc": hlc, "prev": prev, "payload": {"value": value}})
    }

    fn index(events: &[Value]) -> Index {
        Index::of(events, |e| e.get("kind_version") != Some(&json!(2))).unwrap()
    }

    #[test]
    fn concurrent_versions_conflict_until_one_sees_both() {
        let a = event("a", "put", "1", &[], 1);
        let b = event("b", "put", "2", &["a"], 2);
        let c = event("c", "put", "3", &["a"], 3);
        let split = index(&[a.clone(), b.clone(), c.clone()]);
        assert_eq!(
            (split.heads, split.conflict, split.current),
            (vec!["b".into(), "c".into()], true, Some("c".into()))
        );
        let joined = index(&[a, b, c, event("d", "put", "0", &["b", "c"], 4)]);
        assert_eq!((joined.heads, joined.conflict), (vec!["d".to_string()], false));
    }

    #[test]
    fn heads_with_the_same_content_are_one_version() {
        let index = index(&[event("a", "put", "1", &[], 1), event("b", "put", "2", &[], 1)]);
        assert!(!index.conflict && index.live);
    }

    #[test]
    fn a_version_this_build_cant_read_is_a_tip_but_not_a_head() {
        let mut newer = event("b", "put", "2", &["a"], 2);
        newer["kind_version"] = json!(2);
        let index = index(&[event("a", "put", "1", &[], 1), newer]);
        assert_eq!((index.heads, index.tips), (vec!["a".to_string()], vec!["b".to_string()]));
    }

    #[test]
    fn an_erase_leaves_no_versions() {
        let index = index(&[event("a", "put", "1", &[], 1), event("b", "erase", "2", &["a"], 0)]);
        assert_eq!((index.erased, index.live, index.heads.len()), (true, false, 0));
    }
}
