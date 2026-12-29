//! The server's side: answer one exchange.

use serde_json::{Value, json};

use super::{VERSION, checked, head, outgoing};
use crate::combine;
use crate::error::Result;
use crate::ids::hex;
use crate::store::{Outcome, Store};
use crate::writes::never_erased;

/// The head of the server's `store` when it holds anything that a phone of the same store, which sent `start_over`,
/// neither pulled nor said to leave.
pub fn unseen(store: &Store, phone: &Value) -> Result<Option<Value>> {
    let seen = |head: &Value| phone["head"] == *head && phone["pulled"] == head["seq"];
    Ok(head(store)?.filter(|head| phone["store_id"] == store.store_id() && !seen(head)))
}

/// Take what a phone sends and answer with up to `limit` events it hasn't pulled. A phone that names no store has
/// never synced and is sent this store's key; a phone of another store is told so. Every event goes through the
/// same checks as any other, and an erase no command writes is refused: of a setting, say, which could then never be set
/// again. Any other well-formed erase from a replica of this store is always taken. Changes made at once
/// to a planned session are combined, a write of the server's own, before the answer is read.
pub fn serve(store: &mut Store, request: &Value, limit: usize) -> Result<Value> {
    checked("request", request)?;
    let mut answer = json!({"sync": VERSION, "store_id": store.store_id()});
    match request.get("store_id") {
        None => answer["store_key"] = hex(&store.store_key()).into(),
        Some(id) if *id != answer["store_id"] => {
            answer["status"] = "other_store".into();
            return Ok(answer);
        }
        Some(_) => {}
    }
    if let Some(seen) = request.get("head")
        && store.chain_at(seen["seq"].as_i64().unwrap_or_default())?.as_deref() != seen["chain"].as_str()
    {
        answer["status"] = "reset".into();
        return Ok(answer);
    }
    let sent = request["events"].as_array().map(Vec::as_slice).unwrap_or_default();
    let (mut offered, mut refused) = (vec![], vec![]);
    for event in sent {
        match unwritable(event) {
            Some(why) => refused.push((event, why)),
            None => offered.push(event),
        }
    }
    let taken = store.accept_many(offered.iter().copied())?;
    let rejected = offered.into_iter().zip(taken).filter(|(_, (outcome, _))| *outcome == Outcome::Rejected);
    refused.extend(rejected.map(|(event, (_, why))| (event, why)));
    combine::catch_up(store, sent);
    let since = request["pulled"].as_i64().unwrap_or_default();
    let ((events, pulled), head) = store.snapshot(|s| Ok((outgoing(s, since, limit)?, head(s)?)))?;
    answer["status"] = "ok".into();
    if let Some(head) = head {
        answer["head"] = head;
    }
    answer["pulled"] = pulled.into();
    answer["pushed"] = request["pushed"].clone();
    answer["events"] = events.into();
    answer["refused"] = refused.iter().map(|(event, reason)| json!({"id": event["id"], "reason": reason})).collect();
    Ok(answer)
}

/// Why no command could have written this erase.
fn unwritable(event: &Value) -> Option<String> {
    let text = |key: &str| event["record"][key].as_str().unwrap_or_default();
    if event["op"] == "erase" { never_erased(text("kind"), text("id")) } else { None }
}
