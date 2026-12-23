//! The server's side: answer one exchange.

use serde_json::{Value, json};

use super::{VERSION, checked, head, outgoing};
use crate::error::Result;
use crate::ids::hex;
use crate::store::{Outcome, Store};
use crate::writes::never_erased;

/// Take what a phone sends and answer with up to `limit` events it hasn't pulled. A phone that names no store has
/// never synced and is sent this store's key; a phone of another store is told so. Every event goes through the
/// same checks as any other, so an erase from a replica of this store is always taken if a command could write it.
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
    let (unwritten, offered): (Vec<&Value>, Vec<&Value>) = sent.iter().partition(|e| unwritable(e).is_some());
    let taken = offered.iter().zip(store.accept_many(offered.iter().copied())?);
    let rejected = taken.filter(|(_, (outcome, _))| *outcome == Outcome::Rejected).map(|(e, (_, why))| (e, why));
    let refused: Vec<Value> = unwritten
        .iter()
        .filter_map(|e| Some((e, unwritable(e)?)))
        .chain(rejected)
        .map(|(event, reason)| json!({"id": event["id"], "reason": reason}))
        .collect();
    let since = request["pulled"].as_i64().unwrap_or_default();
    let ((events, pulled), head) = store.snapshot(|s| Ok((outgoing(s, since, limit)?, head(s)?)))?;
    answer["status"] = "ok".into();
    if let Some(head) = head {
        answer["head"] = head;
    }
    answer["pulled"] = pulled.into();
    answer["pushed"] = request["pushed"].clone();
    answer["events"] = events.into();
    answer["refused"] = refused.into();
    Ok(answer)
}

/// Why no command could have written this event: an erase of a record that has to stay.
fn unwritable(event: &Value) -> Option<String> {
    let text = |key: &str| event["record"][key].as_str().unwrap_or_default();
    if event["op"] == "erase" { never_erased(text("kind"), text("id")) } else { None }
}
