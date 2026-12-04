//! The source lane: connectors write each record they fetch as a revision of a `source_record`, every revision kept.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use rusqlite::params;
use serde_json::{Map, Value, json};

use crate::contract;
use crate::ids::mac;
use crate::index::revised_after;
use crate::mappers::{self, RevisionOrder};
use crate::store::{Change, Error, Result, Store};
use crate::wall::Moment;

pub const ACTOR_KIND: &str = "connector";

pub fn record_id(store: &Store, source: &str, source_type: &str, source_id: &str) -> Result<String> {
    let id = store.contract.source_record_id(&json!(source), &json!(source_type), &json!(source_id));
    id.map_err(|_| Error::Invalid(format!("{source}: unreadable source id")))
}

/// Write what a source gave, all or none: (source_type, source_id, raw) revisions, and the (source_type, source_id)
/// it says it deleted. A deletion of a record not held yet is kept, so the record shows only once the source revises
/// it after that. A revision already held, the current one with only a newer revision time, a revision of an erased
/// record or of one deleted before it was held, or a deletion already held, writes nothing. A changed health sample
/// without a revision time is stamped with when it was imported, so it is current.
pub fn ingest(
    store: &mut Store,
    source: &str,
    records: &[(String, String, Value)],
    deleted: &[(String, String)],
) -> Result<Vec<Value>> {
    let key = store.store_key();
    let (mut changes, mut seen) = (vec![], BTreeSet::new());
    for (source_type, source_id, raw) in records {
        let payload = json!({"source": source, "source_type": source_type, "source_id": source_id, "raw": raw});
        let rid = record_id(store, source, source_type, source_id)?;
        let payload = stamped(store, &rid, payload)?;
        let signed = mac(&key, &payload).map_err(|e| Error::Invalid(e.to_string()))?;
        let event_id = derived(store, "source_revision", json!([rid, signed]))?;
        if seen.contains(&event_id)
            || store.event(&event_id)?.is_some()
            || store.record("source_record", &rid)?.is_some_and(|r| r.erased)
            || restamped(store, &rid, raw)?
            || tombstoned(store, &rid, &json!({"id": event_id, "payload": payload}))?
        {
            continue;
        }
        seen.insert(event_id.clone());
        changes.push(Change {
            kind: "source_record".into(),
            id: rid,
            op: "put".into(),
            payload: Some(payload),
            prev: Some(vec![]),
            event_id: Some(event_id),
            ..Change::default()
        });
    }
    for (source_type, source_id) in deleted {
        let rid = record_id(store, source, source_type, source_id)?;
        let found = store.record("source_record", &rid)?;
        let prev: Vec<String> = found.as_ref().filter(|f| f.live).and_then(|f| f.current.clone()).into_iter().collect();
        let mut parts = vec![json!(rid)];
        parts.extend(prev.iter().map(|p| json!(p)));
        let event_id = derived(store, "source_deletion", Value::Array(parts))?;
        if seen.contains(&event_id) || store.event(&event_id)?.is_some() || (found.is_some() && prev.is_empty()) {
            continue;
        }
        seen.insert(event_id.clone());
        changes.push(Change {
            kind: "source_record".into(),
            id: rid,
            op: "retract".into(),
            payload: Some(json!({})),
            prev: Some(prev),
            event_id: Some(event_id),
            ..Change::default()
        });
    }
    if changes.is_empty() {
        return Ok(vec![]);
    }
    store.write(&json!({"kind": ACTOR_KIND, "id": source}), &changes).map_err(|e| match e {
        Error::Invalid(why) => Error::Invalid(format!("{source}: {why}")),
        e => e,
    })
}

fn derived(store: &Store, namespace: &str, parts: Value) -> Result<String> {
    store.contract.derived(namespace, &parts).map_err(|_| Error::Invalid("unreadable id".into()))
}

/// The latest start among a source's current revisions, where the next import picks up.
pub fn last_start(store: &Store, source: &str) -> Result<Option<String>> {
    let sql = "SELECT max(json_extract(raw, '$.start')) FROM source_records WHERE source = ?";
    let found: Option<rusqlite::types::Value> = store.conn().query_row(sql, [source], |r| r.get(0))?;
    Ok(found.and_then(|v| match v {
        rusqlite::types::Value::Text(t) => Some(t),
        _ => None,
    }))
}

fn sample_fields() -> &'static BTreeSet<String> {
    static FIELDS: OnceLock<BTreeSet<String>> = OnceLock::new();
    FIELDS.get_or_init(|| {
        let sync = contract::shipped_schema("sync.schema.json");
        sync["$defs"]["sample"]["properties"].as_object().into_iter().flatten().map(|(k, _)| k.clone()).collect()
    })
}

pub fn sample_type(hk_type: &str) -> &'static str {
    match hk_type {
        "HKWorkoutTypeIdentifier" => "workout",
        t if t.starts_with("HKCategoryType") => "category_sample",
        _ => "quantity_sample",
    }
}

type Batch = (Vec<(String, String, Value)>, Vec<(String, String)>);

