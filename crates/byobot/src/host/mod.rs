//! `byobot host`: one server for the named profiles in a byobot home, each an account with its own store, locked with a
//! key only its person and their apps bring. Phones sync
//! with it and assistants reach it over MCP and the HTTP API, all signed in with OAuth. It speaks plain HTTP on this
//! machine; HTTPS comes from what sits in front of it, such as Caddy or Tailscale.

pub mod accounts;
pub mod apps;
mod arrivals;
mod confirm;
mod connections;
mod deletion;
pub mod email;
mod keys;
pub mod links;
pub mod locks;
pub mod logbooks;
pub mod mail;
pub mod notice;
mod oauth;
mod pages;
mod routes;
mod stalls;
mod tries;
mod whoop;

use std::collections::{BTreeMap, HashMap};
use std::fs::{File, TryLockError};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use byobot_core::error::Error;
use byobot_core::table::{Place, plain_text};
use hyper::server::conn::http1;
use hyper_util::rt::{TokioIo, TokioTimer};
use hyper_util::service::TowerToHyperService;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpListener;
use tokio::sync::{Notify, Semaphore};

use crate::home::{Home, tilde};
use crate::owner::Owner;
use crate::whoop::{App, SignIn, Whoop};
use accounts::{Access, Accounts, Caller};
use arrivals::Arrivals;
use confirm::Confirming;
use links::{AppId, AppLink};
use mail::Asks;
use stalls::Stalls;
use tries::Tries;
use zeroize::Zeroizing;

pub const LISTEN: &str = "127.0.0.1:8765";
/// The most one account's store may take of the disk everyone shares. A year of data is about 30 MiB.
const ACCOUNT_BYTES: i64 = 1 << 30;
/// How much of its logbook one request may read into memory.
const READS: usize = 256 << 20;
/// The longest name a server may have, in characters.
const NAME: usize = 40;

pub struct Host {
    /// Where people and apps reach the server, such as https://byobot.example.com: no path and no slash at the end, so
    /// it is also the `Origin` a browser sends.
    url: String,
    root: PathBuf,
    accounts: Mutex<Accounts>,
    stores: Mutex<HashMap<String, Owner>>,
    /// What seals a sign-in key while it travels in a page's form, made anew at each start.
    forms: Zeroizing<String>,
    /// How the server asks people for an email address, once its owner set that up.
    asks: Option<Asks>,
    confirming: Confirming,
    arrivals: Arrivals,
    /// Usernames tried on each invite, so one can't be used to list who's here.
    picks: Tries,
    /// Where the byobot app comes from, which an invite's page offers first.
    app: Option<AppLink>,
    app_id: Option<AppId>,
    /// The server's WHOOP app, which every account connects through, once its admin set one.
    whoop: Option<App>,
    whoop_at: Box<dyn Fn(&Place) -> Whoop + Send + Sync>,
    /// WHOOP sign-ins under way, by the code in their link, one for each account.
    sign_ins: Mutex<HashMap<String, Pending>>,
    /// Codes traded with WHOOP, so no account can use up what WHOOP allows the server.
    trades: Tries,
    /// Accounts waiting for a WHOOP import, when each last had one, and the importer's nudge.
    imports: Mutex<BTreeMap<String, Arc<Place>>>,
    imported: Mutex<HashMap<String, std::time::Instant>>,
    nudge: Notify,
    _serving: File,
}

/// What a server's owner may set.
#[derive(Default)]
pub struct Settings {
    pub whoop: Option<App>,
    pub asks: Option<Asks>,
    pub app: Option<AppLink>,
    pub app_id: Option<AppId>,
}

/// A signed-in request on a server: the server, and whom it speaks for.
#[derive(Clone)]
pub struct Served {
    pub host: Arc<Host>,
    pub caller: Caller,
}

/// What only a server answers, beside the table's commands: it reaches past the account's store.
pub struct Tool {
    pub name: &'static str,
    pub summary: &'static str,
    pub writes: bool,
    run: fn(&Host, &Caller) -> Result<Value, Error>,
}

pub static TOOLS: [Tool; 1] = [Tool {
    name: "connect_whoop",
    summary: "A link for the person to open: it connects their WHOOP to this account, once, within the hour. The \
              server then imports WHOOP whenever they or an app of theirs connects, at most hourly. Refused while a \
              WHOOP is connected.",
    writes: true,
    run: Host::connect_whoop,
}];

impl Tool {
    pub fn input_schema() -> Value {
        json!({"type": "object", "properties": {}, "additionalProperties": false})
    }

