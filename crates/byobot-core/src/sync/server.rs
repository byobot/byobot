//! The server's side: answer one exchange.

use serde_json::{Value, json};

use super::{VERSION, checked, head, outgoing};
use crate::error::{Error, Result, invalid};
use crate::ids::hex;
use crate::store::{Outcome, Store};

/// Take what a phone sends and answer with up to `limit` events it hasn't pulled. An empty server takes up the
/// store a phone brings. Every event goes through the same checks as any other, so a well-formed erase from a
/// replica of this store is always taken.
pub fn serve(store: &mut Store, request: &Value, limit: usize) -> Result<Value> {
    checked("request", request)?;
    let joining = request.get("store_id").is_none();
    if !joining && request["store_id"] != store.store_id() && !take_up(store, request)? {
        return Ok(json!({"sync": VERSION, "store_id": store.store_id(), "status": "other_store"}));
    }
    let mut answer = json!({"sync": VERSION, "store_id": store.store_id()});
    if let Some(seen) = request.get("head")
        && store.chain_at(seen["seq"].as_i64().unwrap_or_default())?.as_deref() != seen["chain"].as_str()
    {
        answer["status"] = "reset".into();
        return Ok(answer);
    }
    let sent = request["events"].as_array().map(Vec::as_slice).unwrap_or_default();
    if joining && !sent.is_empty() {
        return Err(invalid("a phone joining a store sends no events"));
    }
    let refused: Vec<Value> = sent
        .iter()
        .zip(store.accept_many(sent)?)
        .filter(|(_, (outcome, _))| *outcome == Outcome::Rejected)
        .map(|(event, (_, reason))| json!({"id": event["id"], "reason": reason}))
        .collect();
    let since = request["pulled"].as_i64().unwrap_or_default();
    let ((events, pulled), head) = store.snapshot(|s| Ok((outgoing(s, since, limit)?, head(s)?)))?;
    answer["status"] = "ok".into();
    if joining {
        answer["store_key"] = hex(&store.store_key()).into();
    }
    if let Some(head) = head {
        answer["head"] = head;
    }
    answer["pulled"] = pulled.into();
    answer["pushed"] = request["pushed"].clone();
    answer["events"] = events.into();
    answer["refused"] = refused.into();
    Ok(answer)
}

/// Take up the store a phone brings, if this one is still empty.
fn take_up(store: &mut Store, request: &Value) -> Result<bool> {
    let (Some(id), Some(key)) = (request["store_id"].as_str(), request["store_key"].as_str()) else {
        return Ok(false);
    };
    match store.adopt(id, key) {
        Err(Error::Conflict(_)) => Ok(false),
        taken => taken.map(|()| true),
    }
}
