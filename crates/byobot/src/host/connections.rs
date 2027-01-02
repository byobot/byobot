//! What the byobot app shows and changes of its account: the phones and apps signed in to it, its WHOOP, its sign-in key
//! and its logbook on the server.

use std::sync::Arc;

use axum::Router;
use axum::extract::Request;
use axum::response::Response;
use axum::routing::{get, post};
use byobot_core::error::Error;
use serde_json::{Value, json};

use super::accounts::{Access, Caller, Gives, short, when};
use super::routes::{answer, blocking, body_json, refusal};
use super::{Host, Served};
use crate::mcp::Reach;

/// The routes, for the router's signed-in side.
pub fn routes() -> Router<Arc<Host>> {
    Router::new()
        .route("/account/apps", get(list))
        .route("/account/apps/remove", post(remove))
        .route("/account/whoop/disconnect", post(disconnect_whoop))
        .route("/account/key", post(new_key))
        .route("/account/logbook", post(start_over))
}

/// Every phone and app signed in to the account, as `byobot app list` shows them; `this` is the one asking.
async fn list(request: Request) -> Response {
    from_phone(request, |host, caller, _| {
        let mut apps = host.accounts(|a| a.grants(&caller.account))?;
        for app in &mut apps {
            app["this"] = (app["id"] == short(&caller.grant)).into();
        }
        Ok(json!({"apps": apps}))
    })
    .await
}

/// Sign out a phone or an app, `{"id": id}`, as `byobot app remove` does. A phone keeps the copy it has.
async fn remove(request: Request) -> Response {
    from_phone(request, |host, caller, sent| {
        let id = sent["id"].as_str().unwrap_or_default();
        if !host.accounts(|a| a.revoke(&caller.account, id))? {
            return Err(Error::NotFound("no such app; it may have been removed already".into()));
        }
        tracing::warn!(account = caller.account, "removed an app");
        Ok(json!({"removed": id}))
    })
    .await
}

/// End the server's access to the account's WHOOP, as `byobot disconnect whoop` does. What was imported stays.
async fn disconnect_whoop(request: Request) -> Response {
    from_phone(request, |host, caller, _| {
        host.forget_whoop_links(&caller.account);
        host.whoop(caller).disconnect()
    })
    .await
}

/// A link to a new sign-in key, to open in a browser within the hour. `{"fresh": true}` also signs out everywhere.
async fn new_key(request: Request) -> Response {
    from_phone(request, |host, caller, sent| {
        let gives = if sent["fresh"] == true { Gives::Fresh } else { Gives::Again };
        let (code, expires_at) = host.accounts(|a| a.key_link(caller, gives))?;
        Ok(json!({"link": format!("{}/invite/{code}", host.url), "expires_at": when(expires_at)}))
    })
    .await
}

/// Empty the account's logbook on the server, `{"store_id": id, "store_key": key}` as the phone holds them, for the phone
/// to fill again.
async fn start_over(request: Request) -> Response {
    from_phone(request, |host, caller, sent| host.start_over(caller, &sent)).await
}

/// What `f` answers for the caller's account, given the JSON it sent. Only the byobot app may ask.
pub async fn from_phone(
    request: Request,
    f: impl FnOnce(&Host, &Caller, Value) -> Result<Value, Error> + Send + 'static,
) -> Response {
    let Some(Served { host, caller }) = request.extensions().get::<Reach>().and_then(|r| r.served.clone()) else {
        return refusal(&Error::Store("the request wasn't signed in".into()));
    };
    let sent = match body_json(request).await {
        Ok(sent) => sent,
        Err(e) => return refusal(&e),
    };
    if caller.access != Access::Sync {
        return refusal(&Error::Forbidden("only the byobot app does this".into()));
    }
    answer(blocking(move || f(&host, &caller, sent)).await)
}
