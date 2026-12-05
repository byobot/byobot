//! The phone's side: ask, then apply the answer.

use serde_json::{Value, json};

use super::{VERSION, checked, outgoing};
use crate::error::Result;
use crate::ids::hex;
use crate::store::Store;

/// A server's refusal reason is kept to this many characters.
const REASON: usize = 200;

/// What became of an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// Taken in; `more` when either side has events the other hasn't had yet.
    Synced { more: bool },
    /// The server's log no longer starts as this phone last saw it, so both start over by event id.
    Reset,
    /// The server or the answer belongs to another store.
    OtherStore,
}

/// The next exchange's request: up to `limit` events the server hasn't confirmed. An empty store asks to join the
/// server's store; one that has never synced brings its own, with its key, for an empty server to take up.
pub fn request(store: &Store, limit: usize) -> Result<Value> {
    if store.is_empty()? {
        return Ok(json!({"sync": VERSION, "pulled": 0, "pushed": 0, "events": []}));
    }
    let state = state(store)?;
    let at = |key: &str| state.as_ref().map_or(Value::from(0), |s| s[key].clone());
    let (events, pushed) = outgoing(store, at("pushed").as_i64().unwrap_or_default(), limit)?;
    let mut out = json!({"sync": VERSION, "store_id": store.store_id(), "pulled": at("pulled"), "pushed": pushed,
        "events": events});
    match state {
        None => out["store_key"] = hex(&store.store_key()).into(),
        Some(state) if !state["head"].is_null() => out["head"] = state["head"].clone(),
        Some(_) => {}
    }
    Ok(out)
}

/// Apply a server's answer. A late or repeated one is safe to apply.
pub fn apply(store: &mut Store, answer: &Value) -> Result<Applied> {
    checked("answer", answer)?;
    // an empty phone takes up the store of a server that sent its key
    let key = answer["store_key"].as_str();
    let joining = answer["store_id"] != store.store_id();
    if answer["status"] == "other_store" || (joining && (key.is_none() || !store.is_empty()?)) {
        return Ok(Applied::OtherStore);
    }
    if answer["status"] == "reset" {
        store.set("sync", &json!({"head": null, "pulled": 0, "pushed": 0}).to_string())?;
        return Ok(Applied::Reset);
    }
    let applied = store.transaction(|s| {
        if let (true, Some(key)) = (joining, key) {
            s.adopt(answer["store_id"].as_str().unwrap_or_default(), key)?;
        }
        let end = |s: &Store| -> Result<i64> { Ok(s.head()?.map_or(0, |(seq, _)| seq)) };
        let before = end(s)?;
        s.accept_many(answer["events"].as_array().map(Vec::as_slice).unwrap_or_default())?;
        let after = end(s)?;
        // events just pulled are the server's already, unless the phone still has its own to send first
        let pushed = answer["pushed"].as_i64().unwrap_or_default();
        let pushed = if pushed == before { after } else { pushed };
        let head = answer.get("head").cloned().unwrap_or(Value::Null);
        let pulled = answer["pulled"].as_i64().unwrap_or_default();
        s.set("sync", &json!({"head": head, "pulled": pulled, "pushed": pushed}).to_string())?;
        for refusal in answer["refused"].as_array().into_iter().flatten() {
            let reason: String = refusal["reason"].as_str().unwrap_or_default().chars().take(REASON).collect();
            s.conn().execute(
                "INSERT INTO refused VALUES (?, ?) ON CONFLICT DO UPDATE SET reason = excluded.reason",
                [refusal["id"].as_str().unwrap_or_default(), &reason],
            )?;
        }
        let behind = pulled < head["seq"].as_i64().unwrap_or_default();
        Ok(Applied::Synced { more: behind || after > pushed })
    })?;
    store.compact()?;
    Ok(applied)
}

/// The phone's place in the exchange: the server's head as last seen, how far it has pulled and how far the
/// server has confirmed its own log. None until it has synced.
fn state(store: &Store) -> Result<Option<Value>> {
    Ok(store.get("sync")?.and_then(|text| serde_json::from_str(&text).ok()))
}
