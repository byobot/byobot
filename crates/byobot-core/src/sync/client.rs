//! The phone's side: ask, then apply the answer.

use serde_json::{Value, json};

use super::{VERSION, checked, outgoing};
use crate::error::{Error, Result, invalid};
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
    /// The server holds another store, so it has none of this phone's events.
    OtherStore,
}

/// The next exchange's request: up to `limit` events the server hasn't confirmed. A store that has never synced
/// holds nothing and asks for the server's store.
pub fn request(store: &Store, limit: usize) -> Result<Value> {
    let Some(state) = state(store)? else {
        if !store.is_empty()? {
            return Err(Error::Conflict(
                "this store wrote events before its first sync, so it can't take a server's store".into(),
            ));
        }
        return Ok(json!({"sync": VERSION, "pulled": 0, "pushed": 0, "events": []}));
    };
    let (events, pushed) = outgoing(store, state["pushed"].as_i64().unwrap_or_default(), limit)?;
    let mut out = json!({"sync": VERSION, "store_id": store.store_id(), "pulled": state["pulled"], "pushed": pushed,
        "events": events});
    if !state["head"].is_null() {
        out["head"] = state["head"].clone();
    }
    Ok(out)
}

/// What tells a server which store this phone holds, to start its own copy over from it: the server makes an empty one,
/// answers the next request with a reset and takes everything again. `pulled` and `head` are how far this phone has seen,
/// or the server's `leaving` head when its person drops what the phone never took, such as an erase they didn't want.
pub fn start_over(store: &Store, leaving: Option<&Value>) -> Result<Value> {
    let seen = match leaving {
        Some(head) => json!({"pulled": head["seq"], "head": head}),
        None => state(store)?.unwrap_or_default(),
    };
    Ok(json!({"store_id": store.store_id(), "store_key": hex(&store.store_key()), "pulled": seen["pulled"],
        "head": seen["head"]}))
}

/// Apply a server's answer. A store that has never synced takes the server's store from its first one. A late or
/// repeated answer is safe to apply; one from another store is refused.
pub fn apply(store: &mut Store, answer: &Value) -> Result<Applied> {
    checked("answer", answer)?;
    let fresh = state(store)?.is_none();
    if answer["status"] == "other_store" {
        if !fresh {
            restart(store)?;
        }
        return Ok(Applied::OtherStore);
    }
    let id = answer["store_id"].as_str().unwrap_or_default();
    if !fresh && id != store.store_id() {
        return Err(invalid("an answer from another store"));
    }
    if answer["status"] == "reset" {
        restart(store)?;
        return Ok(Applied::Reset);
    }
    let applied = store.transaction(|s| {
        if fresh {
            let key = answer["store_key"].as_str().ok_or_else(|| invalid("the server sent no store key"))?;
            s.adopt(id, key)?;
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

/// Whether the store has synced, and so holds its server's store.
pub fn synced(store: &Store) -> Result<bool> {
    Ok(state(store)?.is_some())
}

/// How many of the phone's events its server doesn't hold: those it hasn't confirmed and those it refused.
pub fn unsent(store: &Store) -> Result<i64> {
    let pushed = state(store)?.map_or(0, |s| s["pushed"].as_i64().unwrap_or_default());
    let sql = "SELECT count(*) FROM events WHERE seq > ? OR id IN (SELECT event_id FROM refused)";
    Ok(store.conn().query_row(sql, [pushed], |r| r.get(0))?)
}

/// The phone's events its server refused, each with the server's reason, by id.
pub fn refused(store: &Store) -> Result<Vec<(String, String)>> {
    let mut stmt = store.conn().prepare("SELECT event_id, reason FROM refused ORDER BY event_id")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

fn restart(store: &Store) -> Result<()> {
    store.set("sync", &json!({"head": null, "pulled": 0, "pushed": 0}).to_string())
}

/// The phone's place in the exchange: the server's head as last seen, how far it has pulled and how far the
/// server has confirmed its own log. None until it has synced.
fn state(store: &Store) -> Result<Option<Value>> {
    Ok(store.get("sync")?.and_then(|text| serde_json::from_str(&text).ok()))
}
