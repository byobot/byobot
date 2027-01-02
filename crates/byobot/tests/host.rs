//! `byobot host`, spoken to over HTTP as a phone, an assistant and a stranger would.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::dbg_macro,
    clippy::todo,
    clippy::unimplemented,
    reason = "clippy.toml's test allowances only reach paths starting with tests/, and this crate lives under crates/"
)]

mod support;

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use byobot_core::table::{self, Applied, BATCH, Store, apply, ingest_samples, request, start_over};
use data_encoding::{BASE64, BASE64URL_NOPAD, HEXLOWER};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::Home;

const RETURN: &str = "http://127.0.0.1:9/callback";
/// Where a phone app returns: its own scheme, which only such an app has, so only it may sync.
const PHONE: &str = "com.example.phone:/signin";

/// A running server, stopped when dropped.
struct Server {
    child: Child,
    url: String,
    agent: ureq::Agent,
    /// Each account's sign-in key, as its person saved it.
    keys: Mutex<HashMap<String, String>>,
}

impl Server {
    fn start(home: &Home) -> Server {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        Server::at(home, port)
    }

    fn at(home: &Home, port: u16) -> Server {
        Server::with(home, port, &[])
    }

    /// A server that asks for email and sends it to `postbox`.
    fn asking(home: &Home, postbox: &Postbox) -> Server {
        let lock = home.ok(&["server", "notice_key"])["notice_lock"].as_str().unwrap().to_string();
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let settings = [
            ("BYOBOT_MAIL_SERVER", postbox.at.as_str()),
            ("BYOBOT_MAIL_USERNAME", "example"),
            ("BYOBOT_MAIL_PASSWORD", "example-password"),
            ("BYOBOT_MAIL_FROM", "byobot <hello@byobot.example.com>"),
            ("BYOBOT_NOTICE_LOCK", &lock),
        ];
        Server::with(home, port, &settings)
    }

    fn with(home: &Home, port: u16, settings: &[(&str, &str)]) -> Server {
        let url = format!("http://127.0.0.1:{port}");
        std::fs::create_dir_all(&home.0).unwrap();
        let log = std::fs::File::create(home.0.join("host.log")).unwrap();
        let child = home
            .command()
            .args(["host", "--url", &url, "--listen", &format!("127.0.0.1:{port}")])
            .env("BYOBOT_WHOOP_CLIENT_ID", "example-client")
            .env("BYOBOT_WHOOP_CLIENT_SECRET", "example-secret")
            .env("ALL_PROXY", "http://127.0.0.1:9")
            .envs(settings.iter().copied())
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .unwrap();
        let agent: ureq::Agent =
            ureq::Agent::config_builder().proxy(None).max_redirects(0).http_status_as_error(false).build().into();
        let server = Server { child, url, agent, keys: Mutex::default() };
        let started = Instant::now();
        while server.get("/").0 != 200 {
            assert!(started.elapsed() < Duration::from_secs(10), "the server didn't start");
            std::thread::sleep(Duration::from_millis(50));
        }
        server
    }

    fn get(&self, path: &str) -> (u16, String) {
        match self.agent.get(format!("{}{path}", self.url)).call() {
            Ok(mut r) => (r.status().as_u16(), r.body_mut().read_to_string().unwrap()),
            Err(_) => (0, String::new()),
        }
    }

    /// A page fetched, or a form with no fields posted to it, with a browser's `headers`.
    fn browse(&self, method: &str, path: &str, headers: &[(&str, &str)]) -> ureq::http::Response<ureq::Body> {
        let url = format!("{}{path}", self.url);
        if method == "POST" {
            let request = headers.iter().fold(self.agent.post(url), |r, (k, v)| r.header(*k, *v));
            return request.send_empty().unwrap();
        }
        headers.iter().fold(self.agent.get(url), |r, (k, v)| r.header(*k, *v)).call().unwrap()
    }

    fn key(&self, account: &str) -> String {
        self.keys.lock().unwrap().get(account).cloned().unwrap_or_default()
    }

    fn form(&self, path: &str, fields: &[(&str, &str)]) -> ureq::http::Response<ureq::Body> {
        self.agent.post(format!("{}{path}", self.url)).send_form(fields.iter().copied()).unwrap()
    }

    /// A signed-in GET's status and answer.
    fn read(&self, path: &str, token: &str) -> (u16, Value) {
        let mut response = self
            .agent
            .get(format!("{}{path}", self.url))
            .header("Authorization", &format!("Bearer {token}"))
            .call()
            .unwrap();
        let status = response.status().as_u16();
        (status, serde_json::from_str(&response.body_mut().read_to_string().unwrap()).unwrap())
    }

    /// A JSON POST, with `token` if given; its status and answer.
    fn post(&self, path: &str, token: Option<&str>, body: &Value) -> (u16, Value) {
        let mut request = self.agent.post(format!("{}{path}", self.url));
        if let Some(t) = token {
            request = request.header("Authorization", &format!("Bearer {t}"));
        }
        let mut response = request.send_json(body).unwrap();
        let status = response.status().as_u16();
        let text = response.body_mut().read_to_string().unwrap();
        (status, serde_json::from_str(&text).unwrap_or(Value::String(text)))
    }

    /// A tool called over MCP, as a stateless client sends it.
    fn mcp(&self, token: &str, tool: &str, arguments: Value) -> Value {
        self.rpc(token, "tools/call", json!({"name": tool, "arguments": arguments}))
    }

    /// One MCP request and its answer.
    fn rpc(&self, token: &str, method: &str, params: Value) -> Value {
        let call = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let mut response = self
            .agent
            .post(format!("{}/mcp", self.url))
            .header("Authorization", &format!("Bearer {token}"))
            .header("Accept", "application/json, text/event-stream")
            .header("MCP-Protocol-Version", "2025-06-18")
            .send_json(&call)
            .unwrap();
        assert_eq!(response.status(), 200);
        serde_json::from_str(&response.body_mut().read_to_string().unwrap()).unwrap()
    }

    /// Raw bytes on a fresh connection, and what came back before the server closed it or went quiet.
    fn raw(&self, bytes: &[u8]) -> String {
        let mut stream = TcpStream::connect(self.url.trim_start_matches("http://")).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        stream.write_all(bytes).unwrap();
        let mut out = Vec::new();
        let _ = stream.read_to_end(&mut out);
        String::from_utf8_lossy(&out).into()
    }

    /// A number from the server process's /proc status, such as its threads.
    #[cfg(target_os = "linux")]
    fn proc(&self, name: &str) -> usize {
        let status = std::fs::read_to_string(format!("/proc/{}/status", self.child.id())).unwrap();
        let line = status.lines().find_map(|l| l.strip_prefix(name)).unwrap();
        line.split_whitespace().next().unwrap().parse().unwrap()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A mail service on this machine that takes every message and hands each one over.
struct Postbox {
    at: String,
    messages: Receiver<String>,
}

impl Postbox {
    fn new() -> Postbox {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = listener.local_addr().unwrap().to_string();
        let (took, messages) = channel();
        std::thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                let mut say = stream.try_clone().unwrap();
                let (mut message, mut inside) = (String::new(), false);
                say.write_all(b"220 ready\r\n").unwrap();
                for line in BufReader::new(stream).lines().map_while(Result::ok) {
                    if inside && line != "." {
                        message += &format!("{line}\n");
                        continue;
                    }
                    if inside {
                        let _ = took.send(std::mem::take(&mut message));
                    }
                    inside = line == "DATA";
                    let answer = match line.split(' ').next().unwrap() {
                        "DATA" => "354 go on",
                        "EHLO" => "250 AUTH PLAIN",
                        "AUTH" => "235 in",
                        "QUIT" => "221 bye",
                        _ => "250 ok",
                    };
                    if say.write_all(format!("{answer}\r\n").as_bytes()).is_err() {
                        break;
                    }
                }
            }
        });
        Postbox { at, messages }
    }

    /// The next message, and the code in its subject if it has one.
    fn next(&self) -> (String, String) {
        let message = self.messages.recv_timeout(Duration::from_secs(10)).unwrap();
        let code = between(&message, "Subject: ", " ").to_string();
        (message, code)
    }

    fn empty(&self) -> bool {
        self.messages.try_recv().is_err()
    }
}

/// The link of a new invite.
fn invite(home: &Home) -> String {
    home.ok(&["account", "invite"])["link"].as_str().unwrap().into()
}

/// An account made from an invite, as its person would, or as whoever keeps a logbook in `name`'s profile already.
fn account(home: &Home, server: &Server, name: &str) {
    let link = match home.0.join("profiles").join(name).is_dir() {
        true => home.ok(&["--profile", name, "account", "invite"])["link"].as_str().unwrap().into(),
        false => invite(home),
    };
    open_link(server, name, &link);
}

/// The code a link ends with.
fn code(link: &str) -> &str {
    link.rsplit_once('/').unwrap().1
}

/// The sign-in key a link gives, saved from one page and filled in on the next. An invite asks for a username first, and
/// a fresh start for the key before it.
fn open_link(server: &Server, name: &str, link: &str) -> String {
    let path = link.strip_prefix(&server.url).unwrap();
    let (status, mut page) = server.get(&format!("{path}?here"));
    assert_eq!(status, 200, "{page}");
    if page.contains("name=\"username\"") {
        let mut asked = server.form(path, &[("step", "username"), ("username", name)]);
        page = asked.body_mut().read_to_string().unwrap();
    }
    if page.contains("name=\"email\"") {
        let mut asked = server.form(path, &[("step", "email"), ("email", &format!("{name}@example.com"))]);
        page = asked.body_mut().read_to_string().unwrap();
    }
    if page.contains("Sign out everywhere") {
        let mut asked = server.form(path, &[("step", "start"), ("password", &server.key(name))]);
        page = asked.body_mut().read_to_string().unwrap();
    }
    let (key, made) = (between(&page, "<p class=\"key\">", "</p>"), between(&page, "name=\"made\" value=\"", "\""));
    let ask = |step: &str, key: &str| {
        let mut asked = server.form(path, &[("step", step), ("made", made), ("password", key)]);
        (asked.status().as_u16(), asked.body_mut().read_to_string().unwrap())
    };
    let (status, asked) = ask("saved", key);
    assert!(status == 200 && asked.contains(&format!("value=\"{name}\" readonly")) && !asked.contains(key), "{asked}");
    let (_, again) = ask("finish", "mistyped");
    assert!(again.contains("class=\"wrong\"") && !again.contains("all set"), "{again}");
    let mut done = server.form(path, &[("step", "finish"), ("made", made), ("password", key)]);
    assert_eq!(done.status(), 200);
    assert!(done.body_mut().read_to_string().unwrap().contains("all set"));
    assert_eq!(server.form(path, &[("step", "finish"), ("made", made), ("password", key)]).status(), 404, "used once");
    server.keys.lock().unwrap().insert(name.into(), key.into());
    key.into()
}

fn between<'a>(text: &'a str, before: &str, after: &str) -> &'a str {
    text.split_once(before).and_then(|(_, rest)| rest.split_once(after)).unwrap_or_else(|| panic!("{text}")).0
}

fn app_id(home: &Home, name: &str) -> String {
    home.ok(&["--profile", name, "app", "list"])["apps"][0]["id"].as_str().unwrap().into()
}

/// The file `name`'s locked logbook is in.
fn logbook(home: &Home, name: &str) -> PathBuf {
    let files = std::fs::read_dir(home.0.join("profiles").join(name)).unwrap().map(|f| f.unwrap().path());
    let mut locked: Vec<_> = files
        .filter(|f| f.extension().is_some_and(|e| e == "db"))
        .filter(|f| f.file_name().unwrap().to_str().unwrap().starts_with("locked-"))
        .collect();
    assert_eq!(locked.len(), 1, "{locked:?}");
    locked.remove(0)
}

const VERIFIER: &str = "a-verifier-of-at-least-forty-three-characters-long";

/// A public app registered to return to `back`; its id.
fn register(server: &Server, back: &str) -> String {
    let (status, app) = server.post(
        "/oauth/register",
        None,
        &json!({"client_name": "Example coach", "redirect_uris": [back], "token_endpoint_auth_method": "none"}),
    );
    assert_eq!(status, 201, "{app}");
    app["client_id"].as_str().unwrap().into()
}

fn challenge() -> String {
    BASE64URL_NOPAD.encode(&Sha256::digest(VERIFIER.as_bytes()))
}

/// The approval page's answer for app `id` signing in as `account`.
fn approval(id: &str, account: &str, key: &str) -> String {
    let challenge = challenge();
    let fields = [
        ("client_id", id),
        ("redirect_uri", RETURN),
        ("response_type", "code"),
        ("code_challenge", challenge.as_str()),
        ("code_challenge_method", "S256"),
        ("account", account),
        ("password", key),
        ("decision", "allow"),
    ];
    fields.iter().map(|(k, v)| format!("{k}={}", v.replace(' ', "+"))).collect::<Vec<_>>().join("&")
}

/// An app registered, approved by `account` for `scope` and signed in; its token answer.
fn sign_in(server: &Server, account: &str, scope: &str) -> Value {
    let returns = if scope.contains("sync") { PHONE } else { RETURN };
    let id = register(server, returns);
    let id = id.as_str();
    let verifier = VERIFIER;
    let challenge = challenge();
    let key = server.key(account);
    let mut fields = vec![
        ("client_id", id),
        ("redirect_uri", returns),
        ("response_type", "code"),
        ("code_challenge", challenge.as_str()),
        ("code_challenge_method", "S256"),
        ("state", "example-state"),
        ("scope", scope),
        ("account", account),
        ("password", key.as_str()),
        ("decision", "allow"),
    ];
    if scope != "read" {
        fields.push(("changes", "on"));
    }
    let back = server.form("/oauth/authorize", &fields);
    assert_eq!(back.status(), 303);
    let to = back.headers()["location"].to_str().unwrap();
    assert!(to.starts_with(returns) && to.contains("state=example-state"), "{to}");
    let code = to.split(['?', '&']).find_map(|p| p.strip_prefix("code=")).unwrap();
    let mut token = server.form(
        "/oauth/token",
        &[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("code_verifier", verifier),
            ("client_id", id),
            ("redirect_uri", returns),
        ],
    );
    assert_eq!(token.status(), 200);
    let mut answer: Value = serde_json::from_str(&token.body_mut().read_to_string().unwrap()).unwrap();
    answer["client_id"] = id.into();
    answer
}

