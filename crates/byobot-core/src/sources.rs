//! The source lane: connectors write each record they fetch as a revision of a `source_record`, every revision kept.

use std::collections::BTreeSet;
use std::sync::OnceLock;

use serde_json::{Map, Value, json};

use crate::contract;
use crate::error::{Error, Result, invalid};
use crate::ids::mac;
use crate::index::revised_after;
use crate::mappers::{self, RevisionOrder};
use crate::store::{Change, Store};
use crate::time::Moment;

const ACTOR_KIND: &str = "connector";
/// The one source whose samples a phone sends.
const HEALTH: &str = "apple_health";

pub fn record_id(store: &Store, source: &str, source_type: &str, source_id: &str) -> Result<String> {
    let id = store.contract.source_record_id(&json!(source), &json!(source_type), &json!(source_id));
    id.map_err(|_| invalid(format!("{source}: unreadable source id")))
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
    let mut changes = vec![];
    for (source_type, source_id, raw) in records {
        let payload = json!({"source": source, "source_type": source_type, "source_id": source_id, "raw": raw});
        let rid = record_id(store, source, source_type, source_id)?;
        let payload = stamped(store, &rid, payload)?;
        let signed = mac(&key, &payload).map_err(|e| invalid(e.to_string()))?;
        let event_id = derived(store, "source_revision", json!([rid, signed]))?;
        if store.event(&event_id)?.is_some()
            || store.record("source_record", &rid)?.is_some_and(|r| r.erased)
            || restamped(store, &rid, raw)?
            || tombstoned(store, &rid, &json!({"id": event_id, "payload": payload}))?
        {
            continue;
        }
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
        let by = prev.first().cloned().unwrap_or_else(|| store.device_id());
        let event_id = derived(store, "source_deletion", json!([rid, by]))?;
        if store.event(&event_id)?.is_some() || (found.is_some() && prev.is_empty()) {
            continue;
        }
        changes.push(Change {
            kind: "source_record".into(),
            id: rid,
            op: "retract".into(),
            prev: Some(prev),
            event_id: Some(event_id),
            ..Change::default()
        });
    }
    if changes.is_empty() {
        return Ok(vec![]);
    }
    store.write(&json!({"kind": ACTOR_KIND, "id": source}), &changes).map_err(|e| match e {
        Error::Invalid(why) => invalid(format!("{source}: {why}")),
        e => e,
    })
}

/// When the latest record `source` holds started, comparing instants whatever their offsets.
pub fn last_start(store: &Store, source: &str) -> Result<Option<Moment>> {
    let sql = "SELECT max(unixepoch(json_extract(raw, '$.start'), 'subsec')) FROM source_records WHERE source = ?";
    let seconds: Option<f64> = store.conn().query_row(sql, [source], |r| r.get(0))?;
    Ok(seconds.map(|s| Moment { micros: (s * 1e6).round() as i64, offset_minutes: 0 }))
}

fn derived(store: &Store, namespace: &str, parts: Value) -> Result<String> {
    store.contract.derived(namespace, &parts).map_err(|_| invalid("unreadable id"))
}

fn sample_fields() -> Result<&'static BTreeSet<String>> {
    static FIELDS: OnceLock<std::result::Result<BTreeSet<String>, String>> = OnceLock::new();
    match FIELDS.get_or_init(|| {
        let health = contract::shipped_schema("health.schema.json")?;
        Ok(health["$defs"]["sample"]["properties"].as_object().into_iter().flatten().map(|(k, _)| k.clone()).collect())
    }) {
        Ok(fields) => Ok(fields),
        Err(e) => Err(Error::Store(e.clone())),
    }
}

/// The kind of record a HealthKit type is kept as; a type byobot doesn't read is refused.
pub fn sample_type(hk_type: &str) -> Result<&'static str> {
    let known = mappers::codes().map_err(|_| Error::Store("unreadable registry".into()))?.contains_key(hk_type);
    match hk_type {
        "HKWorkoutTypeIdentifier" => Ok("workout"),
        t if known && t.starts_with("HKCategoryType") => Ok("category_sample"),
        t if known && t.starts_with("HKQuantityType") => Ok("quantity_sample"),
        t => Err(invalid(format!("byobot doesn't read the Apple Health type {t}"))),
    }
}

