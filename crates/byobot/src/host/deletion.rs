//! Deleting an account from its own phone, for good, while the server keeps serving the others.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::Request;
use axum::response::Response;
use axum::routing::post;
use byobot_core::error::Error;
use serde_json::{Value, json};

use super::Host;
use super::accounts::{Caller, secret};
use super::connections::from_phone;
use super::logbooks::{WAIT, alone};
use crate::home::{Home, tilde};

/// Where a deleted account's profile waits for its files to go, out of the server's sight.
const DELETED: &str = "deleted";
/// Deletions take turns, so one asked for twice finds nothing left the second time.
static DELETING: Mutex<()> = Mutex::new(());

/// The route, for the router's signed-in side.
pub fn routes() -> Router<Arc<Host>> {
    Router::new().route("/account/delete", post(delete))
}

/// Delete the phone's account, `{"account": name}`, as `byobot account remove` does. It names the account so nothing
/// else sent here by mistake deletes one.
async fn delete(request: Request) -> Response {
    from_phone(request, |host, caller, sent| {
        if sent["account"] != caller.account.as_str() {
            return Err(Error::Invalid("name the account you're signed in to".into()));
        }
        host.delete_account(caller)
    })
    .await
}

impl Host {
    /// End the caller's account: WHOOP's access, its logbook, then its keys and approvals. The approvals go last, so the
    /// phone can ask again if a step fails.
    fn delete_account(&self, caller: &Caller) -> Result<Value, Error> {
        let account = caller.account.as_str();
        let _turn = DELETING.lock().map_err(|_| Error::Store("the deletion lock was poisoned".into()))?;
        self.forget_whoop_links(account);
        let whoop = self.whoop(caller).disconnect()?;
        let home = Home::named(&self.root, account);
        let aside = if home.dir.is_dir() { Some(put_aside(&home)?) } else { None };
        self.accounts(|a| a.remove(account))?;
        tracing::warn!(account, "deleted the account");
        aside.map_or(Ok(()), |dir| erase(&dir))?;
        Ok(json!({"deleted": account, "whoop": whoop}))
    }
}

/// Move the account's profile away in one step once nobody reads its logbook, so a crash never leaves half of it in
/// place.
fn put_aside(home: &Home) -> Result<PathBuf, Error> {
    let _alone = alone(&home.dir, WAIT)?;
    let aside = home.root.join(DELETED).join(secret()?);
    std::fs::create_dir_all(home.root.join(DELETED))
        .and_then(|()| std::fs::rename(&home.dir, &aside))
        .map_err(|e| Error::Store(format!("{}: {e}", tilde(&home.dir))))?;
    Ok(aside)
}

fn erase(dir: &Path) -> Result<(), Error> {
    if !dir.exists() {
        return Ok(());
    }
    std::fs::remove_dir_all(dir).map_err(|e| Error::Store(format!("{}: {e}", tilde(dir))))
}

/// Delete the profiles that a server stopped midway left aside.
pub fn finish(root: &Path) -> Result<(), Error> {
    erase(&root.join(DELETED))
}