fn token(answer: &Value) -> &str {
    answer["access_token"].as_str().unwrap()
}

fn phone(home: &Home, name: &str) -> Store {
    std::fs::create_dir_all(&home.0).unwrap();
    table::open(home.0.join(format!("{name}.db"))).unwrap()
}

fn effort(store: &mut Store, reps: i64) {
    let payload = json!({"activity_id": "barbell_back_squat", "time": {"start": "2026-03-02T10:00:00-05:00"},
        "metrics": {"reps": {"value": reps}}});
    run(store, "log", json!({"kind": "effort", "payload": payload}));
}

fn run(store: &mut Store, name: &str, args: Value) {
    let args = args.as_object().cloned().unwrap();
    table::command_named(name).unwrap().run(store, &json!({"kind": "human", "id": "me"}), args).unwrap();
}

fn ids(store: &Store) -> Vec<String> {
    let mut ids: Vec<String> = store.events(0).unwrap().iter().map(|e| e["id"].as_str().unwrap().into()).collect();
    ids.sort();
    ids
}

#[test]
fn a_phone_syncs_with_its_account_through_lost_and_repeated_answers() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    let token = sign_in(&server, "guest", "sync");
    assert_eq!(token["scope"], "read write sync");
    let mut phone = phone(&home, "phone");
    let ask = |phone: &Store| server.post("/sync", Some(self::token(&token)), &request(phone, 2).unwrap()).1;

    let first = ask(&phone);
    assert_eq!(apply(&mut phone, &first).unwrap(), Applied::Synced { more: false });
    for reps in 1..=5 {
        effort(&mut phone, reps);
    }
    let assistant = sign_in(&server, "guest", "read write");
    let pushed = server.post("/sync", Some(self::token(&assistant)), &request(&phone, 2).unwrap());
    assert_eq!(pushed.0, 403, "only an app approved to keep a copy syncs");
    let mut nameless = request(&phone, 2).unwrap();
    nameless.as_object_mut().unwrap().remove("store_id");
    let refused = server.post("/sync", Some(self::token(&token)), &nameless);
    assert_eq!(refused.0, 400, "a phone that names no store sends nothing: {}", refused.1);
    let lost = ask(&phone);
    assert_eq!(lost["status"], "ok");
    let mut settled = false;
    for _ in 0..20 {
        let answer = ask(&phone);
        let applied = apply(&mut phone, &answer).unwrap();
        assert_eq!(apply(&mut phone, &answer).unwrap(), applied, "an answer taken twice changes nothing more");
        if applied == (Applied::Synced { more: false }) {
            settled = true;
            break;
        }
    }
    assert!(settled, "sync didn't settle");
    let listed = server.post("/api/list", Some(self::token(&token)), &json!({"kind": "effort"})).1;
    assert_eq!(listed["items"].as_array().unwrap().len(), 5, "{listed}");

    assert_eq!(ids(&kept(&home, &server)), ids(&phone));
}

#[test]
fn an_app_reaches_only_its_own_account_and_writes_only_if_allowed() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    account(&home, &server, "guest_2");
    let writer = sign_in(&server, "guest", "read write");
    let reader = sign_in(&server, "guest", "read");
    let other = sign_in(&server, "guest_2", "read write");
    assert_eq!(writer["scope"], "read write");
    assert_eq!(reader["scope"], "read");

    let gym = json!({"kind": "location", "payload": {"name": "Example gym"}, "id": "example_gym"});
    let (status, logged) = server.post("/api/log", Some(token(&writer)), &gym);
    assert_eq!(status, 200, "{logged}");
    assert_eq!(logged["events"][0]["actor"], json!({"kind": "agent", "id": "Example coach"}));
    let (status, refused) = server.post("/api/log", Some(token(&reader)), &gym);
    assert_eq!((status, refused["error"].as_str()), (403, Some("forbidden")));
    let read = server.mcp(token(&reader), "list", json!({"kind": "location"}));
    assert_eq!(read["result"]["structuredContent"]["items"][0]["id"], "example_gym", "{read}");
    let write = server.mcp(token(&reader), "log", gym.clone());
    assert_eq!(write["result"]["isError"], true, "{write}");
    let elsewhere = server.post("/api/list", Some(token(&other)), &json!({"kind": "location"})).1;
    assert_eq!(elsewhere["items"], json!([]), "accounts don't share a store");

    let apps = home.ok(&["--profile", "guest", "app", "list"]);
    assert_eq!(apps["apps"].as_array().unwrap().len(), 2);
    let id = apps["apps"].as_array().unwrap().iter().find(|a| a["access"] == "read").unwrap()["id"].clone();
    assert!(id.as_str().unwrap().bytes().all(|b| b.is_ascii_hexdigit()), "{id}");
    home.ok(&["--profile", "guest", "app", "remove", id.as_str().unwrap()]);
    assert_eq!(server.post("/api/list", Some(token(&reader)), &json!({"kind": "location"})).0, 401);
    assert_eq!(home.err(&["--profile", "guest", "app", "remove", id.as_str().unwrap()])["error"], "not_found");
}

#[test]
fn a_spent_refresh_token_used_again_ends_the_approval() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    let first = sign_in(&server, "guest", "read write");
    let id = first["client_id"].as_str().unwrap();
    let refresh = |t: &str| {
        let mut r =
            server.form("/oauth/token", &[("grant_type", "refresh_token"), ("refresh_token", t), ("client_id", id)]);
        (r.status().as_u16(), serde_json::from_str::<Value>(&r.body_mut().read_to_string().unwrap()).unwrap())
    };
    let (status, lost) = refresh(first["refresh_token"].as_str().unwrap());
    assert_eq!(status, 200);
    let (status, second) = refresh(first["refresh_token"].as_str().unwrap());
    assert_eq!(status, 200, "an answer lost on the way is given again");
    assert_eq!(server.post("/api/status", Some(token(&lost)), &json!({})).0, 401, "the lost pair ends");
    assert_eq!(server.post("/api/status", Some(token(&second)), &json!({})).0, 200);
    let (status, replay) = refresh(first["refresh_token"].as_str().unwrap());
    assert_eq!((status, replay["error"].as_str()), (400, Some("invalid_grant")));
    assert_eq!(server.post("/api/status", Some(token(&second)), &json!({})).0, 401, "the whole approval is gone");
    assert_eq!(refresh(second["refresh_token"].as_str().unwrap()).0, 400);
    let log = std::fs::read_to_string(home.0.join("host.log")).unwrap();
    let line = log.lines().find(|l| l.contains("spent refresh token")).expect("the replay is logged");
    assert!(line.contains("account=guest") && line.contains("app="), "{line}");
    assert!(!log.contains(first["refresh_token"].as_str().unwrap()), "{log}");
}

#[test]
fn an_app_signs_out_with_any_token_it_holds() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    let metadata: Value = serde_json::from_str(&server.get("/.well-known/oauth-authorization-server").1).unwrap();
    assert_eq!(metadata["revocation_endpoint"], format!("{}/oauth/revoke", server.url));
    let (one, two) = (sign_in(&server, "guest", "read write"), sign_in(&server, "guest", "read"));
    let (one_id, two_id) = (one["client_id"].as_str().unwrap(), two["client_id"].as_str().unwrap());
    let revoke = |fields: &[(&str, &str)]| server.form("/oauth/revoke", fields).status().as_u16();
    let works = |app: &Value| server.post("/api/status", Some(token(app)), &json!({})).0 == 200;

    assert_eq!(revoke(&[("token", token(&one)), ("client_id", two_id)]), 200, "as if unknown");
    assert!(works(&one), "another app's token ends nothing");
    assert_eq!(revoke(&[("token", "not a token"), ("client_id", one_id)]), 200);
    assert_eq!(revoke(&[("client_id", one_id)]), 400);
    assert_eq!(revoke(&[("token", token(&one)), ("client_id", "unknown")]), 401);
    assert_eq!(revoke(&[("token", &"a".repeat(70_000)), ("client_id", one_id)]), 413);
    assert!(works(&one));

    let refresh = one["refresh_token"].as_str().unwrap();
    assert_eq!(revoke(&[("token", refresh), ("token_type_hint", "refresh_token"), ("client_id", one_id)]), 200);
    assert!(!works(&one), "the whole approval ends");
    let again = server
        .form("/oauth/token", &[("grant_type", "refresh_token"), ("refresh_token", refresh), ("client_id", one_id)]);
    assert_eq!(again.status(), 400);
    assert!(works(&two));
    assert_eq!(revoke(&[("token", token(&two)), ("client_id", two_id)]), 200);
    assert!(!works(&two));
    assert_eq!(home.ok(&["--profile", "guest", "app", "list"])["apps"], json!([]));
}

#[test]
fn strangers_are_refused_before_their_body_is_read() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    let app = sign_in(&server, "guest", "read write");

    let unsigned = server
        .raw(b"POST /api/status HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 5\r\nExpect: 100-continue\r\n\r\n");
    assert!(unsigned.starts_with("HTTP/1.1 401"), "{unsigned}");
    assert!(!unsigned.contains("100 Continue"));
    assert!(unsigned.contains("resource_metadata="));

    let smuggled = server.raw(
        b"POST /sync HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 38\r\n\r\nGET /api/openapi.json HTTP/1.1\r\n\r\n",
    );
    assert_eq!(smuggled.matches("HTTP/1.1 ").count(), 1, "a refused body isn't read as a request: {smuggled}");

    let big = format!(
        "POST /api/status HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nContent-Length: 99999999\r\n\r\n",
        token(&app)
    );
    assert!(server.raw(big.as_bytes()).starts_with("HTTP/1.1 413"));

    let mut foreign = server
        .agent
        .post(format!("{}/api/status", server.url))
        .header("Authorization", &format!("Bearer {}", token(&app)))
        .header("Origin", "https://elsewhere.example.com")
        .send_json(json!({}))
        .unwrap();
    assert_eq!(foreign.headers()["connection"], "close", "its unread body leaves the connection unusable");
    assert_eq!(foreign.status(), 403, "{}", foreign.body_mut().read_to_string().unwrap());
    let own = server
        .agent
        .post(format!("{}/api/status", server.url))
        .header("Authorization", &format!("Bearer {}", token(&app)))
        .header("Origin", &server.url)
        .send_json(json!({}))
        .unwrap();
    assert_eq!(own.status(), 200);

    let listen =
        server.agent.get(format!("{}/mcp", server.url)).header("Authorization", &format!("Bearer {}", token(&app)));
    assert_eq!(listen.call().unwrap().status(), 405, "no stream to listen on");
    assert_eq!(server.post("/api/no_such_tool", Some(token(&app)), &json!({})).0, 404);
    assert_eq!(server.post("/api/log", Some(token(&app)), &json!([1])).0, 400);
}

#[test]
fn a_signed_in_client_keeps_its_connection_after_a_refusal() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    let app = sign_in(&server, "guest", "read write");
    for path in ["/api/no_such_tool", "/sync"] {
        let mut stream = TcpStream::connect(server.url.trim_start_matches("http://")).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let headers = format!(
            "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nContent-Length: 2\r\n\r\n",
            token(&app)
        );
        stream.write_all(headers.as_bytes()).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let _ = stream.write_all(b"{}GET /api/openapi.json HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
        let mut out = Vec::new();
        let _ = stream.read_to_end(&mut out);
        let both = String::from_utf8_lossy(&out);
        assert_eq!(both.matches("HTTP/1.1 ").count(), 2, "{path}: {both}");
    }
}

#[test]
fn a_request_that_doesnt_say_its_size_is_taken_up_to_512_kib() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    let app = sign_in(&server, "guest", "read");
    let ask = |spaces: usize| {
        let body = format!("{}{{}}", " ".repeat(spaces));
        server.raw(
            format!(
                "POST /api/status HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nConnection: close\r\n\
                 Transfer-Encoding: chunked\r\n\r\n{:x}\r\n{body}\r\n0\r\n\r\n",
                token(&app),
                body.len()
            )
            .as_bytes(),
        )
    };
    assert!(ask(500 << 10).starts_with("HTTP/1.1 200"));
    let refused = ask(600 << 10);
    assert!(refused.starts_with("HTTP/1.1 400") && refused.contains("512 KiB without a Content-Length"), "{refused}");
}

/// Every command the server offers. A new one is added here and to `hostile`.
const SERVED: [&str; 35] = [
    "conflicts",
    "connect_whoop",
    "correct",
    "describe",
    "edit",
    "effort_history",
    "equipment_change",
    "equipment_list",
    "exclude",
    "import_activities",
    "list",
    "log",
    "plan_follow",
    "plan_now",
    "plan_stop",
    "planning",
    "progress",
    "query",
    "remove",
    "resolve",
    "review",
    "same_as",
    "schema",
    "status",
    "swap_list",
    "undo",
    "validate",
    "versions",
    "workout_add",
    "workout_change",
    "workout_keep",
    "workout_move",
    "workout_now",
    "workout_remove",
    "workout_swap",
];

