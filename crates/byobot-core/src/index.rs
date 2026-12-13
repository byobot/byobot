//! A record's index row, worked out from its events alone: its heads (the versions no other event has seen
//! through `prev`), the one that shows, and whether it's live, conflicted or erased. A source record has no
//! heads of its own: its current revision is the latest by its source's account.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Value, json};

use crate::canonical::{BadNumber, jcs};
use crate::contract::later;
use crate::hlc::Reading;
use crate::mappers::RevisionOrder;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Index {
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
    /// One record's events as held (blanked ones with `erased_by`), and which of them this build understands.
    pub(crate) fn of(kind: &str, events: &[Value], understands: impl Fn(&Value) -> bool) -> Result<Index, BadNumber> {
        let held: BTreeMap<&str, &Value> = events.iter().map(|e| (id(e), e)).collect();
        let erased = events.iter().any(|e| e["op"] == "erase");
        // a blanked event whose erase isn't held yet takes no part, so a forged one can't blank a live record
        let versions: Vec<&Value> = held
            .values()
            .filter(|e| {
                !erased && (e["op"] == "put" || e["op"] == "retract" || later(e)) && e.get("erased_by").is_none()
            })
            .copied()
            .collect();
        let understood: Vec<&Value> = versions.iter().copied().filter(|e| understands(e)).collect();
        if kind == "source_record" {
            return Ok(Index::of_source(&understood, erased));
        }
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

    /// A source record's revision: the latest by the source's own account, else the last written. A deletion hides
    /// the record while the revision it names is current; one that names none, sent before the record was held,
    /// hides every revision the source didn't make after it. Source records never conflict.
    fn of_source(versions: &[&Value], erased: bool) -> Index {
        let puts = versions.iter().filter(|e| e["op"] == "put");
        let current = puts.max_by_key(|e| RevisionOrder::of(e));
        let hidden = current.is_some_and(|c| {
            versions.iter().any(|e| {
                let names: Vec<&str> = prev(e).collect();
                e["op"] == "retract" && (names == [id(c)] || names.is_empty() && !revised_after(c, e))
            })
        });
        let shown: Vec<String> = current.map(|c| id(c).to_owned()).into_iter().collect();
        Index {
            current: shown.first().cloned(),
            live: current.is_some() && !hidden,
            conflict: false,
            erased,
            heads: shown.clone(),
            tips: shown,
        }
    }
}

/// Whether the source made a revision after a deletion was written, by its own revision time.
pub(crate) fn revised_after(revision: &Value, deletion: &Value) -> bool {
    let written = deletion["hlc"].as_str().and_then(|h| Reading::parse(h).ok()).map_or(0, |r| r.ms);
    RevisionOrder::of(revision).micros.is_some_and(|m| u64::try_from(m).is_ok_and(|m| m > written * 1000))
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
        if seen.insert(i)
            && let Some(e) = held.get(i)
        {
            stack.extend(prev(e));
        }
    }
    seen
}

/// What two heads must share to be the same version.
fn version(event: &Value) -> Result<String, BadNumber> {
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
        Index::of("setting", events, |e| e.get("kind_version") != Some(&json!(2))).unwrap()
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

    #[test]
    fn source_revisions_made_at_one_time_go_by_content_whatever_their_ids() {
        let put = |id: &str, strain: i64| {
            let raw = json!({"updated_at": "2026-03-02T11:00:00Z", "strain": strain});
            json!({"id": id, "op": "put", "hlc": "1", "prev": [],
                "payload": {"source": "whoop", "source_type": "workout", "source_id": "w", "raw": raw}})
        };
        let current = |events: &[Value]| Index::of("source_record", events, |_| true).unwrap().current;
        assert_eq!(current(&[put("a", 2), put("b", 1)]), Some("a".into()));
        assert_eq!(current(&[put("b", 2), put("a", 1)]), Some("b".into()));
    }

    #[test]
    fn a_deletion_naming_another_revision_leaves_the_current_one() {
        let put = json!({"id": "a", "op": "put", "hlc": "1", "prev": [],
            "payload": {"source": "whoop", "source_type": "workout", "source_id": "w",
                "raw": {"updated_at": "2026-03-02T11:00:00Z"}}});
        let deletion =
            json!({"id": "d", "op": "retract", "hlc": "1795100000000-000000", "prev": ["other"], "payload": {}});
        let index = Index::of("source_record", &[put, deletion], |_| true).unwrap();
        assert!(index.live);
        assert_eq!(index.current.as_deref(), Some("a"));
    }

    #[test]
    fn a_deletion_of_an_older_source_revision_leaves_the_current_one_shown() {
        let put = |id: &str, at: &str| {
            json!({"id": id, "op": "put", "hlc": "1", "prev": [],
                "payload": {"source": "whoop", "source_type": "sleep", "source_id": "s", "raw": {"updated_at": at}}})
        };
        let older = put("a", "2026-03-01T11:00:00Z");
        let current = put("b", "2026-03-02T11:00:00Z");
        let deleted = json!({"id": "r", "op": "retract", "hlc": "1795100000000-000000", "prev": ["a"]});
        let index = Index::of("source_record", &[older, current, deleted], |_| true).unwrap();
        assert_eq!((index.current, index.live), (Some("b".into()), true));
    }

    #[test]
    fn a_source_revised_at_the_deletions_millisecond_is_not_revised_after_it() {
        let revision =
            |at: &str| json!({"payload": {"source": "whoop", "source_type": "sleep", "raw": {"updated_at": at}}});
        let deletion = json!({"hlc": "1795100000000-000000"});
        assert!(!revised_after(&revision("2026-11-19T14:53:20Z"), &deletion));
        assert!(revised_after(&revision("2026-11-19T14:53:20.000001Z"), &deletion));
    }
}