    pub fn call(&self, served: &Served, args: &serde_json::Map<String, Value>) -> Result<Value, Error> {
        if self.writes && served.caller.access < Access::Write {
            return Err(crate::mcp::read_only());
        }
        if !args.is_empty() {
            return Err(Error::Invalid(format!("{} takes no arguments", self.name)));
        }
        (self.run)(&served.host, &served.caller)
    }
}

/// A link to connect WHOOP to an account, not yet used.
struct Pending {
    account: String,
    /// Where the account's logbook is and its key, from the request that made the link.
    place: Arc<Place>,
    /// The approval of the app that made the link; removing it ends the link.
    grant: String,
    sign_in: SignIn,
    expires: std::time::Instant,
    /// What the browser that pressed Continue holds; WHOOP's answer counts only from that browser.
    browser: Option<String>,
}

impl Host {
    pub fn new(root: PathBuf, url: &str, settings: Settings) -> Result<Host, Error> {
        let Settings { whoop, asks, app, app_id } = settings;
        let url = public_url(url)?;
        let serving = hold(&root)?.ok_or_else(|| Error::Conflict("another byobot host is serving this home".into()))?;
        let accounts = Accounts::open(&root.join("host.db"))?;
        accounts.set_setting("url", &url)?;
        accounts.prune()?;
        let host = Host {
            url,
            root,
            accounts: Mutex::new(accounts),
            stores: Mutex::default(),
            forms: Zeroizing::new(accounts::secret()?),
            asks,
            confirming: Confirming::new(),
            arrivals: Arrivals::default(),
            picks: Tries::new("usernames tried on an invite", 100, 15),
            app,
            app_id,
            whoop,
            whoop_at: Box::new(Whoop::sealed),
            sign_ins: Mutex::default(),
            trades: Tries::new("WHOOP sign-ins that failed", 10, 15),
            imports: Mutex::default(),
            imported: Mutex::default(),
            nudge: Notify::new(),
            _serving: serving,
        };
        host.clear_plain()?;
        deletion::finish(&host.root)?;
        Ok(host)
    }

    /// The caller's WHOOP.
    fn whoop(&self, caller: &Caller) -> Whoop {
        self.whoop_in(&self.place(&caller.account, &caller.opens))
    }

    /// The WHOOP of the account whose logbook is at a place.
    fn whoop_in(&self, place: &Place) -> Whoop {
        (self.whoop_at)(place)
    }

    /// What the byobot app shows about its account.
    pub fn account(&self, caller: &Caller) -> Result<Value, Error> {
        let account = caller.account.as_str();
        let (admin, name, replaced) =
            self.accounts(|a| Ok((a.admin()?, a.server_name()?, a.key_replaced(account)?)))?;
        Ok(json!({"account": account, "admin": admin.as_deref() == Some(account), "server_name": name,
            "email": self.email(caller)?, "whoop": self.whoop_status(caller)?,
            "sign_in_key_replaced_at": replaced.map(accounts::when)}))
    }

    /// Refuse anyone but the server's admin on their phone.
    fn admin_only(&self, caller: &Caller) -> Result<(), Error> {
        if caller.access != Access::Sync || self.accounts(|a| a.admin())?.as_ref() != Some(&caller.account) {
            return Err(Error::Forbidden("only the server's admin does this, from the byobot app".into()));
        }
        Ok(())
    }

    /// The admin names the server from the byobot app.
    pub fn rename(&self, caller: &Caller, name: &str) -> Result<Value, Error> {
        self.admin_only(caller)?;
        self.accounts(|a| set_name(a, name))
    }

    /// The admin invites someone from the byobot app: the link that lets them join.
    pub fn invite(&self, caller: &Caller) -> Result<Value, Error> {
        self.admin_only(caller)?;
        Ok(invitation(&self.url, self.accounts(|a| a.invite(None))?))
    }

    /// The invites that wait to be used, and who joined from one, for the admin.
    pub fn invites(&self, caller: &Caller) -> Result<Value, Error> {
        self.admin_only(caller)?;
        self.accounts(|a| a.invites())
    }

    pub fn cancel_invite(&self, caller: &Caller, id: &str) -> Result<Value, Error> {
        self.admin_only(caller)?;
        self.accounts(|a| cancel(a, id))
    }

    fn accounts<T>(&self, f: impl FnOnce(&mut Accounts) -> Result<T, Error>) -> Result<T, Error> {
        let mut accounts = self.accounts.lock().map_err(|_| Error::Store("the accounts lock was poisoned".into()))?;
        f(&mut accounts)
    }