#[test]
fn the_server_offers_only_the_commands_marked_for_it() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    let app = sign_in(&server, "guest", "read write");
    let api: Value = serde_json::from_str(&server.get("/api/openapi.json").1).unwrap();
    let mut paths: Vec<&str> = api["paths"].as_object().unwrap().keys().map(|p| &p["/api/".len()..]).collect();
    paths.sort();
    assert_eq!(paths, SERVED);
    let listed = server.rpc(token(&app), "tools/list", json!({}));
    let mut tools: Vec<&str> =
        listed["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    tools.sort();
    assert_eq!(tools, SERVED);
    let whoop = listed["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "connect_whoop").unwrap();
    assert_eq!(whoop["annotations"]["readOnlyHint"], false, "{whoop}");

    let path = json!({"path": home.0.join("host.db").to_str().unwrap()});
    let (status, answer) = server.post("/api/import_logbook", Some(token(&app)), &path);
    assert!(status == 404 && answer["message"].as_str().unwrap().starts_with("no command"), "{answer}");
    let called = server.mcp(token(&app), "import_logbook", path);
    assert!(called["error"]["message"].as_str().unwrap().starts_with("unknown tool"), "{called}");
}

/// Arguments to `tool` that aim at another account's records, its store's file or the server's limits.
fn hostile(tool: &str, store: &str, record: &str, event: &Value) -> Value {
    let gym = || json!({"kind": "location", "id": "example_gym"});
    match tool {
        "conflicts" | "versions" => gym(),
        "connect_whoop" => json!({}),
        "correct" => json!({"id": record, "fields": {"notes": "changed"}}),
        "describe" => json!({"table": "events", "values": 100}),
        "edit" => json!({"kind": "location", "id": "example_gym", "patch": {"name": "Taken"}}),
        "effort_history" | "swap_list" => {
            json!({"activity": "barbell_back_squat", "location": "example_gym", "limit": 1_000_000})
        }
        "equipment_change" => json!({"location": "example_gym", "lacks": ["barbell"]}),
        "equipment_list" => json!({"location": "example_gym"}),
        "exclude" => json!({"id": record, "reason": "taken"}),
        "import_activities" => json!({"activities": [{"id": "barbell_back_squat"}], "existing": "replace"}),
        "list" => json!({"kind": "event", "limit": 1_000_000}),
        "log" => json!({"kind": "effort", "id": record, "payload": {"activity_id": "barbell_back_squat"}}),
        "query" => json!({"sql": format!("SELECT * FROM pragma_table_info('events', '{store}')")}),
        "remove" => json!({"kind": "effort", "id": record}),
        "resolve" => json!({"kind": "location", "id": "example_gym", "choice": "keep", "seen": [event["id"]]}),
        "progress" => json!({"of": "strength", "days": 3660, "activity": "barbell_back_squat"}),
        "review" => json!({"weeks": 520}),
        "same_as" => json!({"id": record, "other_id": record}),
        "schema" => json!({"name": "sql"}),
        "planning" | "status" => json!({}),
        "plan_follow" => json!({"plan": record, "from": "0001-01-01", "until": "9999-12-31"}),
        "plan_now" => json!({"weeks": 53, "from": "9999-12-31"}),
        "plan_stop" => json!({"from": "0001-01-01"}),
        "undo" => json!({"event_id": event["id"]}),
        "validate" => json!({"kind": "event", "document": event}),
        "workout_add" => {
            json!({"activity": "barbell_back_squat", "to": record, "at": 200, "rounds": 1000, "planned_session": record})
        }
        "workout_change" => json!({"id": record, "targets": {"reps": {"value": 1e9}}, "rounds": 1000,
                                     "notes": "taken", "planned_session": record}),
        "workout_keep" => json!({"planned_session": record, "reason": "taken"}),
        "workout_move" => json!({"id": record, "to": 200, "planned_session": record}),
        "workout_now" => json!({}),
        "workout_remove" => json!({"id": record, "planned_session": record, "reason": "taken"}),
        "workout_swap" => {
            json!({"effort": record, "to": "barbell_back_squat", "planned_session": record, "reason": "taken"})
        }
        _ => panic!("{tool} is served: give it hostile arguments here"),
    }
}

#[test]
fn every_served_command_keeps_to_its_own_account_and_its_app_s_access() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    account(&home, &server, "guest_2");
    let (writer, reader) = (sign_in(&server, "guest", "read write"), sign_in(&server, "guest", "read"));
    let victim = sign_in(&server, "guest_2", "read write");
    const MARK: &str = "Only the other account knows this";
    let gym = json!({"kind": "location", "id": "example_gym", "payload": {"name": MARK}});
    assert_eq!(server.post("/api/log", Some(token(&victim)), &gym).0, 200);
    let effort = json!({"kind": "effort", "payload": {"activity_id": "barbell_back_squat", "location_id": "example_gym",
        "time": {"start": "2026-03-02T10:00:00-05:00"}, "metrics": {"reps": {"value": 5}}, "notes": MARK}});
    let (status, logged) = server.post("/api/log", Some(token(&victim)), &effort);
    assert_eq!(status, 200, "{logged}");
    let event = logged["events"][0].clone();
    let record = event["record"]["id"].as_str().unwrap();
    let own = json!({"kind": "location", "id": "example_gym", "payload": {"name": "Example gym"}});
    assert_eq!(server.post("/api/log", Some(token(&writer)), &own).0, 200, "the same id in another account");
    let events = |app: &Value| server.post("/api/list", Some(token(app)), &json!({"kind": "event"})).1;
    let before = events(&victim);
    let store = logbook(&home, "guest_2");
    let store = store.to_str().unwrap();

    for tool in SERVED {
        let args = hostile(tool, store, record, &event);
        let writes = table::commands().iter().find(|c| c.tool() == tool).is_none_or(|c| c.writes);
        let (status, answer) = server.post(&format!("/api/{tool}"), Some(token(&reader)), &args);
        if writes {
            assert_eq!((status, answer["error"].as_str()), (403, Some("forbidden")), "{tool} by a read-only app");
        }
        for (app, answer) in
            [(&reader, (status, answer)), (&writer, server.post(&format!("/api/{tool}"), Some(token(&writer)), &args))]
        {
            let (status, answer) = answer;
            assert!(status < 500, "{tool}: {status} {answer}");
            let text = answer.to_string();
            assert!(!text.contains(MARK), "{tool} leaked the other account's data: {text}");
            assert_eq!(server.post("/api/status", Some(token(app)), &json!({})).0, 200, "{tool} left the server well");
        }
    }
    assert_eq!(events(&victim), before, "the other account's logbook is as it was");
}

const ENDLESS: &str = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT count(*) FROM n";

#[test]
fn a_query_reaches_only_its_own_store_and_stops_at_its_limits() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    account(&home, &server, "guest_2");
    let app = sign_in(&server, "guest", "read write");
    let other = logbook(&home, "guest_2");
    let other = other.to_str().unwrap();
    let query = |sql: &str| server.post("/api/query", Some(token(&app)), &json!({"sql": sql}));
    for sql in [
        format!("ATTACH '{other}' AS other"),
        format!("SELECT * FROM pragma_table_info('events', '{other}')"),
        "SELECT * FROM meta".into(),
        "SELECT load_extension('/tmp/example')".into(),
        "PRAGMA writable_schema = ON".into(),
        "DELETE FROM events".into(),
        "SELECT readfile('/etc/hostname')".into(),
    ] {
        let (status, answer) = query(&sql);
        assert_eq!((status, answer["error"].as_str()), (400, Some("invalid")), "{sql}: {answer}");
    }

    let started = Instant::now();
    let endless = std::thread::scope(|s| {
        let endless = s.spawn(|| query(ENDLESS));
        std::thread::sleep(Duration::from_millis(500));
        let other = sign_in(&server, "guest_2", "read");
        assert_eq!(server.post("/api/status", Some(token(&other)), &json!({})).0, 200, "other accounts aren't held up");
        endless.join().unwrap()
    });
    assert_eq!(endless.0, 400, "{}", endless.1);
    assert!(endless.1["message"].as_str().unwrap().starts_with("query stopped after 10 s"), "{}", endless.1);
    assert!(started.elapsed() < Duration::from_secs(20));

    let big = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n LIMIT 20) \
               SELECT printf('%.*c', 900000, 'x') FROM n";
    let (status, answer) = query(big);
    assert_eq!(status, 400);
    assert!(answer["message"].as_str().unwrap().contains("the answer is over 8 MiB"), "{answer}");
}

#[test]
fn many_apps_at_once_lose_no_write() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    let apps: Vec<Value> = (0..4).map(|_| sign_in(&server, "guest", "read write")).collect();
    std::thread::scope(|s| {
        for (n, app) in apps.iter().enumerate() {
            for t in 0..8 {
                let server = &server;
                s.spawn(move || {
                    for reps in 0..5 {
                        let effort = json!({"kind": "effort", "payload": {"activity_id": "barbell_back_squat",
                            "time": {"start": format!("2026-03-0{}T10:{t:02}:{reps:02}-05:00", n + 1)},
                            "metrics": {"reps": {"value": reps + 1}}}});
                        let (status, answer) = server.post("/api/log", Some(token(app)), &effort);
                        assert_eq!(status, 200, "{answer}");
                        assert_eq!(server.post("/api/list", Some(token(app)), &json!({"kind": "effort"})).0, 200);
                    }
                });
            }
        }
    });
    let all = server.post("/api/list", Some(token(&apps[0])), &json!({"kind": "effort", "limit": 1000})).1;
    assert_eq!(all["items"].as_array().unwrap().len(), 4 * 8 * 5, "{all}");
}

#[test]
fn a_code_works_once_for_its_own_app_and_verifier() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    let (id, other) = (register(&server, RETURN), register(&server, RETURN));
    let plain = format!(
        "/oauth/authorize?client_id={id}&redirect_uri={RETURN}&response_type=code&code_challenge_method=plain\
         &code_challenge={}",
        challenge()
    );
    let refused = server.agent.get(format!("{}{plain}", server.url)).call().unwrap();
    assert!(refused.status() == 400 && refused.headers().get("location").is_none(), "S256 only, and shown, not sent");
    let sync = format!(
        "/oauth/authorize?client_id={id}&redirect_uri={RETURN}&response_type=code&code_challenge_method=S256\
         &code_challenge={}&scope=sync",
        challenge()
    );
    let mut refused = server.agent.get(format!("{}{sync}", server.url)).call().unwrap();
    assert_eq!(refused.status(), 400);
    assert!(refused.body_mut().read_to_string().unwrap().contains("may sync"), "only an app on its own scheme syncs");
    let code = || {
        let request = server.agent.post(format!("{}/oauth/authorize", server.url));
        let back = request.content_type("application/x-www-form-urlencoded").send(approval(
            &id,
            "guest",
            &server.key("guest"),
        ));
        let to = back.unwrap().headers()["location"].to_str().unwrap().to_string();
        to.split(['?', '&']).find_map(|p| p.strip_prefix("code=")).unwrap().to_string()
    };
    let trade = |fields: &[(&str, &str)]| {
        let mut r = server.form("/oauth/token", fields);
        (r.status().as_u16(), serde_json::from_str::<Value>(&r.body_mut().read_to_string().unwrap()).unwrap())
    };
    let exchange = |code: &str, app: &str, verifier: &str| {
        trade(&[("grant_type", "authorization_code"), ("code", code), ("code_verifier", verifier), ("client_id", app)])
    };

    let wrong = code();
    assert_eq!(exchange(&wrong, &id, "another-verifier-of-at-least-forty-three-characters").0, 400);
    assert_eq!(exchange(&wrong, &id, VERIFIER).0, 400, "a code goes with its first use");
    assert_eq!(exchange(&code(), &other, VERIFIER).0, 400, "only its own app trades a code");
    let right = code();
    let (status, tokens) = exchange(&right, &id, VERIFIER);
    assert_eq!(status, 200, "{tokens}");
    let refresh = tokens["refresh_token"].as_str().unwrap();
    let by = |app: &str| trade(&[("grant_type", "refresh_token"), ("refresh_token", refresh), ("client_id", app)]);
    assert_eq!(by(&other).0, 400, "only its own app spends a refresh token");
    let (status, tokens) = by(&id);
    assert_eq!(status, 200);
    assert_eq!(server.post("/api/status", Some(token(&tokens)), &json!({})).0, 200);
    assert_eq!(exchange(&right, &id, VERIFIER).0, 400, "a code works once");
    assert_eq!(server.post("/api/status", Some(token(&tokens)), &json!({})).0, 401, "and ends what it got");
}

#[test]
fn an_invite_gives_the_key_its_page_showed_to_the_username_its_person_picked() {
    let home = Home::new();
    let server = Server::start(&home);
    let path = |link: String| link.strip_prefix(&server.url).unwrap().to_string();
    let (first, other) = (path(invite(&home)), path(invite(&home)));
    let send = |path: &str, fields: &[(&str, &str)]| {
        let mut r = server.form(path, fields);
        (r.status().as_u16(), r.body_mut().read_to_string().unwrap())
    };
    let pick = |path: &str, name: &str| send(path, &[("step", "username"), ("username", name)]).1;
    for early in ["saved", "finish", "email"] {
        assert!(send(&first, &[("step", early), ("made", "x"), ("password", "x")]).1.contains("name=\"username\""));
    }
    for bad in ["", "Sam Example", "../guest", &"a".repeat(41), "<b>"] {
        let page = pick(&first, bad);
        assert!(page.contains("class=\"wrong\"") && !page.contains("class=\"key\"") && !page.contains("<b>"), "{page}");
    }
    let shown = |path: &str, name: &str| {
        let page = pick(path, name);
        assert!(page.contains("<strong>guest</strong>") && page.contains("Nobody can get it back"), "{page}");
        let key = between(&page, "<p class=\"key\">", "</p>").to_string();
        (key, between(&page, "name=\"made\" value=\"", "\"").to_string())
    };
    let ((old, _), (key, made)) = (shown(&first, "Guest "), shown(&first, "guest"));
    assert_ne!(old, key, "each time shows its own");
    let taken = pick(&other, "guest");
    assert!(taken.contains("Someone has this one. guest_2 is free.") && !taken.contains("class=\"key\""), "{taken}");
    for (key, made) in [("", made.as_str()), (&old, &made), ("chosen", "chosen"), ("chosen", "")] {
        let page = send(&first, &[("step", "finish"), ("made", made), ("password", key)]).1;
        assert!(!page.contains("all set") && !page.contains(&format!("value=\"{key}\" req")), "{key} {made}: {page}");
    }
    pick(&other, "guest_2");
    let theirs = send(&other, &[("step", "finish"), ("made", &made), ("password", &key)]).1;
    assert!(!theirs.contains("all set") && theirs.contains("name=\"username\""), "another link's: {theirs}");
    pick(&first, "robin");
    let renamed = send(&first, &[("step", "finish"), ("made", &made), ("password", &key)]).1;
    assert!(!renamed.contains("all set"), "a key saved for another username: {renamed}");
    let (key, made) = shown(&first, "guest");
    assert_eq!(home.ok(&["account", "list"])["accounts"], json!([]));

    let typed = key.to_uppercase().replace('-', " ");
    assert!(send(&first, &[("step", "finish"), ("made", &made), ("password", &typed)]).1.contains("all set"));
    server.keys.lock().unwrap().insert("guest".into(), key);
    sign_in(&server, "guest", "read");
    assert_eq!(server.get(&first).0, 404, "used once");
    let again = home.err(&["--profile", "guest", "account", "invite"]);
    assert_eq!(again["error"], "conflict", "nobody else replaces a key: {again}");
}

