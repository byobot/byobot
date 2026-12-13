//! `byobot host`: one server for the named profiles in a byobot home, each an account with its own store. Phones sync
//! with it and assistants reach it over MCP and the HTTP API, all signed in with OAuth. It speaks plain HTTP on this
//! machine; HTTPS comes from what sits in front of it, such as Caddy or Tailscale.

pub mod accounts;
mod oauth;
mod pages;
mod routes;
pub mod signin;

use std::collections::HashMap;
use std::fs::{File, TryLockError};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use byobot_core::error::Error;
use hyper::server::conn::http1;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;

use crate::home::Home;
use crate::owner::Owner;
use accounts::Accounts;
use signin::Tries;

pub const LISTEN: &str = "127.0.0.1:8765";

pub struct Host {
    /// Where people and apps reach the server, such as https://byobot.example.com: no path and no slash at the end, so
    /// it is also the `Origin` a browser sends.
    url: String,
    root: PathBuf,
    accounts: Mutex<Accounts>,
    stores: Mutex<HashMap<String, Owner>>,
    tries: Tries,
    _serving: File,
}

impl Host {
    pub fn new(root: PathBuf, url: &str) -> Result<Host, Error> {
        let url = public_url(url)?;
        let accounts = Accounts::open(&root.join("host.db"))?;
        let serving = hold(&root)?.ok_or_else(|| Error::Conflict("another byobot host is serving this home".into()))?;
        accounts.set_setting("url", &url)?;
        accounts.prune()?;
        Ok(Host {
            url,
            root,
            accounts: Mutex::new(accounts),
            stores: Mutex::default(),
            tries: Tries::default(),
            _serving: serving,
        })
    }

    fn accounts<T>(&self, f: impl FnOnce(&mut Accounts) -> Result<T, Error>) -> Result<T, Error> {
        let mut accounts = self.accounts.lock().map_err(|_| Error::Store("the accounts lock was poisoned".into()))?;
        f(&mut accounts)
    }

    /// The owner of `account`'s store, started on first use.
    fn store(&self, account: &str) -> Result<Owner, Error> {
        let mut stores = self.stores.lock().map_err(|_| Error::Store("the stores lock was poisoned".into()))?;
        let home = Home::named(&self.root, account);
        Ok(stores.entry(account.to_string()).or_insert_with(|| Owner::start(move || home.open(false))).clone())
    }
}

/// Connections held at once; more are closed. Behind its HTTPS proxy the server needs few.
const CONNECTIONS: usize = 64;
/// How long a connection may wait for a request's headers, including between requests.
const HEADERS: Duration = Duration::from_secs(15);

/// Serve until stopped.
pub fn run(host: Host, listen: &str) -> Result<Value, Error> {
    let at: SocketAddr =
        listen.parse().map_err(|_| Error::Invalid(format!("listen on an address such as {LISTEN}")))?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| Error::Store(format!("can't start: {e}")))?;
    runtime.block_on(async {
        let listener =
            TcpListener::bind(at).await.map_err(|e| Error::Conflict(format!("can't listen on {at}: {e}")))?;
        eprintln!("byobot host: serving {} from {at}", host.url);
        if let Some(warning) = exposed(at) {
            eprintln!("byobot host: warning: {warning}");
        }
        let router = routes::router(Arc::new(host));
        let room = Arc::new(Semaphore::new(CONNECTIONS));
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            };
            let Ok(permit) = room.clone().try_acquire_owned() else { continue };
            let service = TowerToHyperService::new(router.clone());
            tokio::spawn(async move {
                let _ = http1::Builder::new()
                    .timer(TokioTimer::new())
                    .header_read_timeout(HEADERS)
                    .serve_connection(TokioIo::new(stream), service)
                    .await;
                drop(permit);
            });
        }
    })
}

/// The lock a running server holds on its home for as long as it runs; None if one already holds it.
fn hold(root: &Path) -> Result<Option<File>, Error> {
    let path = root.join("host.lock");
    let file = accounts::private(&path).map_err(|e| Error::Store(format!("{}: {e}", path.display())))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(Error::Store(format!("{}: {e}", path.display()))),
    }
}