    /// The owner of `account`'s store, started on first use.
    fn store(&self, account: &str) -> Result<Owner, Error> {
        let mut stores = self.stores.lock().map_err(|_| Error::Store("the stores lock was poisoned".into()))?;
        let owner = stores.entry(account.to_string()).or_insert_with(|| {
            Owner::start(|at| logbooks::open(at.ok_or_else(|| Error::Store("a request without its key".into()))?))
        });
        Ok(owner.clone())
    }
}

/// Connections held at once; more are closed. Behind its HTTPS proxy the server needs few, though more
/// than the 64 requests one account may have under way.
const CONNECTIONS: usize = 256;
/// How long a connection may wait for a request's headers, including between requests. A proxy's request is lost if the
/// server closes the idle connection it goes out on, so the proxy has to close it first: Caddy does after 2 minutes.
const HEADERS: Duration = Duration::from_secs(180);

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
        let host = Arc::new(host);
        tokio::spawn(whoop::import(host.clone()));
        let router = routes::router(host);
        let room = Arc::new(Semaphore::new(CONNECTIONS));
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            };
            let Ok(permit) = room.clone().try_acquire_owned() else { continue };
            let router = router.clone();
            tokio::spawn(async move {
                connection(stream, router).await;
                drop(permit);
            });
        }
    })
}