/// A link the phone asks for, to a new sign-in key or a fresh start.
fn key_link(server: &Server, phone: &Value, fresh: bool) -> String {
    let (status, link) = server.post("/account/key", Some(token(phone)), &json!({"fresh": fresh}));
    assert_eq!(status, 200, "{link}");
    link["link"].as_str().unwrap().into()
}

#[test]
fn a_phone_makes_a_new_key_that_the_old_one_can_cancel() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    let [reader, writer, phone] = ["read", "read write", "sync"].map(|scope| sign_in(&server, "guest", scope));
    for app in [&reader, &writer] {
        assert_eq!(server.post("/account/key", Some(token(app)), &json!({})).0, 403, "only the byobot app");
        assert_eq!(server.post("/account/logbook", Some(token(app)), &json!({})).0, 403);
    }
    let old = server.key("guest");
    let new = open_link(&server, "guest", &key_link(&server, &phone, false));
    assert_ne!(old, new);
    let works = |app: &Value| server.post("/api/status", Some(token(app)), &json!({})).0 == 200;
    assert!(works(&reader) && works(&phone), "nobody is signed out");
    assert!(server.read("/account", token(&phone)).1["sign_in_key_replaced_at"].is_string());
    let twice = server.post("/account/key", Some(token(&phone)), &json!({}));
    assert_eq!(twice.0, 409, "the old key keeps its week: {}", twice.1);
    let thief = sign_in(&server, "guest", "read write");
    let whoop = server.post("/api/connect_whoop", Some(token(&thief)), &json!({})).1["link"].clone();
    let whoop = whoop.as_str().unwrap().strip_prefix(&server.url).unwrap();
    assert_eq!(server.get(whoop).0, 200);
    let fresh = key_link(&server, &phone, true);
    let fresh = fresh.strip_prefix(&server.url).unwrap();
    assert!(!server.get(fresh).1.contains("class=\"key\""), "a fresh start asks whose it is first");
    let start =
        |key: &str| server.form(fresh, &[("step", "start"), ("password", key)]).body_mut().read_to_string().unwrap();
    for not_theirs in [new.as_str(), "", "guess"] {
        assert!(!start(not_theirs).contains("class=\"key\""), "a phone's new key can't lock its person out");
    }
    assert!(start(&old).contains("class=\"key\""));

    let id = register(&server, RETURN);
    let answer = |body: String| {
        let request = server.agent.post(format!("{}/oauth/authorize", server.url));
        let mut r = request.content_type("application/x-www-form-urlencoded").send(body).unwrap();
        (r.status().as_u16(), r.body_mut().read_to_string().unwrap())
    };
    let replaced = |choice: &str| {
        let (status, page) = answer(approval(&id, "guest", &old));
        assert!(status == 200 && page.contains("Did you make a new sign-in key?") && !page.contains(&old), "{page}");
        let made = between(&page, "name=\"made\" value=\"", "\"");
        answer(format!("{}&made={made}&replaced={choice}", approval(&id, "", "")))
    };
    assert_eq!(answer(format!("{}&made=chosen&replaced=not_me", approval(&id, "guest", &old))).0, 400);
    assert_eq!(replaced("me").0, 303);
    assert!(works(&thief));
    assert_eq!(replaced("not_me").0, 303);
    assert!(!works(&thief) && !works(&phone) && !works(&reader), "everything signed in ends");
    assert_eq!((server.get(whoop).0, server.get(fresh).0), (404, 404), "so do the links they made");
    assert_eq!(answer(approval(&id, "guest", &new)).0, 401);
    assert_eq!(answer(approval(&id, "guest", &old)).0, 303);
}

#[test]
fn a_fresh_start_locks_everyone_out_and_keeps_the_logbook() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    let lost = sign_in(&server, "guest", "sync");
    let mut mine = phone(&home, "phone");
    settle(&server, token(&lost), &mut mine);
    (0..3).for_each(|reps| effort(&mut mine, reps));
    settle(&server, token(&lost), &mut mine);
    let (before, old) = (logbook(&home, "guest"), server.key("guest"));
    let id = register(&server, RETURN);
    let attempt = |key: &str| {
        let request = server.agent.post(format!("{}/oauth/authorize", server.url));
        let body = approval(&id, "guest", key);
        request.content_type("application/x-www-form-urlencoded").send(body).unwrap().status().as_u16()
    };

    let link = key_link(&server, &lost, true);
    let until = Instant::now() + Duration::from_secs(30);
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| {
                while attempt(&old) == 303 {
                    assert!(until > Instant::now(), "the old key still signs in");
                }
            });
        }
        open_link(&server, "guest", &link);
    });
    assert_eq!(home.ok(&["--profile", "guest", "app", "list"]), json!({"apps": []}), "sign-ins under way included");
    assert_eq!(server.post("/api/status", Some(token(&lost)), &json!({})).0, 401);
    assert!(!before.exists() && logbook(&home, "guest") != before);
    assert_eq!(ids(&kept(&home, &server)), ids(&mine));
}

#[test]
fn a_removed_phone_s_link_to_a_new_key_is_dead() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    let lost = sign_in(&server, "guest", "sync");
    let link = key_link(&server, &lost, false);
    let path = link.strip_prefix(&server.url).unwrap();
    assert_eq!(server.get(path).0, 200);
    home.ok(&["--profile", "guest", "app", "remove", &app_id(&home, "guest")]);
    assert_eq!(server.get(path).0, 404);
}

#[test]
fn a_phone_starts_the_server_s_copy_over_from_its_own() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    let (app, coach) = (sign_in(&server, "guest", "sync"), sign_in(&server, "guest", "read"));
    let (mut mine, mut other) = (phone(&home, "phone"), phone(&home, "other"));
    settle(&server, token(&app), &mut mine);
    (0..700).for_each(|reps| effort(&mut mine, reps));
    sample(&mut mine, "a1", 80.5);
    settle(&server, token(&app), &mut mine);
    settle(&server, token(&app), &mut other);
    let writer = sign_in(&server, "guest", "read write");
    let gym = json!({"kind": "location", "id": "example_gym", "payload": {"name": "Example gym"}});
    assert_eq!(server.post("/api/log", Some(token(&writer)), &gym).0, 200);
    let (status, behind) = server.post("/account/logbook", Some(token(&app)), &start_over(&mine, None).unwrap());
    assert!(status == 200 && behind["started_over"] == false, "{status} {behind}");
    settle(&server, token(&app), &mut mine);

    let before = logbook(&home, "guest");
    for wrong in [json!({}), json!({"store_id": "../guest", "store_key": "x"}), json!([])] {
        assert_eq!(server.post("/account/logbook", Some(token(&app)), &wrong).0, 400, "{wrong}");
        assert_eq!(logbook(&home, "guest"), before);
    }
    std::fs::write(&before, [7u8; 4096]).unwrap();
    assert_eq!(server.post("/api/status", Some(token(&coach)), &json!({})).0, 500, "the server's copy broke");
    let (status, answer) = server.post("/account/logbook", Some(token(&app)), &start_over(&mine, None).unwrap());
    assert_eq!((status, answer), (200, json!({"started_over": true})));
    assert!(!before.exists());
    effort(&mut mine, 1);
    settle(&server, token(&app), &mut mine);
    settle(&server, token(&app), &mut other);
    assert_eq!(server.post("/api/status", Some(token(&coach)), &json!({})).0, 200, "apps stay signed in");
    let kept = kept(&home, &server);
    assert_eq!(ids(&mine).len(), 702 + 1);
    for phone in [&mine, &other] {
        assert_eq!((ids(phone), records(phone)), (ids(&kept), records(&kept)));
    }
}

#[test]
fn a_phone_that_never_took_an_erase_puts_back_what_it_erased() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    let (app, thief) = (sign_in(&server, "guest", "sync"), sign_in(&server, "guest", "sync"));
    let (mut mine, mut theirs) = (phone(&home, "phone"), phone(&home, "theirs"));
    settle(&server, token(&app), &mut mine);
    (0..3).for_each(|reps| effort(&mut mine, reps));
    settle(&server, token(&app), &mut mine);
    settle(&server, token(&thief), &mut theirs);
    let kept_here = (ids(&mine), records(&mine));
    let mut erase = |n: usize| {
        for (effort, _) in theirs.records("effort").unwrap().into_iter().take(n) {
            run(&mut theirs, "erase", json!({"kind": "effort", "id": effort.id}));
        }
        settle(&server, token(&thief), &mut theirs);
    };
    let from_mine = |leaving: Option<&Value>| {
        let (status, answer) = server.post("/account/logbook", Some(token(&app)), &start_over(&mine, leaving).unwrap());
        assert_eq!(status, 200, "{answer}");
        answer
    };
    erase(1);
    let first = from_mine(None);
    assert_eq!(first["started_over"], false);
    erase(2);
    let since = from_mine(Some(&first["head"]));
    assert_eq!(since["started_over"], false, "only what its person was told of is left");
    assert_ne!(since["head"], first["head"]);
    assert_eq!(from_mine(Some(&since["head"])), json!({"started_over": true}));
    settle(&server, token(&app), &mut mine);
    let kept = kept(&home, &server);
    assert_eq!((ids(&kept), records(&kept)), kept_here);
    assert!(kept.erased().unwrap().is_empty());
}

#[test]
fn a_logbook_that_was_there_before_its_account_is_locked_when_its_person_joins() {
    let home = Home::new();
    let server = Server::start(&home);
    let squat = r#"{"activity_id": "barbell_back_squat", "metrics": {"reps": {"value": 5}}}"#;
    connect_whoop(&home, "guest");
    home.ok(&["--profile", "guest", "log", "effort", squat]);
    let before = home.ok(&["--profile", "guest", "list", "event"]);
    let folder = home.0.join("profiles/guest");
    let theirs = format!("/key/{}/username", code(&invite(&home)));
    assert_eq!(server.post(&theirs, None, &json!({"username": "guest"})).1["free"], false, "a stranger doesn't get it");
    let link = home.ok(&["--profile", "guest", "account", "invite"])["link"].as_str().unwrap().to_string();
    let own = format!("/key/{}/username", code(&link));
    assert_eq!(server.post(&own, None, &json!({"username": "robin"})).0, 409);
    open_link(&server, "guest", &link);
    assert_eq!(logbook(&home, "guest").parent().unwrap(), folder);
    assert!(!folder.join("byobot.db").exists(), "nothing readable stays behind");
    assert!(!folder.join("credentials/whoop.json").exists());
    let app = sign_in(&server, "guest", "sync");
    assert_eq!(server.post("/api/list", Some(token(&app)), &json!({"kind": "event"})).1, before);
    assert_eq!(server.read("/account", token(&app)).1["whoop"], "connected");
    for refused in [&["list", "event"][..], &["init"], &["export", "copy.jsonl"], &["log", "effort", squat]] {
        let e = home.err(&[&["--profile", "guest"], refused].concat());
        assert!(e["message"].as_str().unwrap().contains("locked"), "{refused:?}: {e}");
    }
    assert!(!folder.join("byobot.db").exists());
}

/// Every file under `dir`.
fn files(dir: &Path) -> Vec<PathBuf> {
    let entries = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path());
    entries.flat_map(|p| if p.is_dir() { files(&p) } else { vec![p] }).collect()
}

#[test]
fn nothing_a_server_s_owner_reads_on_its_disk_shows_a_logbook_or_opens_one() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    let app = sign_in(&server, "guest", "read write");
    const NOTE: &str = "Only guest knows this";
    let gym = json!({"kind": "location", "id": "example_gym", "payload": {"name": NOTE}});
    assert_eq!(server.post("/api/log", Some(token(&app)), &gym).0, 200);
    let sql = "SELECT name FROM locations";
    assert!(server.post("/api/query", Some(token(&app)), &json!({"sql": sql})).1.to_string().contains(NOTE));
    let copy = Home::new();
    home.ok(&["backup", copy.0.to_str().unwrap()]);
    let secrets = [NOTE, "example_gym", &server.key("guest"), token(&app), app["refresh_token"].as_str().unwrap()];
    let looked = [files(&home.0), files(&copy.0)].concat();
    assert!(looked.len() > 5, "{looked:?}");
    for file in looked {
        let bytes = std::fs::read(&file).unwrap();
        for secret in secrets {
            let found = bytes.windows(secret.len()).any(|w| w.eq_ignore_ascii_case(secret.as_bytes()));
            assert!(!found, "a secret is in {}", file.display());
        }
    }
    let e = table::open(logbook(&home, "guest")).err().expect("no key, no logbook");
    assert!(!e.to_string().contains(NOTE), "{e}");
}

