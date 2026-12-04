//! What each source's records read as. So far: when a revision was made, by its source's own account.

use std::cmp::Ordering;

use serde_json::Value;

use crate::contract::{instant, text, truthy};

const UNIX_EPOCH_DAYS: i64 = 719_162;

/// When a revision was made, by its own source's account; "" when the source doesn't say.
pub fn revised(payload: &Value) -> String {
    let raw = &payload["raw"];
    let stamp = match (payload["source"].as_str(), payload["source_type"].as_str()) {
        (Some("whoop"), Some("sleep" | "recovery" | "cycle" | "workout")) => {
            raw.as_object().map(|_| &raw["updated_at"])
        }
        (Some("apple_health"), Some("quantity_sample" | "category_sample" | "workout")) => sample_revised(raw),
        _ => None,
    };
    stamp.filter(|v| truthy(v)).map(text).unwrap_or_default()
}

fn sample_revised(raw: &Value) -> Option<&Value> {
    let raw = raw.as_object()?;
    let inner = raw.get("raw").filter(|v| truthy(v));
    let from_inner = match inner {
        None => None,
        Some(v) => v.as_object()?.get("modified_at"),
    };
    Some(from_inner.filter(|v| truthy(v)).or_else(|| raw.get("modified_at")).unwrap_or(&Value::Null))
}

/// A revision's place in the order its source made them: by revision time as an instant, in seconds. Ties, and
/// revisions without one, go by id, which every device derives alike, so every device picks the same one.
#[derive(Debug, PartialEq)]
pub struct RevisionOrder<'a> {
    pub seconds: Option<f64>,
    pub id: &'a str,
}

impl<'a> RevisionOrder<'a> {
    pub fn of(event: &'a Value) -> RevisionOrder<'a> {
        let seconds = instant(&Value::String(revised(&event["payload"])))
            .ok()
            .map(|micros| (micros - UNIX_EPOCH_DAYS * 86_400_000_000) as f64 / 1e6);
        RevisionOrder { seconds, id: event["id"].as_str().unwrap_or_default() }
    }
}

impl PartialOrd for RevisionOrder<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        let key = |o: &Self| (o.seconds.is_some(), o.seconds.unwrap_or(0.0));
        Some(key(self).partial_cmp(&key(other))?.then_with(|| self.id.cmp(other.id)))
    }
}
