//! Sync version 1, as `spec/sync.qnt` models it: a phone and its server are replicas of one store, each sending
//! the events the other lacks. The phone asks and the server answers; the caller carries the JSON both ways.

mod client;
mod server;

use std::collections::HashSet;
use std::ops::ControlFlow;

use serde_json::{Value, json};

pub use client::{Applied, apply, refused, request, start_over, synced, unsent};
pub use server::{serve, unseen};

use crate::contract::sync_errors;
use crate::error::{Result, invalid};
use crate::store::Store;

pub const VERSION: i64 = 1;
/// Events each way in one exchange, not counting the erases sent ahead of blank ones.
pub const BATCH: usize = 500;
/// An exchange stops adding events once they pass this many bytes, so it fits under a server's 8 MiB body limit.
const BYTES: usize = 4 << 20;

/// Up to `limit` events after arrival position `since`, fewer once they pass `BYTES`, as `store` holds them, each
/// blank one after its record's erase so the receiver can take it; and the position they reach.
fn outgoing(store: &Store, since: i64, limit: usize) -> Result<(Vec<Value>, i64)> {
    let (mut out, mut sent, mut reach, mut bytes) = (vec![], HashSet::new(), since, 0);
    store.after(since, limit, |seq, event| {
        reach = seq;
        let start = out.len();
        if let Some(erase) = event["erased_by"].as_str().filter(|e| sent.insert(e.to_string())) {
            out.extend(store.event(erase)?);
        }
        if sent.insert(event["id"].as_str().unwrap_or_default().to_string()) {
            out.push(event);
        }
        bytes += out[start..].iter().map(|e| e.to_string().len()).sum::<usize>();
        Ok(if bytes < BYTES { ControlFlow::Continue(()) } else { ControlFlow::Break(()) })
    })?;
    Ok((out, reach))
}

fn head(store: &Store) -> Result<Option<Value>> {
    Ok(store.head()?.map(|(seq, chain)| json!({"seq": seq, "chain": chain})))
}

fn checked(definition: &str, message: &Value) -> Result<()> {
    let errors = sync_errors(definition, message);
    if errors.is_empty() { Ok(()) } else { Err(invalid(format!("not a sync {definition}: {}", errors.join("; ")))) }
}