#[test]
fn one_server_serves_a_home_at_a_time() {
    let home = Home::new();
    let server = Server::start(&home);
    let mut second = home
        .command()
        .args(["host", "--url", &server.url, "--listen", "127.0.0.1:0"])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let started = Instant::now();
    let status = loop {
        if let Some(status) = second.try_wait().unwrap() {
            break status;
        }
        if started.elapsed() > Duration::from_secs(10) {
            second.kill().unwrap();
            panic!("a second server started on the same home");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let mut said = String::new();
    second.stderr.take().unwrap().read_to_string(&mut said).unwrap();
    assert!(!status.success() && said.contains("another byobot host"), "{said}");
    assert_eq!(server.get("/").0, 200, "the first keeps serving");
}

#[test]
fn a_backup_taken_while_serving_is_a_home_that_serves_again() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    let token = sign_in(&server, "guest", "read write");
    let logged = json!({"kind": "location", "id": "home", "payload": {"name": "Home"}});
    assert_eq!(server.post("/api/log", Some(self::token(&token)), &logged).0, 200);

    let credentials = home.0.join("profiles/guest/credentials");
    std::fs::create_dir_all(&credentials).unwrap();
    std::fs::write(credentials.join("whoop.sealed"), "{}").unwrap();
    let copy = Home::new();
    let path = copy.0.to_str().unwrap();
    let out = home.ok(&["backup", path]);
    let locked = logbook(&home, "guest");
    assert_eq!(out["copied"], json!(["host.db", locked.strip_prefix(&home.0).unwrap()]));
    assert!(!std::path::Path::new(&format!("{path}.partial")).exists());
    assert!(!copy.0.join("profiles/guest/credentials").exists(), "sign-ins to services stay behind");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&copy.0).unwrap().permissions().mode() & 0o777, 0o700);
    }
    assert_eq!((home.err(&["backup", path])["error"].clone(), out["skipped"].clone()), (json!("conflict"), json!([])));

    account(&home, &server, "guest_2");
    let slow = || while server.post("/api/query", Some(self::token(&token)), &json!({"sql": ENDLESS})).0 == 400 {};
    std::thread::scope(|s| {
        (0..2).for_each(|_| drop(s.spawn(slow)));
        std::thread::sleep(Duration::from_millis(500));
        std::fs::remove_file(logbook(&home, "guest_2")).unwrap();
        let second = Home::new();
        let out = home.ok(&["backup", second.0.to_str().unwrap()]);
        assert_eq!(out["copied"].as_array().unwrap().len(), 2, "one account's slow queries hold up nobody's: {out}");
        assert!(out["skipped"][0].as_str().unwrap().contains("guest_2"), "{out}");
        home.ok(&["--profile", "guest", "app", "remove", &app_id(&home, "guest")]);
    });
    let keys = server.keys.lock().unwrap().clone();
    drop(server);

    let restored = Server::start(&copy);
    assert_eq!(restored.post("/api/status", Some(self::token(&token)), &json!({})).0, 401, "a backup signs nobody in");
    *restored.keys.lock().unwrap() = keys;
    let again = sign_in(&restored, "guest", "read");
    let listed = restored.post("/api/list", Some(self::token(&again)), &json!({"kind": "location"})).1;
    assert_eq!(listed["items"][0]["name"], "Home");
}

#[test]
fn the_server_describes_itself_to_apps() {
    let home = Home::new();
    let server = Server::start(&home);
    let (status, text) = server.get("/.well-known/oauth-protected-resource/mcp");
    assert_eq!(status, 200);
    let resource: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(resource["resource"], format!("{}/mcp", server.url));
    assert_eq!(resource["scopes_supported"], json!(["read", "write"]), "sync is only for the byobot app");
    let metadata: Value = serde_json::from_str(&server.get("/.well-known/oauth-authorization-server").1).unwrap();
    assert_eq!(metadata["code_challenge_methods_supported"], json!(["S256"]));
    assert_eq!(metadata["scopes_supported"], json!(["read", "write"]));
    let api: Value = serde_json::from_str(&server.get("/api/openapi.json").1).unwrap();
    assert!(api["paths"]["/api/log"]["post"]["requestBody"].is_object());
    let e = home.err(&["--profile", "nobody", "account", "invite"]);
    assert!(e["message"].as_str().unwrap().contains("leave out --profile"), "{e}");
}

#[cfg(target_os = "linux")]
#[test]
fn a_flood_behind_a_slow_query_is_turned_away_and_an_ordinary_crowd_isnt() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    account(&home, &server, "guest_2");
    let (reader, syncer) = (sign_in(&server, "guest", "read"), sign_in(&server, "guest", "sync"));
    let other = sign_in(&server, "guest_2", "read");
    let slow = || server.post("/api/query", Some(token(&reader)), &json!({"sql": ENDLESS})).0;
    let slowly = || std::thread::sleep(Duration::from_millis(500));
    let padded = json!({"pad": vec![1; 1 << 20]});
    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "status", "arguments": padded}});
    let sent = [("/api/status", padded.to_string()), ("/mcp", call.to_string())].map(|(path, body)| {
        format!(
            "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\n\
             Accept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            token(&reader),
            body.len()
        )
    });
    std::thread::scope(|s| {
        s.spawn(slow);
        slowly();
        let flood: Vec<_> = (0..40)
            .map(|n| {
                let (address, sent) = (server.url.trim_start_matches("http://"), &sent[n % 2]);
                s.spawn(move || {
                    let mut stream = TcpStream::connect(address).unwrap();
                    let taken = stream.write_all(sent.as_bytes()).is_ok();
                    let mut status = [0; 12];
                    taken && stream.read_exact(&mut status).is_ok() && status != *b"HTTP/1.1 503"
                })
            })
            .collect();
        std::thread::sleep(Duration::from_secs(5));
        assert_eq!(server.post("/api/status", Some(token(&other)), &json!({})).0, 200, "other accounts aren't held up");
        let taken = flood.into_iter().map(|f| f.join().unwrap()).filter(|taken| *taken).count();
        let most = server.proc("VmHWM:");
        assert!((1..4).contains(&taken) && most < 900 << 10, "{taken} of 40 taken, {most} kB held at most");
    });

    let mut phone = phone(&home, "phone");
    settle(&server, token(&syncer), &mut phone);
    std::thread::scope(|s| {
        s.spawn(slow);
        slowly();
        let calls: Vec<_> =
            (0..30).map(|_| s.spawn(|| server.post("/api/status", Some(token(&reader)), &json!({})))).collect();
        for n in 0..3 {
            effort(&mut phone, n);
            settle(&server, token(&syncer), &mut phone);
        }
        for call in calls {
            assert_eq!(call.join().unwrap().0, 200);
        }
    });
}

#[cfg(target_os = "linux")]
#[test]
fn the_log_shows_wrong_keys_and_new_approvals() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    let id = register(&server, RETURN);
    for (name, key) in [("guest", "not-the-key"), ("typed_in_the_wrong_box", "guest")] {
        let request = server.agent.post(format!("{}/oauth/authorize", server.url));
        let body = approval(&id, name, key);
        assert_eq!(request.content_type("application/x-www-form-urlencoded").send(body).unwrap().status(), 401);
    }
    let app = sign_in(&server, "guest", "read write");
    let log = std::fs::read_to_string(home.0.join("host.log")).unwrap();
    let line = |what: &str| log.lines().find(|l| l.contains(what)).unwrap_or_else(|| panic!("no {what}: {log}"));
    assert!(line("wrong sign-in key").contains("account=guest app=\"Example coach\""), "{log}");
    assert!(line("approved an app").contains("account=guest app=\"Example coach\" access=\"write\""), "{log}");
    for secret in ["not-the-key", "typed_in_the_wrong_box", &server.key("guest"), token(&app), "example-state"] {
        assert!(!log.contains(secret), "{log}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn answers_nobody_reads_dont_pile_up() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    account(&home, &server, "guest_2");
    let (reader, writer) = (sign_in(&server, "guest", "read"), sign_in(&server, "guest", "read write"));
    let other = sign_in(&server, "guest_2", "read");
    let sql = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 8) \
               SELECT printf('%.*c', 990000, 'x') AS x FROM n";
    let query = json!({"sql": sql});
    let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "query", "arguments": query}});
    let unread: Vec<_> = (0..40)
        .map(|n| {
            let (path, body) = if n % 2 == 0 { ("/api/query", &query) } else { ("/mcp", &call) };
            let body = body.to_string();
            let sent = format!(
                "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\n\
                 Accept: application/json, text/event-stream\r\nContent-Length: {}\r\n\r\n{body}",
                token(&reader),
                body.len()
            );
            let mut stream = TcpStream::connect(server.url.trim_start_matches("http://")).unwrap();
            stream.write_all(sent.as_bytes()).unwrap();
            stream
        })
        .collect();
    let started = Instant::now();
    while server.post("/api/query", Some(token(&reader)), &query).1["error"] != "busy" {
        assert!(started.elapsed() < Duration::from_secs(20), "unread answers don't count");
    }
    assert_eq!(server.post("/api/query", Some(token(&other)), &query).0, 200, "other accounts aren't held up");
    let effort = json!({"kind": "effort", "payload": {"activity_id": "barbell_back_squat",
        "time": {"start": "2026-03-01T10:00:00-05:00"}, "metrics": {"reps": {"value": 5}}}});
    let (status, answer) = server.post("/api/log", Some(token(&writer)), &effort);
    assert_eq!(status, 200, "a change is still answered: {answer}");
    let most = server.proc("VmHWM:");
    assert!(most < 400 << 10, "{most} kB held at most");
    drop(unread);
    while server.post("/api/query", Some(token(&reader)), &query).0 != 200 {
        assert!(started.elapsed() < Duration::from_secs(40), "the room comes back");
    }
}

#[test]
fn the_log_says_what_failed_where_in_plain_text() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    let token = sign_in(&server, "guest", "read");
    std::fs::write(logbook(&home, "guest"), [7u8; 4096]).unwrap();
    let (status, answer) = server.post("/api/status", Some(self::token(&token)), &json!({}));
    assert_eq!(status, 500, "{answer}");
    let log = std::fs::read_to_string(home.0.join("host.log")).unwrap();
    let line = log.lines().find(|l| l.contains("is damaged")).expect("the fault is logged");
    assert!(!line.contains('\u{1b}'), "{line}");
    assert!(line.contains("account=guest") && line.contains("path=/api/status"), "{line}");
    assert!(!log.contains(self::token(&token)));
}

fn sample(store: &mut Store, id: &str, kg: f64) {
    let sample = json!({"source": "apple_health", "source_id": id, "type": "HKQuantityTypeIdentifierBodyMass",
        "start": "2026-03-01T07:00:00Z", "end": "2026-03-01T07:00:00Z", "value": kg, "unit": "kg",
        "raw": {"modified_at": "2026-03-01T08:00:00Z"}});
    ingest_samples(store, &[sample], &[]).unwrap();
}

/// Guest's whole logbook as the server keeps it, brought by another phone.
fn kept(home: &Home, server: &Server) -> Store {
    let mut copy = phone(home, "kept");
    settle(server, token(&sign_in(server, "guest", "sync")), &mut copy);
    copy
}

/// Each live record's current version and whether it's in conflict, and the erased records.
fn records(store: &Store) -> Value {
    let live = store.records("").unwrap().into_iter().map(|(r, _)| json!([r.kind, r.id, r.current, r.conflict]));
    json!({"live": live.collect::<Vec<_>>(), "erased": store.erased().unwrap()})
}

/// Sync as the app does, until neither side has anything the other lacks.
fn settle(server: &Server, token: &str, phone: &mut Store) {
    let mut started_over = false;
    for _ in 0..20 {
        let answer = server.post("/sync", Some(token), &request(phone, BATCH).unwrap()).1;
        match apply(phone, &answer).unwrap() {
            Applied::Synced { more: false } => return,
            Applied::Synced { more: true } => {}
            Applied::Reset if !started_over => started_over = true,
            again => panic!("{again:?} twice"),
        }
    }
    panic!("sync didn't settle");
}