/// Samples as a phone reads them from a health store, each its own source's record, and the samples it says were
/// deleted ({source, source_id}, with `type` when known). Only the fields the contract declares are kept, so one a
/// newer phone adds changes no revision. Each source is written all or none.
pub fn ingest_samples(store: &mut Store, samples: &[Value], deleted: &[Value]) -> Result<Vec<(String, Vec<Value>)>> {
    let mut by_source: Vec<(String, Batch)> = vec![];
    for s in samples {
        let field = |k: &str| s.get(k).and_then(Value::as_str);
        let (Some(source), Some(source_id), Some(hk)) = (field("source"), field("source_id"), field("type")) else {
            return Err(Error::Invalid("each sample needs a source, a source_id and a type".into()));
        };
        let mut kept: Map<String, Value> = s
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(k, _)| sample_fields().contains(*k))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for k in ["device", "origin_app"] {
            if let Some(Value::String(t)) = kept.get(k) {
                match plain_text(t, 100) {
                    t if t.is_empty() => kept.remove(k),
                    t => kept.insert(k.into(), t.into()),
                };
            }
        }
        let record = (sample_type(hk).to_string(), source_id.to_string(), Value::Object(kept));
        slot(&mut by_source, source).0.push(record);
    }
    for d in deleted {
        let field = |k: &str| d.get(k).and_then(Value::as_str);
        let (Some(source), Some(source_id)) = (field("source"), field("source_id")) else {
            return Err(Error::Invalid("each deletion needs a source and a source_id".into()));
        };
        let types = match field("type") {
            Some(t) => vec![sample_type(t).to_string()],
            None => {
                let sql = "SELECT source_type FROM source_records WHERE source = ? AND source_id = ?";
                let mut stmt = store.conn().prepare(sql)?;
                let rows = stmt.query_map(params![source, source_id], |r| r.get::<_, String>(0))?;
                rows.collect::<rusqlite::Result<_>>()?
            }
        };
        slot(&mut by_source, source).1.extend(types.into_iter().map(|t| (t, source_id.to_string())));
    }
    by_source
        .into_iter()
        .map(|(source, (records, gone))| Ok((source.clone(), ingest(store, &source, &records, &gone)?)))
        .collect()
}

fn slot<'a>(by_source: &'a mut Vec<(String, Batch)>, source: &str) -> &'a mut Batch {
    let i = match by_source.iter().position(|(s, _)| s == source) {
        Some(i) => i,
        None => {
            by_source.push((source.to_string(), Batch::default()));
            by_source.len() - 1
        }
    };
    &mut by_source[i].1
}

/// Text another app wrote, on one line with no control or invisible characters, at most `limit` long.
pub fn plain_text(text: &str, limit: usize) -> String {
    let shown: String = text.chars().map(|c| if hidden(c) { ' ' } else { c }).collect();
    shown.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(limit).collect()
}

/// Unicode's Cc, Cf, Co, Zl and Zp characters, as Python 3.13's `unicodedata` (Unicode 15.1) has them.
fn hidden(c: char) -> bool {
    const FORMAT: [(u32, u32); 21] = [
        (0x00AD, 0x00AD),
        (0x0600, 0x0605),
        (0x061C, 0x061C),
        (0x06DD, 0x06DD),
        (0x070F, 0x070F),
        (0x0890, 0x0891),
        (0x08E2, 0x08E2),
        (0x180E, 0x180E),
        (0x200B, 0x200F),
        (0x202A, 0x202E),
        (0x2060, 0x2064),
        (0x2066, 0x206F),
        (0xFEFF, 0xFEFF),
        (0xFFF9, 0xFFFB),
        (0x110BD, 0x110BD),
        (0x110CD, 0x110CD),
        (0x13430, 0x1343F),
        (0x1BCA0, 0x1BCA3),
        (0x1D173, 0x1D17A),
        (0xE0001, 0xE0001),
        (0xE0020, 0xE007F),
    ];
    let n = u32::from(c);
    c.is_control()
        || matches!(n, 0x2028 | 0x2029 | 0xE000..=0xF8FF | 0xF0000..=0xFFFFD | 0x100000..=0x10FFFD)
        || FORMAT.iter().any(|&(a, b)| (a..=b).contains(&n))
}

/// A deletion sent before the record was held, and a revision the source didn't make after it.
fn tombstoned(store: &Store, rid: &str, revision: &Value) -> Result<bool> {
    let found = store.event(&derived(store, "source_deletion", json!([rid]))?)?;
    Ok(found.is_some_and(|d| !revised_after(revision, &d)))
}

/// A changed revision without a time of its own, stamped after the current one, so it is current.
fn stamped(store: &mut Store, rid: &str, payload: Value) -> Result<Value> {
    let found = store.current("source_record", rid)?;
    let Some(found) = found.filter(|_| mappers::revised(&payload).is_empty()) else { return Ok(payload) };
    if restamped(store, rid, &payload["raw"])? {
        return Ok(payload);
    }
    let mut at = Moment { offset_minutes: 0, ..store.now() };
    if let Some(seconds) = RevisionOrder::of(&found).seconds.filter(|&s| at.timestamp() <= s) {
        at.micros = micros(seconds) + 1000;
    }
    Ok(mappers::stamped(payload, &at.stamp()))
}

/// Seconds as microseconds, rounded as Python's `datetime.fromtimestamp` rounds them: the fraction, half to even.
fn micros(seconds: f64) -> i64 {
    let whole = seconds.trunc();
    let frac = ((seconds - whole) * 1e6).round_ties_even();
    whole as i64 * 1_000_000 + frac as i64
}

/// The current revision sent again with only a newer revision time, as a day's running total is.
fn restamped(store: &Store, rid: &str, raw: &Value) -> Result<bool> {
    let found = store.current("source_record", rid)?;
    Ok(found
        .is_some_and(|f| crate::canonical::same(&mappers::unstamped(&f["payload"]["raw"]), &mappers::unstamped(raw))))
}

/// Every revision of a source record, oldest first by the source's own account.
pub fn history(store: &Store, rid: &str) -> Result<Vec<Value>> {
    let mut puts: Vec<Value> = store
        .history("source_record", rid)?
        .into_iter()
        .filter(|e| e["op"] == "put" && e.get("redacted_by").is_none())
        .collect();
    puts.sort_by(|a, b| RevisionOrder::of(a).partial_cmp(&RevisionOrder::of(b)).expect("revision times are finite"));
    Ok(puts)
}