/// A warning when other machines can reach `at`, since the server speaks plain HTTP.
fn exposed(at: SocketAddr) -> Option<String> {
    (!at.ip().is_loopback()).then(|| {
        format!(
            "{at} reaches beyond this machine in plain HTTP, passwords and tokens too; listen on 127.0.0.1 behind HTTPS"
        )
    })
}

/// The account a named profile is on the server. The default profile is no one's, so it isn't served.
fn account(home: &Home) -> Result<&str, Error> {
    home.profile.as_deref().ok_or_else(|| Error::Invalid("name the account with --profile NAME".into()))
}

fn host_db(home: &Home) -> Result<Accounts, Error> {
    Accounts::open(&home.root.join("host.db"))
}

/// A link that lets someone set their account's password, for `byobot account invite`.
pub fn invite(home: &Home) -> Result<Value, Error> {
    let account = account(home)?;
    let db = host_db(home)?;
    let url = db.setting("url")?.ok_or_else(|| {
        Error::Invalid("start the server once with `byobot host --url ...`, so invites know its address".into())
    })?;
    home.open(true)?;
    let code = db.invite(account)?;
    Ok(json!({"account": account, "link": format!("{url}/invite/{code}"),
        "expires_at": accounts::when(accounts::now() + accounts::INVITE_SECONDS)}))
}

/// `byobot account password`, typed at the server.
pub fn set_password(home: &Home, password: &str) -> Result<Value, Error> {
    let account = account(home)?;
    let hash = signin::hash(password)?;
    home.open(true)?;
    host_db(home)?.set_password(account, &hash)?;
    Ok(json!({"account": account, "password_set": true}))
}

/// The apps the account approved.
pub fn apps(home: &Home) -> Result<Value, Error> {
    Ok(json!({"apps": host_db(home)?.grants(account(home)?)?}))
}

/// Remove an app's approval; it has to be approved again to reach the account.
pub fn remove_app(home: &Home, id: &str) -> Result<Value, Error> {
    if !host_db(home)?.revoke(account(home)?, id)? {
        return Err(Error::NotFound(format!("no app {id}; `byobot app list` shows them")));
    }
    Ok(json!({"removed": id}))
}

/// The address people reach the server at: https, or http on this machine for trying it out.
fn public_url(url: &str) -> Result<String, Error> {
    let url = url.trim_end_matches('/');
    let bad = || {
        Error::Invalid(format!(
            "the server's address is https://host[:port] with no path, or http://localhost[:port], not {url:?}"
        ))
    };
    let (scheme, rest) = url.split_once("://").ok_or_else(bad)?;
    let host = rest.rsplit_once(':').filter(|(_, port)| port.parse::<u16>().is_ok()).map_or(rest, |(h, _)| h);
    let plain = |c: char| c.is_ascii_alphanumeric() || ".-[]:".contains(c);
    if rest.is_empty() || !rest.chars().all(plain) || host.is_empty() {
        return Err(bad());
    }
    match scheme {
        "https" => Ok(url.to_string()),
        "http" if ["localhost", "127.0.0.1", "[::1]"].contains(&host) => Ok(url.to_string()),
        _ => Err(bad()),
    }
}

#[cfg(test)]
mod tests {
    use super::{exposed, public_url};

    #[test]
    fn listening_beyond_this_machine_is_warned_of() {
        for here in ["127.0.0.1:8765", "[::1]:8765"] {
            assert_eq!(exposed(here.parse().unwrap()), None, "{here}");
        }
        for there in ["0.0.0.0:8765", "192.0.2.1:8765", "[::]:8765"] {
            assert!(exposed(there.parse().unwrap()).unwrap().contains("plain HTTP"), "{there}");
        }
    }

    #[test]
    fn the_address_is_https_or_http_on_this_machine() {
        assert_eq!(public_url("https://byobot.example.com/").unwrap(), "https://byobot.example.com");
        assert!(public_url("https://byobot.example.com:8443").is_ok());
        assert!(public_url("http://localhost:8765").is_ok());
        assert!(public_url("http://[::1]:8765").is_ok());
        for bad in [
            "http://byobot.example.com",
            "https://byobot.example.com/mcp",
            "byobot.example.com",
            "https://",
            "https://a b",
        ] {
            assert!(public_url(bad).is_err(), "{bad}");
        }
    }
}