#[test]
fn two_phones_and_an_imported_logbook_end_up_with_every_event() {
    let home = Home::new();
    let server = Server::start(&home);
    home.ok(&["--profile", "guest", "init"]);
    home.ok(&["--profile", "guest", "log", "location", "--id", "example_gym", r#"{"name": "Example gym"}"#]);
    let other = Home::new();
    let squat = r#"{"activity_id": "barbell_back_squat", "metrics": {"reps": {"value": 5}}}"#;
    other.ok(&["log", "effort", squat]);
    let file = other.0.join("other.jsonl");
    other.ok(&["export", file.to_str().unwrap()]);
    let import = ["--profile", "guest", "import", "logbook", file.to_str().unwrap()];
    assert_eq!(home.ok(&import)["events"], json!({"accepted": 1}));
    account(&home, &server, "guest");

    let (mut a, mut b) = (phone(&home, "a"), phone(&home, "b"));
    let (ta, tb) = (sign_in(&server, "guest", "sync"), sign_in(&server, "guest", "sync"));
    let (ta, tb) = (token(&ta), token(&tb));
    settle(&server, ta, &mut a);
    settle(&server, tb, &mut b);
    effort(&mut a, 1);
    sample(&mut a, "a1", 80.5);
    effort(&mut b, 2);
    sample(&mut b, "b1", 81.0);
    sample(&mut b, "a1", 81.5);
    settle(&server, ta, &mut a);
    settle(&server, tb, &mut b);
    settle(&server, ta, &mut a);
    assert_eq!(a.store_id(), b.store_id());

    let late = server.post("/sync", Some(tb), &request(&b, BATCH).unwrap()).1;
    effort(&mut b, 3);
    let gone = a.records("effort").unwrap()[0].0.id.clone();
    run(&mut a, "erase", json!({"kind": "effort", "id": gone.clone()}));
    settle(&server, ta, &mut a);
    settle(&server, tb, &mut b);
    apply(&mut b, &late).unwrap();
    settle(&server, tb, &mut b);
    settle(&server, ta, &mut a);

    let kept = kept(&home, &server);
    assert_eq!(ids(&kept).len(), 9, "the server's 2 events, a's 2, b's 3, b's later effort and a's erase");
    for phone in [&a, &b] {
        assert_eq!(ids(phone), ids(&kept));
        assert_eq!(records(phone), records(&kept));
    }
    assert_eq!(kept.erased().unwrap(), [("effort".to_string(), gone)]);
}

#[test]
fn a_server_stopped_mid_sync_loses_and_doubles_nothing() {
    let home = Home::new();
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let mut server = Server::at(&home, port);
    home.ok(&["--profile", "guest", "init"]);
    home.ok(&["--profile", "guest", "log", "location", "--id", "example_gym", r#"{"name": "Example gym"}"#]);
    account(&home, &server, "guest");
    let keys = server.keys.lock().unwrap().clone();
    let app = sign_in(&server, "guest", "sync");
    let mut phone = phone(&home, "phone");
    settle(&server, token(&app), &mut phone);
    for reps in 0..1200 {
        effort(&mut phone, reps);
    }
    sample(&mut phone, "a1", 80.5);
    for after in [0, 20, 100, 200, 400, 600, 900] {
        let sent = request(&phone, BATCH).unwrap();
        let (agent, url, token) = (server.agent.clone(), format!("{}/sync", server.url), token(&app).to_string());
        let call = std::thread::spawn(move || {
            let mut r = agent.post(url).header("Authorization", &format!("Bearer {token}")).send_json(&sent).ok()?;
            serde_json::from_str::<Value>(&r.body_mut().read_to_string().ok()?).ok()
        });
        std::thread::sleep(Duration::from_millis(after));
        drop(server);
        if let Some(answer) = call.join().unwrap() {
            apply(&mut phone, &answer).unwrap();
        }
        server = Server::at(&home, port);
    }
    settle(&server, token(&app), &mut phone);
    *server.keys.lock().unwrap() = keys;
    let kept = kept(&home, &server);
    assert_eq!(ids(&kept).len(), 1202);
    assert_eq!(ids(&kept), ids(&phone));
    assert_eq!(records(&kept), records(&phone));
}

#[test]
fn big_events_sync_in_exchanges_the_server_takes() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    let app = sign_in(&server, "guest", "sync");
    let mut mine = phone(&home, "phone");
    settle(&server, token(&app), &mut mine);
    let text = "💪".repeat(3999);
    let plan = json!({"name": "Example plan", "goal": text, "notes": text});
    for _ in 0..6 {
        let payload: Vec<Value> = (0..50).map(|_| json!({"kind": "plan", "payload": plan})).collect();
        run(&mut mine, "log", json!({"kind": "batch", "payload": payload}));
    }
    settle(&server, token(&app), &mut mine);
    let mut other = phone(&home, "other");
    settle(&server, token(&app), &mut other);
    assert_eq!(ids(&other).len(), 300);
    assert_eq!(ids(&other), ids(&mine));
}

#[test]
fn only_the_admin_s_phone_invites_people_and_sees_and_cancels_their_invites() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    account(&home, &server, "guest_2");
    let phone = sign_in(&server, "guest", "read write sync");
    let assistant = sign_in(&server, "guest", "read write");
    let other_phone = sign_in(&server, "guest_2", "read write sync");
    let invite = |app: &Value| server.post("/account/invite", Some(token(app)), &json!({}));
    let shown = |app: &Value| server.read("/account/invites", token(app));
    let cancel =
        |app: &Value, id: &Value| server.post("/account/invites/cancel", Some(token(app)), &json!({"id": id})).0;

    assert_eq!(invite(&phone).0, 403, "no admin yet");
    assert_eq!(home.ok(&["--profile", "guest", "account", "admin"]), json!({"admin": "guest"}));
    assert_eq!(
        server.read("/account", token(&phone)),
        (
            200,
            json!({"account": "guest", "admin": true, "server_name": null,
                "email": {"asked": false, "address": null, "confirmed": false}, "whoop": "not_connected",
                "sign_in_key_replaced_at": null})
        )
    );
    assert_eq!(server.read("/account", token(&other_phone)).1["admin"], false);

    let (status, invited) = invite(&phone);
    assert_eq!(status, 200, "{invited}");
    for app in [&assistant, &other_phone] {
        assert_eq!(
            (invite(app).0, shown(app).0, cancel(app, &invited["id"])),
            (403, 403, 403),
            "only the admin's phone"
        );
    }
    let from_before = server.post("/account/invite", Some(token(&phone)), &json!({"account": "robin"})).1;
    assert!(from_before["link"].is_string(), "an app from before usernames were picked still gets its link");
    let open = shown(&phone).1["open"].clone();
    assert_eq!((open[0]["id"].clone(), open[1]["id"].clone()), (from_before["id"].clone(), invited["id"].clone()));
    assert!(!open.to_string().contains(code(invited["link"].as_str().unwrap())), "the link is shown once");
    assert_eq!((cancel(&phone, &from_before["id"]), cancel(&phone, &from_before["id"])), (200, 404));
    assert_eq!(server.get(from_before["link"].as_str().unwrap().strip_prefix(&server.url).unwrap()).0, 404);
    assert_eq!((cancel(&phone, &json!(7)), cancel(&phone, &json!("zz"))), (404, 404));

    open_link(&server, "guest_3", invited["link"].as_str().unwrap());
    let now = shown(&phone).1;
    assert_eq!((now["open"].clone(), now["joined"][0]["username"].clone()), (json!([]), json!("guest_3")));
    let signed_in = sign_in(&server, "guest_3", "read");
    assert_eq!(server.post("/api/status", Some(token(&signed_in)), &json!({})).0, 200);
}

#[test]
fn only_the_admin_s_phone_names_the_server_and_everyone_signed_in_sees_it() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    account(&home, &server, "guest_2");
    home.ok(&["--profile", "guest", "account", "admin"]);
    let [reader, writer, phone] = ["read", "read write", "sync"].map(|scope| sign_in(&server, "guest", scope));
    let other_phone = sign_in(&server, "guest_2", "sync");
    let rename = |app: Option<&str>, body: Value| server.post("/server/name", app, &body);
    let shown = |app: &Value| server.read("/account", token(app)).1["server_name"].clone();

    assert_eq!(rename(None, json!({"name": "Taken"})).0, 401);
    for app in [&reader, &writer, &other_phone] {
        assert_eq!(rename(Some(token(app)), json!({"name": "Taken"})).0, 403, "only the admin, from the byobot app");
    }
    assert_eq!(home.ok(&["server", "name", "Example home"]), json!({"server_name": "Example home"}));
    assert_eq!((shown(&phone), shown(&other_phone)), (json!("Example home"), json!("Example home")));

    for body in [json!({}), json!([]), json!({"name": 7}), json!({"name": null}), json!({"name": "é".repeat(41)})] {
        let (status, answer) = rename(Some(token(&phone)), body.clone());
        assert_eq!((status, answer["error"].as_str()), (400, Some("invalid")), "{body}");
    }
    assert_eq!(shown(&phone), "Example home", "a refused name changes nothing");
    assert_eq!(home.err(&["server", "name", &"a".repeat(41)])["error"], "invalid");
    assert_eq!(rename(Some(token(&phone)), json!({"name": "é".repeat(40)})).0, 200);
    let plain = rename(Some(token(&phone)), json!({"name": "  Example\u{202e}\n<b>gym</b> "}));
    assert_eq!(plain, (200, json!({"server_name": "Example <b>gym</b>"})));

    let answers: Vec<u16> = std::thread::scope(|s| {
        let name = |i: usize| rename(Some(token(&phone)), json!({"name": format!("Example {i}")})).0;
        let asks: Vec<_> = (0..30).map(|i| s.spawn(move || name(i))).collect();
        asks.into_iter().map(|a| a.join().unwrap()).collect()
    });
    assert!(answers.iter().all(|s| *s == 200), "{answers:?}");
    assert!(shown(&other_phone).as_str().unwrap().starts_with("Example "));

    let strangers = ["/", "/.well-known/oauth-protected-resource", "/.well-known/oauth-authorization-server"];
    assert!(strangers.iter().all(|path| !server.get(path).1.contains("Example ")), "strangers don't see the name");
    assert_eq!(home.ok(&["server", "name", ""]), json!({"server_name": null}));
    assert_eq!(shown(&other_phone), Value::Null);
}

#[test]
fn a_whoop_link_is_for_its_own_account_and_only_apps_that_make_changes() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    let reader = sign_in(&server, "guest", "read");
    let writer = sign_in(&server, "guest", "read write");
    assert_eq!(server.post("/api/connect_whoop", Some(token(&reader)), &json!({})).0, 403);
    let (status, link) = server.post("/api/connect_whoop", Some(token(&writer)), &json!({}));
    assert_eq!(status, 200, "{link}");
    let path = link["link"].as_str().unwrap().strip_prefix(&server.url).unwrap();
    let (status, page) = server.get(path);
    assert_eq!(status, 200);
    assert!(page.contains("<strong>guest</strong>") && !page.contains("whoop.com"), "{page}");
    let pressed = server.browse("POST", path, &[("Sec-Fetch-Site", "same-origin")]);
    assert_eq!(pressed.status(), 303);
    let to = pressed.headers()["location"].to_str().unwrap();
    assert!(to.starts_with("https://api.prod.whoop.com/oauth/"), "{to}");
    assert!(to.contains("client_id=example-client") && !to.contains("example-secret"), "{to}");
    let called = server.mcp(token(&writer), "connect_whoop", json!({}));
    assert!(called["result"]["structuredContent"]["link"].as_str().unwrap().contains("/whoop/connect/"), "{called}");
    assert_eq!(server.get("/whoop/callback?code=stolen&state=guessed").0, 404);
    let (status, refused) = server.post("/api/connect_whoop", Some(token(&writer)), &json!({"account": "guest_2"}));
    let path = called["result"]["structuredContent"]["link"].as_str().unwrap().strip_prefix(&server.url).unwrap();
    assert_eq!(server.get(path).0, 200);
    let phone = sign_in(&server, "guest", "sync");
    open_link(&server, "guest", &key_link(&server, &phone, false));
    assert_eq!(server.get(path).0, 404, "a new key ends the links made before it");
    assert_eq!((status, refused["error"].as_str()), (400, Some("invalid")), "a link is only for its own account");
}

#[test]
fn whoop_s_answer_counts_only_in_the_browser_that_pressed_continue() {
    let home = Home::new();
    let server = Server::start(&home);
    let link = |name: &str| {
        account(&home, &server, name);
        let app = sign_in(&server, name, "read write");
        let link = server.post("/api/connect_whoop", Some(token(&app)), &json!({})).1["link"].clone();
        link.as_str().unwrap().strip_prefix(&server.url).unwrap().to_string()
    };
    let (guest, other) = (link("guest"), link("guest_2"));

    for site in [&[][..], &[("Sec-Fetch-Site", "cross-site")], &[("Sec-Fetch-Site", "same-site")]] {
        let mut refused = server.browse("POST", &guest, site);
        assert!(refused.status() == 403 && refused.headers().get("set-cookie").is_none(), "{site:?}");
        assert!(refused.body_mut().read_to_string().unwrap().contains("another browser"), "{site:?}");
    }
    let press = |path: &str| {
        let pressed = server.browse("POST", path, &[("Sec-Fetch-Site", "same-origin")]);
        assert_eq!(pressed.status(), 303);
        let cookie = pressed.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_string();
        let to = pressed.headers()["location"].to_str().unwrap().to_string();
        (to.split(['?', '&']).find_map(|p| p.strip_prefix("state=")).unwrap().to_string(), cookie)
    };
    let ((state, cookie), (_, other)) = (press(&guest), press(&other));
    let answer = |cookie: &[(&str, &str)]| {
        server.browse("GET", &format!("/whoop/callback?code=example&state={state}"), cookie).status().as_u16()
    };
    assert_eq!(answer(&[]), 404, "WHOOP's address, opened in another browser");
    assert_eq!(answer(&[("Cookie", &other)]), 404, "in a browser that pressed another person's link");
    assert_eq!(server.get(&guest).0, 200, "neither spent the link");
    assert_eq!(answer(&[("Cookie", &cookie)]), 502, "the right browser gets as far as WHOOP, unreachable here");
    assert_eq!(server.get(&guest).0, 404);
}

/// A signed-in WHOOP kept for `name`, as if they had connected it before they had an account.
fn connect_whoop(home: &Home, name: &str) {
    home.ok(&["--profile", name, "init"]);
    let folder = home.0.join(format!("profiles/{name}/credentials"));
    std::fs::create_dir_all(&folder).unwrap();
    let tokens = json!({"client_id": "example-client", "client_secret": "example-secret", "access_token": "a1",
        "refresh_token": "r1", "expires_at": 32_503_680_000_i64});
    std::fs::write(folder.join("whoop.json"), tokens.to_string()).unwrap();
}