/// Answer one connection's requests until either side closes it.
async fn connection(stream: impl AsyncRead + AsyncWrite + Unpin, router: Router) {
    let _ = http1::Builder::new()
        .timer(TokioTimer::new())
        .header_read_timeout(HEADERS)
        .serve_connection(TokioIo::new(Stalls::new(stream)), TowerToHyperService::new(router))
        .await;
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
            "{at} reaches beyond this machine in plain HTTP, sign-in keys and tokens too; listen on 127.0.0.1 behind HTTPS"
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

/// A link that lets someone new join, for `byobot account invite`. With a named profile, it's for whoever keeps the
/// logbook there: they join with its name, and it's locked once they do.
pub fn invite(home: &Home) -> Result<Value, Error> {
    let mut db = host_db(home)?;
    if let Some(name) = &home.profile {
        if db.joined(name)? {
            return Err(Error::Conflict(format!(
                "{name} already has a sign-in key, and only {name} can make a new one, from the byobot app"
            )));
        }
        if !home.dir.is_dir() {
            return Err(Error::NotFound(format!(
                "no profile {name}; leave out --profile, and whoever you invite picks a username"
            )));
        }
    }
    let url = db.setting("url")?.ok_or_else(|| {
        Error::Invalid("start the server once with `byobot host --url ...`, so invites know its address".into())
    })?;
    Ok(invitation(&url, db.invite(home.profile.as_deref())?))
}

fn invitation(url: &str, (code, expires_at): (String, i64)) -> Value {
    json!({"id": accounts::invite_id(&code), "link": format!("{url}/invite/{code}"),
        "expires_at": accounts::when(expires_at)})
}

/// End an invite nobody used, for `byobot account cancel_invite`.
pub fn cancel_invite(home: &Home, id: &str) -> Result<Value, Error> {
    cancel(&host_db(home)?, id)
}

fn cancel(db: &Accounts, id: &str) -> Result<Value, Error> {
    if !db.cancel_invite(id)? {
        return Err(Error::NotFound("no such invite waits; it may have been used, canceled or expired".into()));
    }
    Ok(json!({"canceled": id}))
}

/// Make the account the server's admin, the one who invites people from the byobot app. There is one admin.
pub fn make_admin(home: &Home) -> Result<Value, Error> {
    let account = account(home)?;
    let db = host_db(home)?;
    if !db.joined(account)? {
        return Err(Error::Invalid(format!("{account} hasn't joined yet; make them the admin after that")));
    }
    db.set_setting("admin", account)?;
    Ok(json!({"admin": account}))
}

/// Name this home's server, for `byobot server name`. The byobot app shows the name to everyone signed in.
pub fn name_server(home: &Home, name: &str) -> Result<Value, Error> {
    set_name(&host_db(home)?, name)
}

/// An empty name leaves the server known by its address.
fn set_name(db: &Accounts, name: &str) -> Result<Value, Error> {
    let name = plain_text(name, NAME + 1);
    if name.chars().count() > NAME {
        return Err(Error::Invalid(format!("a server's name is at most {NAME} characters")));
    }
    db.set_setting("name", &name)?;
    Ok(json!({"server_name": db.server_name()?}))
}

/// Every account on this home's server, each named profile among them, and the invites that wait to be used.
pub fn list(home: &Home) -> Result<Value, Error> {
    let db = host_db(home)?;
    let admin = db.admin()?;
    let mut names = db.names()?;
    names.extend(crate::home::profiles(&home.root));
    names.sort();
    names.dedup();
    let accounts = names
        .iter()
        .map(|n| {
            Ok(json!({"account": n, "joined": db.joined(n)?, "apps": db.grants(n)?.len(),
                "admin": admin.as_deref() == Some(n)}))
        })
        .collect::<Result<Vec<_>, Error>>()?;
    Ok(json!({"accounts": accounts, "invites": db.invites()?["open"]}))
}

/// Remove an account for good, once `confirm` says so: its approvals and sign-in key, and its profile with the logbook.
/// Only while no server serves the home, so none keeps the removed store open.
pub fn remove(home: &Home, confirm: impl FnOnce(&str) -> Result<bool, Error>) -> Result<Value, Error> {
    let account = account(home)?;
    let mut db = host_db(home)?;
    if !home.dir.is_dir() && !db.joined(account)? {
        return Err(Error::NotFound(format!("no account {account}; `byobot account list` shows them")));
    }
    let _held = hold(&home.root)?
        .ok_or_else(|| Error::Conflict("byobot host is serving this home; stop it, then remove the account".into()))?;
    if !confirm(account)? {
        return Err(Error::Invalid(format!("{account} was kept")));
    }
    db.remove(account)?;
    if home.dir.is_dir() {
        std::fs::remove_dir_all(&home.dir).map_err(|e| Error::Store(format!("{}: {e}", tilde(&home.dir))))?;
    }
    Ok(json!({"removed": account,
        "note": "Backups made before now still hold it, locked, until they expire. If WHOOP was connected, they can end \
                 byobot's access in the WHOOP app."}))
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
pub mod tests {
    use axum::routing::{get, post};
    use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream};

    use super::*;

    struct Root(PathBuf);

    impl Root {
        fn new() -> Root {
            Root(std::env::temp_dir().join(format!("byobot-host-{}", accounts::secret().unwrap())))
        }
    }

    impl Drop for Root {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    use accounts::tests::{KEY, invited, join};

    /// `account` on `host`, joined with the sign-in key `KEY`, and its phone.
    pub fn person(host: &Host, account: &str) -> Caller {
        approved(host, account, Access::Sync).0
    }

    /// An app of `account`'s, which joins if it hasn't, and its access token.
    pub fn approved(host: &Host, account: &str, access: Access) -> (Caller, String) {
        if !host.accounts(|a| a.joined(account)).unwrap() {
            let (code, link) = host.accounts(|a| Ok(invited(a, account))).unwrap();
            host.join(&code, &link, KEY, None).unwrap();
        }
        let verifier = "a-verifier-of-at-least-forty-three-characters-long";
        let challenge = data_encoding::BASE64URL_NOPAD.encode(&<sha2::Sha256 as sha2::Digest>::digest(verifier));
        let back = "http://127.0.0.1:9/cb";
        let (_, id, _) = apps::App::register("Example coach", &[back.into()], false).unwrap();
        host.accounts(|a| {
            let code = a.approve(account, KEY, &id, access, &challenge, back)?;
            let token = a.exchange(&code, &id, verifier, None)?["access_token"].as_str().unwrap().to_string();
            Ok((a.caller(&token)?.unwrap(), token))
        })
        .unwrap()
    }

    fn guest(root: &Root) -> Home {
        let home = Home::named(&root.0, "guest");
        std::fs::create_dir_all(&home.dir).unwrap();
        join(&mut host_db(&home).unwrap(), "guest", KEY);
        home
    }

    #[test]
    fn accounts_are_listed_with_whether_they_joined_and_their_apps() {
        let root = Root::new();
        let home = guest(&root);
        Home::named(&root.0, "other").open(true).unwrap();
        host_db(&home).unwrap().set_setting("url", "https://byobot.example.com").unwrap();
        let waiting = invite(&Home { root: root.0.clone(), dir: root.0.clone(), profile: None }).unwrap();
        assert!(make_admin(&Home::named(&root.0, "other")).is_err(), "hasn't joined yet");
        make_admin(&home).unwrap();
        let listed = list(&home).unwrap();
        assert_eq!(
            listed,
            json!({"accounts": [{"account": "guest", "joined": true, "apps": 0, "admin": true},
                {"account": "other", "joined": false, "apps": 0, "admin": false}],
                "invites": [{"id": waiting["id"], "made_at": listed["invites"][0]["made_at"],
                    "expires_at": waiting["expires_at"], "username": null}]})
        );
        cancel_invite(&home, waiting["id"].as_str().unwrap()).unwrap();
        assert_eq!(list(&home).unwrap()["invites"], json!([]));
        assert!(matches!(cancel_invite(&home, waiting["id"].as_str().unwrap()), Err(Error::NotFound(_))));
    }

    #[test]
    fn a_removed_account_leaves_nothing_behind_once_confirmed() {
        let root = Root::new();
        let home = guest(&root);
        let e = remove(&home, |_| Ok(false)).unwrap_err();
        assert!(e.to_string().contains("kept") && home.dir.is_dir(), "{e}");
        let asked = std::cell::Cell::new(String::new());
        remove(&home, |name| {
            asked.set(name.to_string());
            Ok(true)
        })
        .unwrap();
        assert_eq!(asked.take(), "guest");
        assert!(!home.dir.exists());
        let db = host_db(&home).unwrap();
        assert_eq!((db.joined("guest").unwrap(), db.names().unwrap()), (false, vec![]));
        let left: i64 = rusqlite::Connection::open(root.0.join("host.db"))
            .unwrap()
            .query_row("SELECT count(*) FROM accounts", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0);
        assert!(matches!(remove(&home, |_| Ok(true)), Err(Error::NotFound(_))));
    }

    #[test]
    fn an_account_with_only_a_profile_is_removed() {
        let root = Root::new();
        let profile = Home::named(&root.0, "profile_only");
        profile.open(true).unwrap();
        assert_eq!(remove(&profile, |_| Ok(true)).unwrap()["removed"], "profile_only");
        assert_eq!(list(&profile).unwrap(), json!({"accounts": [], "invites": []}));
    }

    #[test]
    fn an_invite_names_only_a_profile_that_is_there_and_hasnt_joined() {
        let root = Root::new();
        let home = guest(&root);
        host_db(&home).unwrap().set_setting("url", "https://byobot.example.com").unwrap();
        assert!(matches!(invite(&home), Err(Error::Conflict(_))), "nobody else replaces a key");
        assert!(matches!(invite(&Home::named(&root.0, "nobody")), Err(Error::NotFound(_))));
        let other = Home::named(&root.0, "other");
        other.open(true).unwrap();
        invite(&other).unwrap();
        assert_eq!(list(&other).unwrap()["invites"][0]["username"], "other");
    }

    #[test]
    fn an_account_isnt_removed_while_a_server_serves_its_home() {
        let root = Root::new();
        let home = guest(&root);
        let _serving = hold(&root.0).unwrap().unwrap();
        let e = remove(&home, |_| panic!("asked while the server runs")).unwrap_err();
        assert!(matches!(e, Error::Conflict(_)) && home.dir.is_dir(), "{e}");
    }

    /// How long Caddy keeps an idle connection to the server.
    const CADDY: Duration = Duration::from_secs(120);

    /// A connection to a server that answers a POST with its body.
    fn connected() -> DuplexStream {
        let (client, server) = tokio::io::duplex(1024);
        tokio::spawn(connection(server, Router::new().route("/", post(|body: String| async { body }))));
        client
    }

    async fn echoes(client: &mut DuplexStream) -> bool {
        client.write_all(b"POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 4\r\n\r\necho").await.unwrap();
        let mut answer = Vec::new();
        while !answer.ends_with(b"echo") {
            if client.read_buf(&mut answer).await.unwrap() == 0 {
                return false;
            }
        }
        true
    }

    #[tokio::test(start_paused = true)]
    async fn an_idle_connection_outlasts_the_proxy_s() {
        let mut client = connected();
        for _ in 0..2 {
            tokio::time::sleep(CADDY).await;
            assert!(echoes(&mut client).await);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_stalled_connection_is_closed() {
        for sent in ["", "POST / HTTP/1.1\r\nHost: 127"] {
            let mut client = connected();
            client.write_all(sent.as_bytes()).await.unwrap();
            let mut answer = Vec::new();
            let closed = tokio::time::timeout(HEADERS + Duration::from_secs(1), client.read_to_end(&mut answer));
            assert!(closed.await.is_ok(), "{sent:?}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_client_that_stops_reading_loses_its_connection() {
        let (mut client, server) = tokio::io::duplex(1024);
        let answers = Router::new().route("/", get(|| async { "x".repeat(1 << 20) }));
        let served = tokio::spawn(connection(server, answers));
        client.write_all(b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").await.unwrap();
        let mut slowly = [0; 1024];
        for _ in 0..10 {
            tokio::time::sleep(stalls::STALLED - Duration::from_secs(1)).await;
            client.read_exact(&mut slowly).await.unwrap();
        }
        assert!(!served.is_finished(), "a slow client keeps its connection");
        tokio::time::timeout(stalls::STALLED + Duration::from_secs(1), served).await.unwrap().unwrap();
    }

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