/// Samples as a phone reads them from Apple Health, the only source taken here, and the samples it says were deleted
/// ({source, source_id, type}). Only the fields the contract declares are kept, so one a newer phone adds changes no
/// revision. Written all or none.
pub fn ingest_samples(store: &mut Store, samples: &[Value], deleted: &[Value]) -> Result<Vec<Value>> {
    let mut records = vec![];
    for s in samples {
        let field = |k: &str| s.get(k).and_then(Value::as_str);
        let (Some(HEALTH), Some(source_id), Some(hk)) = (field("source"), field("source_id"), field("type")) else {
            return Err(invalid("each sample needs source apple_health, a source_id and a type"));
        };
        let fields = sample_fields()?;
        let mut kept: Map<String, Value> = s
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(k, _)| fields.contains(*k))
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
        records.push((sample_type(hk)?.to_string(), source_id.to_string(), Value::Object(kept)));
    }
    let mut gone = vec![];
    for d in deleted {
        let field = |k: &str| d.get(k).and_then(Value::as_str);
        let (Some(HEALTH), Some(source_id), Some(hk)) = (field("source"), field("source_id"), field("type")) else {
            return Err(invalid("each deletion needs source apple_health, a source_id and a type"));
        };
        gone.push((sample_type(hk)?.to_string(), source_id.to_string()));
    }
    ingest(store, HEALTH, &records, &gone)
}

/// Text another app wrote, on one line with no control or invisible characters, at most `limit` long.
pub fn plain_text(text: &str, limit: usize) -> String {
    let shown: String = text.chars().map(|c| if hidden(c) { ' ' } else { c }).collect();
    shown.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(limit).collect()
}

/// Unicode's control, format and private-use characters (Cc, Cf, Co); separators are whitespace already.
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
        || matches!(n, 0xE000..=0xF8FF | 0xF0000..=0xFFFFD | 0x100000..=0x10FFFD)
        || FORMAT.iter().any(|&(a, b)| (a..=b).contains(&n))
}

/// A deletion sent before the record was held, and a revision the source didn't make after it.
fn tombstoned(store: &Store, rid: &str, revision: &Value) -> Result<bool> {
    let held = store.history("source_record", rid)?;
    Ok(held.iter().any(|e| e["op"] == "retract" && e["prev"] == json!([]) && !revised_after(revision, e)))
}

/// A changed revision without a time of its own, stamped after the current one, so it is current.
fn stamped(store: &mut Store, rid: &str, payload: Value) -> Result<Value> {
    let found = store.current("source_record", rid)?;
    let Some(found) = found.filter(|_| mappers::revised(&payload).is_empty()) else { return Ok(payload) };
    if restamped(store, rid, &payload["raw"])? {
        return Ok(payload);
    }
    let mut at = Moment { offset_minutes: 0, ..store.now() };
    if let Some(micros) = RevisionOrder::of(&found).micros.filter(|&m| at.micros <= m) {
        at.micros = micros + 1000;
    }
    let stamp = at.stamp().map_err(|_| invalid("the clock is out of range"))?;
    Ok(mappers::stamped(payload, &stamp))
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
        .filter(|e| e["op"] == "put" && e.get("erased_by").is_none())
        .collect();
    puts.sort_by_cached_key(RevisionOrder::of);
    Ok(puts)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_health_store_type_names_its_kind_of_sample_and_an_unknown_one_is_refused() {
        let types =
            ["HKWorkoutTypeIdentifier", "HKCategoryTypeIdentifierSleepAnalysis", "HKQuantityTypeIdentifierStepCount"];
        assert_eq!(types.map(|t| super::sample_type(t).unwrap()), ["workout", "category_sample", "quantity_sample"]);
        for t in ["HKQuantityTypeIdentifierDietaryProtein", "HKCategoryTypeIdentifierMindfulSession", "steps"] {
            assert!(super::sample_type(t).is_err(), "{t}");
        }
    }

    #[test]
    fn plain_text_hides_controls_separators_private_and_format_characters() {
        let shown = ["a\u{7}b", "a\u{2028}b", "a\u{e000}b", "a\u{200b}b", "a b"].map(|t| super::plain_text(t, 9));
        assert_eq!(shown, ["a b"; 5]);
        assert_eq!(super::plain_text(" Example  Watch ", 7), "Example");
    }
}