#[test]
fn a_phone_lists_and_removes_only_its_own_accounts_apps() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    account(&home, &server, "guest_2");
    let [reader, writer, phone] = ["read", "read write", "sync"].map(|scope| sign_in(&server, "guest", scope));
    let other = sign_in(&server, "guest_2", "sync");
    let list = |app: &Value| server.read("/account/apps", token(app));
    let ids = |app: &Value| -> Vec<Value> {
        list(app).1["apps"].as_array().unwrap().iter().map(|a| a["id"].clone()).collect()
    };
    let remove = |app: &Value, id: &Value| server.post("/account/apps/remove", Some(token(app)), &json!({"id": id})).0;
    let known = ids(&phone);
    let lost = sign_in(&server, "guest", "sync");
    let lost_id = ids(&phone).into_iter().find(|id| !known.contains(id)).unwrap();
    let theirs = ids(&other).remove(0);

    let this = |app: &Value| -> Vec<Value> {
        let listed = list(app).1["apps"].as_array().unwrap().clone();
        listed.into_iter().filter(|a| a["this"] == true).map(|a| a["id"].clone()).collect()
    };
    assert_eq!(this(&lost), std::slice::from_ref(&lost_id), "a phone is told which one it is");
    assert!(this(&phone).len() == 1 && this(&phone) != this(&lost));

    let (status, mut listed) = list(&phone);
    assert_eq!(status, 200, "{listed}");
    for app in listed["apps"].as_array_mut().unwrap() {
        app.as_object_mut().unwrap().remove("this");
    }
    assert_eq!(listed, home.ok(&["--profile", "guest", "app", "list"]), "otherwise as the command shows them");
    assert_eq!(listed["apps"].as_array().unwrap().len(), 4);
    for app in [&reader, &writer] {
        assert_eq!((list(app).0, remove(app, &lost_id)), (403, 403), "only the byobot app");
    }
    assert_eq!(server.post("/account/apps/remove", None, &json!({"id": lost_id})).0, 401);
    let long = json!("a".repeat(100_000));
    for id in [&theirs, &long, &json!(""), &json!("%"), &json!("________"), &json!(null), &json!([lost_id])] {
        assert_eq!(remove(&phone, id), 404);
    }
    assert_eq!(server.post("/account/apps/remove", Some(token(&phone)), &json!([lost_id])).0, 404);
    assert_eq!((ids(&phone).len(), ids(&other)), (4, vec![theirs]), "none of those removed anything");

    let answers: Vec<u16> = std::thread::scope(|s| {
        let asks: Vec<_> = (0..8).map(|_| s.spawn(|| remove(&phone, &lost_id))).collect();
        asks.into_iter().map(|a| a.join().unwrap()).collect()
    });
    assert_eq!(answers.iter().filter(|s| **s == 200).count(), 1, "removed once: {answers:?}");
    assert_eq!(server.read("/account", token(&lost)).0, 401, "the lost phone is signed out");
    let (refresh, id) = (lost["refresh_token"].as_str().unwrap(), lost["client_id"].as_str().unwrap());
    let fields = [("grant_type", "refresh_token"), ("refresh_token", refresh), ("client_id", id)];
    assert_eq!(server.form("/oauth/token", &fields).status(), 400, "for good");
    assert_eq!(ids(&phone), known);
}

#[test]
fn a_whoop_is_disconnected_only_from_its_own_accounts_phone() {
    let home = Home::new();
    let server = Server::start(&home);
    for name in ["guest", "guest_2"] {
        connect_whoop(&home, name);
        account(&home, &server, name);
    }
    let [reader, writer, phone] = ["read", "read write", "sync"].map(|scope| sign_in(&server, "guest", scope));
    let other = sign_in(&server, "guest_2", "sync");
    let disconnect = |app: Option<&str>, body: Value| server.post("/account/whoop/disconnect", app, &body);
    let status = |app: &Value| server.read("/account", token(app)).1["whoop"].clone();

    assert_eq!(disconnect(None, json!({})).0, 401);
    for app in [&reader, &writer] {
        assert_eq!(disconnect(Some(token(app)), json!({})).0, 403, "only the byobot app");
    }
    assert_eq!((status(&phone), status(&other)), (json!("connected"), json!("connected")));
    let answers: Vec<_> = std::thread::scope(|s| {
        let asks: Vec<_> =
            (0..8).map(|_| s.spawn(|| disconnect(Some(token(&phone)), json!({"account": "guest_2"})))).collect();
        asks.into_iter().map(|a| a.join().unwrap()).collect()
    });
    assert!(answers.iter().all(|(status, _)| *status == 200), "{answers:?}");
    assert_eq!((status(&phone), status(&other)), (json!("not_connected"), json!("connected")));
    assert_eq!(server.post("/api/connect_whoop", Some(token(&writer)), &json!({})).0, 200, "then another connects");
}

#[test]
fn a_phone_deletes_only_its_own_account_and_all_of_it() {
    let home = Home::new();
    std::fs::create_dir_all(home.0.join("deleted/half_done")).unwrap();
    let server = Server::start(&home);
    for name in ["guest", "guest_2"] {
        connect_whoop(&home, name);
        home.ok(&["--profile", name, "log", "location", "--id", "home", r#"{"name": "Home gym"}"#]);
        account(&home, &server, name);
    }
    home.ok(&["--profile", "guest", "account", "admin"]);
    let [reader, writer, phone] = ["read", "read write", "sync"].map(|scope| sign_in(&server, "guest", scope));
    let other = sign_in(&server, "guest_2", "read write");
    let delete = |app: Option<&str>, body: Value| server.post("/account/delete", app, &body).0;
    let places = |app: &Value| {
        let (status, answer) = server.post("/api/list", Some(token(app)), &json!({"kind": "location"}));
        (status, answer["items"].as_array().map(Vec::len))
    };
    let profile = |name: &str| home.0.join("profiles").join(name);

    let named = json!({"account": "guest"});
    assert_eq!(delete(None, named.clone()), 401);
    for app in [&reader, &writer, &other] {
        assert_eq!(delete(Some(token(app)), named.clone()), 403, "only the byobot app");
    }
    for body in
        [json!({}), json!([]), json!({"account": "guest_2"}), json!({"account": null}), json!({"account": ["guest"]})]
    {
        assert_eq!(delete(Some(token(&phone)), body), 400);
    }
    assert_eq!((places(&writer), places(&other)), ((200, Some(1)), (200, Some(1))), "nothing went");

    let answers: Vec<u16> = std::thread::scope(|s| {
        let reads: Vec<_> = (0..4).map(|_| s.spawn(|| places(&writer))).collect();
        let asks: Vec<_> = (0..4).map(|_| s.spawn(|| delete(Some(token(&phone)), named.clone()))).collect();
        for read in reads {
            assert!([200, 401, 404].contains(&read.join().unwrap().0));
        }
        asks.into_iter().map(|a| a.join().unwrap()).collect()
    });
    assert!(answers.iter().all(|s| [200, 401].contains(s)) && answers.contains(&200), "{answers:?}");
    for app in [&reader, &writer, &phone] {
        assert_eq!(server.read("/account", token(app)).0, 401, "signed out everywhere");
    }
    let left = std::fs::read_dir(home.0.join("deleted")).unwrap().count();
    assert!(!profile("guest").exists() && left == 0, "no files are left");
    assert_eq!(places(&other), (200, Some(1)));
    assert_eq!(server.read("/account", token(&other)).1["whoop"], "connected");
    let listed = home.ok(&["account", "list"]);
    assert_eq!(listed["accounts"].as_array().unwrap().len(), 1, "{listed}");

    account(&home, &server, "guest");
    let next = sign_in(&server, "guest", "read write");
    assert_eq!(places(&next), (200, Some(0)), "a new account of the same name starts empty");
}

#[test]
fn invites_and_whoop_links_hold_up_to_hostile_and_many_requests() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    account(&home, &server, "guest_2");
    home.ok(&["--profile", "guest", "account", "admin"]);
    let phone = sign_in(&server, "guest", "read write sync");
    let link = invite(&home);
    let step = |step: &str, body: &Value| server.post(&format!("/key/{}/{step}", code(&link)), None, body);
    for name in [json!("a".repeat(41)), json!(7), json!(null), json!("../guest"), json!("gu est"), json!("")] {
        let (status, answer) = step("username", &json!({"username": name}));
        assert_eq!((status, answer["error"].as_str()), (400, Some("invalid")), "{name}");
    }
    let tried = (0..110).map(|n| step("username", &json!({"username": format!("sam_{n}")})).0).collect::<Vec<_>>();
    assert_eq!((tried[0], tried[109]), (200, 503), "an invite can't be used to list who's here");
    let links: Vec<String> = (0..20).map(|_| invite(&home)).collect();
    let got: usize = std::thread::scope(|s| {
        let pick = |link: &str| {
            server.post(&format!("/key/{}/username", code(link)), None, &json!({"username": "alex"})).1["free"] == true
        };
        let asks: Vec<_> = links.iter().map(|link| s.spawn(move || pick(link))).collect();
        asks.into_iter().filter(|_| true).map(|ask| usize::from(ask.join().unwrap())).sum()
    });
    assert_eq!(got, 1, "one of many at once gets a username");
    let long = "z".repeat(8_000);
    assert_eq!(server.get(&format!("/whoop/connect/{long}")).0, 404);
    assert_eq!(server.get(&format!("/whoop/callback?code={long}&state={long}")).0, 404);

    let other = sign_in(&server, "guest_2", "read write");
    let theirs = server.post("/api/connect_whoop", Some(token(&other)), &json!({})).1["link"].clone();
    let theirs = theirs.as_str().unwrap().strip_prefix(&server.url).unwrap();
    let links: Vec<String> = (0..4)
        .flat_map(|_| {
            std::thread::scope(|s| {
                let asks: Vec<_> = (0..30)
                    .map(|_| s.spawn(|| server.post("/api/connect_whoop", Some(token(&phone)), &json!({}))))
                    .collect();
                asks.into_iter()
                    .map(|ask| {
                        let (status, link) = ask.join().unwrap();
                        assert_eq!(status, 200, "{link}");
                        link["link"].as_str().unwrap().strip_prefix(&server.url).unwrap().to_string()
                    })
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    let open = links.iter().filter(|path| server.get(path).0 == 200).count();
    assert_eq!(open, 1, "an account has one link at a time");
    assert_eq!(server.get(theirs).0, 200, "and never pushes out another's");
    assert_eq!(server.post("/api/status", Some(token(&phone)), &json!({})).0, 200, "the server is well");
}

#[test]
fn a_new_account_s_address_is_kept_unconfirmed_and_joining_doesn_t_wait_for_the_mail() {
    let (home, postbox) = (Home::new(), Postbox::new());
    let server = Server::asking(&home, &postbox);
    let link = invite(&home);
    let path = link.strip_prefix(&server.url).unwrap();
    let send = |fields: &[(&str, &str)]| server.form(path, fields).body_mut().read_to_string().unwrap();
    assert!(send(&[("step", "username"), ("username", "sam")]).contains("name=\"email\""));
    let bad = send(&[("step", "email"), ("email", "nobody")]);
    assert!(bad.contains("isn&#39;t an email address") && !bad.contains("class=\"key\""), "{bad}");
    open_link(&server, "sam", &link);
    let (message, code) = postbox.next();
    assert!(message.contains("To: sam@example.com\n") && code.len() == 6, "{message}");
    assert!(postbox.empty());

    let phone = sign_in(&server, "sam", "sync");
    let asked = || server.read("/account", token(&phone)).1["email"].clone();
    let stands = |confirmed: bool| json!({"asked": true, "address": "sam@example.com", "confirmed": confirmed});
    assert_eq!(asked(), stands(false));
    let confirm = |code: &str| server.post("/account/email/confirm", Some(token(&phone)), &json!({"code": code})).0;
    assert_eq!(confirm(if code == "000000" { "000001" } else { "000000" }), 400);
    assert_eq!((confirm(&code), asked(), confirm(&code)), (200, stands(true), 400));
    for file in files(&home.0) {
        let bytes = std::fs::read(&file).unwrap();
        assert!(!bytes.windows(12).any(|w| w == b"@example.com"), "{}", file.display());
    }
}

#[test]
fn someone_joins_while_the_mail_service_is_down() {
    let (home, mut postbox) = (Home::new(), Postbox::new());
    postbox.at = "127.0.0.1:9".into();
    let server = Server::asking(&home, &postbox);
    account(&home, &server, "sam");
    let phone = sign_in(&server, "sam", "sync");
    let change = |to: &str| server.post("/account/email", Some(token(&phone)), &json!({"address": to})).0;
    assert_eq!(change("robin@example.com"), 502);
    let email = server.read("/account", token(&phone)).1["email"].clone();
    assert_eq!(email, json!({"asked": true, "address": "robin@example.com", "confirmed": false}), "but it's kept");
}

#[test]
fn the_app_joins_from_an_invite_without_a_browser() {
    let (home, postbox) = (Home::new(), Postbox::new());
    let server = Server::asking(&home, &postbox);
    account(&home, &server, "robin");
    home.ok(&["server", "name", "Example home"]);
    let path = format!("/key/{}", code(&invite(&home)));
    let stands = |username: Value| {
        json!({"gives": "first", "username": username, "fixed": false, "server_name": "Example home",
            "asks_email": true})
    };
    let shown = || serde_json::from_str::<Value>(&server.get(&path).1).unwrap();
    let send = |step: &str, body: Value| server.post(&format!("{path}/{step}"), None, &body);
    assert_eq!(shown(), stands(Value::Null));
    assert_eq!(send("new", json!({"email": "sam@example.com"})).0, 400, "no key before a username");
    let pick = |name: &str| send("username", json!({"username": name})).1;
    assert_eq!(pick("robin"), json!({"username": "robin", "free": false, "like": "robin_2"}));
    assert_eq!(pick("Sam"), json!({"username": "sam", "free": true, "like": null}));
    assert_eq!(shown(), stands("sam".into()));
    assert_eq!((send("new", json!({})).0, send("new", json!({"email": "sam"})).0), (400, 400), "nor an address");
    assert_eq!(send("start", json!({})).0, 404);

    let new = || send("new", json!({"email": "sam@example.com"})).1;
    let (first, second) = (new(), new());
    assert_ne!(first["sign_in_key"], second["sign_in_key"]);
    let finish = |key: &Value, made: &Value| send("finish", json!({"sign_in_key": key, "made": made})).0;
    assert_eq!(finish(&first["sign_in_key"], &second["made"]), 400, "another key's proof");
    assert_eq!(finish(&json!("chosen"), &json!("chosen")), 409);
    assert_eq!(home.ok(&["account", "list"])["accounts"].as_array().unwrap().len(), 1);
    assert_eq!(finish(&second["sign_in_key"], &second["made"]), 200);
    assert_eq!((finish(&second["sign_in_key"], &second["made"]), server.get(&path).0), (404, 404), "used once");
    server.keys.lock().unwrap().insert("sam".into(), second["sign_in_key"].as_str().unwrap().into());
    let phone = sign_in_natively(&server, "sam", &[]).1;
    assert_eq!(server.read("/account", token(&phone)).1["email"]["address"], "sam@example.com");
}

#[test]
fn an_invite_s_page_offers_the_app_and_a_preview_of_it_uses_nothing_up() {
    let home = Home::new();
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let app = [
        ("BYOBOT_APP_LINK", "https://testflight.apple.com/join/example"),
        ("BYOBOT_APP_ID", "ABCDE12345.com.example.byobot"),
    ];
    let server = Server::with(&home, port, &app);
    let association = "/.well-known/apple-app-site-association";
    let named: Value = serde_json::from_str(&server.get(association).1).unwrap();
    assert_eq!(named["webcredentials"]["apps"], json!(["ABCDE12345.com.example.byobot"]));
    assert_eq!(named["applinks"]["details"][0]["components"], json!([{"/": "/invite/*"}]));
    let link = invite(&home);
    let path = link.strip_prefix(&server.url).unwrap();
    let mut opened = server.browse("GET", path, &[]);
    let policy = opened.headers()["content-security-policy"].to_str().unwrap().to_string();
    let page = opened.body_mut().read_to_string().unwrap();
    assert!(page.contains("href=\"https://testflight.apple.com/join/example\"") && page.contains("Join the beta"));
    assert!(page.contains(&format!("data-invite=\"{link}\"")) && !page.contains("class=\"key\""), "{page}");
    let script = BASE64.encode(&Sha256::digest(between(&page, "<script>", "</script>").as_bytes()));
    assert!(policy.contains(&format!("script-src 'sha256-{script}'")), "{policy}");
    let opens = format!("io.github.byobot:/invite?link=http%3A%2F%2F127.0.0.1%3A{port}%2Finvite%2F{}\"", code(&link));
    assert!(page.contains(&opens), "{page}");
    assert!(page.contains(&format!("href=\"{path}?here\"")));

    let head = between(&page, "<head>", "</head>");
    assert!(
        head.contains("og:title\" content=\"You&#39;re invited to byobot\"") && !head.contains(code(&link)),
        "{head}"
    );
    let picture = between(head, "og:image\" content=\"", "\"").strip_prefix(&server.url).unwrap().to_string();
    let mut drawn = server.browse("GET", &picture, &[]);
    assert_eq!((drawn.status().as_u16(), &drawn.headers()["content-type"]), (200, &"image/png".parse().unwrap()));
    let drawn = HEXLOWER.encode(&Sha256::digest(drawn.body_mut().read_to_vec().unwrap()));
    let version = picture.split_once('?').unwrap().1;
    assert!(version.len() >= 8 && drawn.starts_with(version), "a new picture gets a new address: {picture}");
    assert!(!head.contains("og:site_name"));
    home.ok(&["server", "name", "Example <b>home</b>"]);
    let named = server.get(path).1;
    assert!(named.contains("og:site_name\" content=\"Example &lt;b&gt;home&lt;/b&gt;\""), "{named}");
    let gone = server.get(&format!("{path}x")).1;
    assert!(!gone.contains("og:") && !gone.contains("Example"), "only who holds an invite sees whose server it is");

    let here = server.browse("GET", &format!("{path}?here"), &[]);
    assert!(!here.headers()["content-security-policy"].to_str().unwrap().contains("script-src"));
    open_link(&server, "sam", &link);
    let phone = sign_in(&server, "sam", "sync");
    let again = key_link(&server, &phone, false);
    assert!(server.get(again.strip_prefix(&server.url).unwrap()).1.contains("Save your new sign-in key"));
    drop(server);

    let plain = Server::at(&home, port);
    assert_eq!(plain.get(association).0, 404);
    let link = invite(&home);
    let page = plain.get(link.strip_prefix(&plain.url).unwrap()).1;
    assert!(page.contains("class=\"get\" href=\"io.github.byobot:/invite?") && page.contains("Open byobot"), "{page}");
    drop(plain);
    for (name, wrong) in [("BYOBOT_APP_LINK", "https://example.com/app"), ("BYOBOT_APP_ID", "com.example.byobot")] {
        let mut elsewhere = home.command();
        elsewhere.args(["host", "--url", "http://127.0.0.1:1"]).env(name, wrong);
        let out = elsewhere.output().unwrap();
        assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains(name));
    }
}

/// The app's sign-in without a browser: the server's status, and its tokens or its refusal.
fn sign_in_natively(server: &Server, account: &str, more: &[(&str, &str)]) -> (u16, Value) {
    let (id, challenge, key) = (register(server, PHONE), challenge(), server.key(account));
    let mut fields = vec![
        ("client_id", id.as_str()),
        ("response_type", "code"),
        ("code_challenge", challenge.as_str()),
        ("code_challenge_method", "S256"),
        ("scope", "sync"),
        ("account", account),
        ("password", key.as_str()),
    ];
    for (name, value) in more {
        fields.retain(|(f, _)| f != name);
        fields.push((name, value));
    }
    let ask = |path: &str, fields: &[(&str, &str)]| {
        let mut r = server.form(path, fields);
        assert_eq!(r.headers()["cache-control"], "no-store");
        (r.status().as_u16(), serde_json::from_str::<Value>(&r.body_mut().read_to_string().unwrap()).unwrap())
    };
    let (status, answer) = ask("/oauth/challenge", &fields);
    let Some(code) = answer["authorization_code"].as_str() else { return (status, answer) };
    ask(
        "/oauth/token",
        &[("grant_type", "authorization_code"), ("code", code), ("code_verifier", VERIFIER), ("client_id", &id)],
    )
}

#[test]
fn only_the_byobot_app_signs_in_without_a_browser_and_a_replaced_key_is_asked_about() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    let metadata: Value = serde_json::from_str(&server.get("/.well-known/oauth-authorization-server").1).unwrap();
    assert_eq!(metadata["authorization_challenge_endpoint"], format!("{}/oauth/challenge", server.url));
    let refused = |more: &[(&str, &str)]| {
        let (status, answer) = sign_in_natively(&server, "guest", more);
        assert_eq!(status, 400, "{answer}");
        answer["error"].as_str().unwrap().to_string()
    };
    assert_eq!(refused(&[("scope", "read write")]), "redirect_to_web");
    let coach = register(&server, RETURN);
    assert_eq!(refused(&[("client_id", &coach)]), "invalid_scope");
    assert_eq!(refused(&[("client_id", "nobody")]), "invalid_client");
    assert_eq!(refused(&[("password", "guess")]), "access_denied");
    assert_eq!(refused(&[("account", "nobody")]), "access_denied");
    let (status, phone) = sign_in_natively(&server, "guest", &[]);
    assert_eq!((status, server.read("/account", token(&phone)).0), (200, 200));

    let old = server.key("guest");
    let path = |fresh| format!("/key/{}", key_link(&server, &phone, fresh).rsplit_once('/').unwrap().1);
    let give = |path: &str, current: &str| {
        let (status, new) = server.post(&format!("{path}/new"), None, &json!({"sign_in_key": current}));
        if status == 200 {
            assert_eq!(server.post(&format!("{path}/finish"), None, &new).0, 200);
        }
        (status, new["sign_in_key"].as_str().unwrap_or_default().to_string())
    };
    let again = path(false);
    assert_eq!(server.post(&format!("{again}/username"), None, &json!({"username": "robin"})).0, 404);
    let (status, new) = give(&again, "");
    assert_eq!(status, 200);
    assert_eq!(give(&path(true), &new).0, 403, "a phone's new key can't lock its person out");
    assert_eq!(refused(&[("replaced", "perhaps")]), "insufficient_authorization");
    assert_eq!(sign_in_natively(&server, "guest", &[("replaced", "me")]).0, 200);
    let phone = sign_in_natively(&server, "guest", &[("replaced", "not_me")]).1;
    assert_eq!(refused(&[("password", &new)]), "access_denied");

    let fresh = format!("/key/{}", key_link(&server, &phone, true).rsplit_once('/').unwrap().1);
    assert_eq!((give(&fresh, "").0, give(&fresh, &old).0), (403, 200));
    assert_eq!(server.read("/account", token(&phone)).0, 401, "everyone is signed out");
    assert_eq!(refused(&[]), "access_denied", "the old key too");
}

#[test]
fn a_phone_changes_only_its_own_address_and_the_one_before_is_told() {
    let (home, postbox) = (Home::new(), Postbox::new());
    let plain = Server::start(&home);
    account(&home, &plain, "sam");
    account(&home, &plain, "robin");
    let [sam, robin] = ["sam", "robin"].map(|name| sign_in(&plain, name, "sync"));
    let coach = sign_in(&plain, "sam", "read write");
    assert_eq!(
        plain.read("/account", token(&sam)).1["email"],
        json!({"asked": false, "address": null, "confirmed": false})
    );
    assert_eq!(plain.post("/account/email", Some(token(&sam)), &json!({"address": "sam@example.com"})).0, 404);
    drop(plain);

    let server = Server::asking(&home, &postbox);
    let ask =
        |who: &Value, address: &str| server.post("/account/email", Some(token(who)), &json!({"address": address})).0;
    let confirm =
        |who: &Value, code: &str| server.post("/account/email/confirm", Some(token(who)), &json!({"code": code}));
    let kept = |who: &Value| {
        let email = server.read("/account", token(who)).1["email"].clone();
        (email["address"].as_str().map(String::from), email["confirmed"] == true)
    };
    let address = |to: &str, confirmed: bool| (Some(to.to_string()), confirmed);
    assert_eq!((ask(&coach, "sam@example.com"), ask(&sam, "nobody"), kept(&sam)), (403, 400, (None, false)));
    assert_eq!(server.post("/account/email", None, &json!({"address": "sam@example.com"})).0, 401);
    assert!(postbox.empty());

    assert_eq!(ask(&sam, "sma@example.com"), 200);
    let old = postbox.next().1;
    assert_eq!(kept(&sam), address("sma@example.com", false), "kept before it's confirmed");
    assert_eq!(ask(&sam, "sam@example.com"), 200);
    let code = postbox.next().1;
    if old != code {
        assert_eq!(confirm(&sam, &old).0, 400, "only the newest address's");
    }
    assert_eq!((confirm(&robin, &code).0, confirm(&coach, &code).0), (400, 403));
    assert_eq!(confirm(&sam, &code), (200, json!({"asked": true, "address": "sam@example.com", "confirmed": true})));
    assert!(postbox.empty(), "nobody confirmed the one before");
    assert_eq!((kept(&sam), kept(&robin)), (address("sam@example.com", true), (None, false)));

    assert_eq!(ask(&sam, "new@example.com"), 200);
    let code = postbox.next().1;
    assert_eq!(kept(&sam), address("sam@example.com", true), "a confirmed one stays until the next is");
    assert_eq!(confirm(&sam, &code).0, 200);
    let told = postbox.next().0;
    assert!(told.contains("To: sam@example.com\n") && !told.contains("new@example.com"), "{told}");
    assert_eq!(kept(&sam), address("new@example.com", true));
}

#[test]
fn a_server_with_half_its_mail_settings_doesnt_start() {
    let home = Home::new();
    let out = home
        .command()
        .args(["host", "--url", "http://localhost:1"])
        .env("BYOBOT_MAIL_FROM", "hello@example.com")
        .output();
    let refused = support::refusal(&out.unwrap());
    assert!(refused["message"].as_str().unwrap().contains("isn't set"), "{refused}");
}

#[test]
fn a_stranger_who_registers_apps_blocks_nobody_s_sign_in() {
    let home = Home::new();
    let server = Server::start(&home);
    account(&home, &server, "guest");
    let kept = || {
        let db = rusqlite::Connection::open(home.0.join("host.db")).unwrap();
        db.query_row("SELECT count(*) FROM apps", [], |r| r.get::<_, i64>(0)).unwrap()
    };
    let id = register(&server, RETURN);
    std::thread::scope(|s| {
        for _ in 0..8 {
            s.spawn(|| (0..100).for_each(|_| drop(register(&server, RETURN))));
        }
    });
    assert_eq!(kept(), 0, "registering leaves nothing on the server");
    let request = server.agent.post(format!("{}/oauth/authorize", server.url));
    let body = approval(&id, "guest", &server.key("guest"));
    let answer = request.content_type("application/x-www-form-urlencoded").send(body).unwrap();
    assert_eq!(answer.status(), 303, "the sign-in begun before them still finishes");
    assert_eq!(kept(), 1);
}

#[test]
fn requests_a_stranger_sends_a_byte_at_a_time_block_nobody() {
    let home = Home::new();
    let mut server = Server::start(&home);
    account(&home, &server, "guest");
    let phone = sign_in(&server, "guest", "sync");
    server.agent = ureq::Agent::config_builder().proxy(None).max_redirects(0).build().into();
    let address = server.url.trim_start_matches("http://");
    let _held: Vec<_> = (0..600)
        .map(|n| {
            let mut stream = TcpStream::connect(address).unwrap();
            let path = ["/oauth/register", "/oauth/token", "/oauth/authorize"][n % 3];
            let begun = format!("POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 60000\r\n\r\n{{");
            let _ = stream.write_all(begun.as_bytes());
            stream
        })
        .collect();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(server.post("/api/status", Some(token(&phone)), &json!({})).0, 200, "a phone already signed in");
    sign_in(&server, "guest", "read");
}
