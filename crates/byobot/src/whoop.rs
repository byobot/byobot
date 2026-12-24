//! WHOOP, read directly with the person's own WHOOP developer app: the sign-in, a token refresh that processes take
//! turns at, and the import. Every page is checked against the pinned API before anything is written.

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use byobot_core::error::Error;
use byobot_core::table::{Key, Place};
use byobot_core::table::{Moment, Store, ingest, last_start, plain_text};
use data_encoding::BASE64URL_NOPAD;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::credentials::Credentials;
use crate::urlencoded::{decode, form};

const NAME: &str = "whoop";
const PORT: u16 = 8766;
/// Where WHOOP's sign-in sends the person back, on this machine or on a server.
pub const CALLBACK: &str = "/whoop/callback";
const SCOPES: &str = "offline read:recovery read:cycles read:sleep read:workout";
const PAGE: &str = "25";
/// Pages of one kind of record an import takes besides one for each day it covers.
const SPARE_PAGES: i64 = 10;
const TRIES: u32 = 5;
/// WHOOP's limit is per minute; a longer Retry-After means try again later.
const LONGEST_WAIT: Duration = Duration::from_secs(120);
/// How long one import waits on a busy WHOOP in all, so on a server the next account gets its turn.
const WAITS: Duration = Duration::from_secs(300);
const CONNECT: &str = "run `byobot connect whoop` in a terminal";
const SNAPSHOT: &str = include_str!("whoop.schema.json");

/// (source type, path, the schema of a page): each record is kept as WHOOP sent it.
const COLLECTIONS: [(&str, &str, &str); 4] = [
    ("sleep", "/v2/activity/sleep", "PaginatedSleepResponse"),
    ("recovery", "/v2/recovery", "RecoveryCollection"),
    ("cycle", "/v2/cycle", "PaginatedCycleResponse"),
    ("workout", "/v2/activity/workout", "WorkoutCollection"),
];

/// The redirect address to add to the WHOOP app.
pub fn redirect() -> String {
    format!("http://localhost:{PORT}{CALLBACK}")
}

/// A WHOOP developer app, which every sign-in goes through.
#[derive(Clone)]
pub struct App {
    pub client_id: String,
    pub client_secret: String,
}

/// One sign-in under way: `state` comes back with WHOOP's answer, and only the verifier trades it for tokens.
pub struct SignIn {
    pub state: String,
    verifier: String,
    redirect: String,
}

impl SignIn {
    /// A sign-in that WHOOP answers at `redirect`.
    pub fn new(redirect: &str) -> Result<SignIn, Error> {
        Ok(SignIn { state: random(32)?, verifier: random(48)?, redirect: redirect.into() })
    }
}

pub struct Whoop {
    http: ureq::Agent,
    api: String,
    auth: String,
    token: String,
    /// Where the sign-in's redirect is caught, and for how long.
    catch_at: Vec<SocketAddr>,
    sign_in_wait: Duration,
    /// The least time between requests, to stay under WHOOP's 100 a minute.
    pace: Duration,
    /// The first wait before trying a busy WHOOP again, doubled each time.
    backoff: Duration,
    last: Option<Instant>,
    /// How long it has waited on a busy WHOOP so far.
    waited: Duration,
    saved: Credentials,
    signed_in: Option<Tokens>,
}

#[derive(Clone, PartialEq)]
struct Tokens {
    client_id: String,
    client_secret: String,
    access_token: String,
    refresh_token: String,
    /// Seconds since 1970.
    expires_at: i64,
}

impl Tokens {
    fn read(v: &Value) -> Option<Tokens> {
        let text = |k: &str| v[k].as_str().map(String::from);
        Some(Tokens {
            client_id: text("client_id")?,
            client_secret: text("client_secret")?,
            access_token: text("access_token")?,
            refresh_token: text("refresh_token")?,
            expires_at: v["expires_at"].as_i64()?,
        })
    }

    fn json(&self) -> Value {
        json!({"client_id": self.client_id, "client_secret": self.client_secret, "access_token": self.access_token,
            "refresh_token": self.refresh_token, "expires_at": self.expires_at})
    }

    fn fresh(&self) -> bool {
        self.expires_at - 60 > now()
    }

    /// With a token answer's new tokens; an answer without a new refresh token keeps the old one.
    fn renewed(&self, answer: &Value) -> Result<Tokens, Error> {
        let access = answer["access_token"].as_str().ok_or_else(|| upstream("WHOOP's sign-in had no access token"))?;
        Ok(Tokens {
            access_token: access.into(),
            refresh_token: answer["refresh_token"].as_str().unwrap_or(&self.refresh_token).into(),
            expires_at: now() + answer["expires_in"].as_i64().unwrap_or(3600),
            ..self.clone()
        })
    }
}

/// What an import read from WHOOP.
pub struct Fetched {
    since: String,
    found: Vec<(String, String, Value)>,
}

impl Fetched {
    pub fn keep(&self, store: &mut Store) -> Result<Value, Error> {
        let written = ingest(store, NAME, &self.found, &[])?;
        Ok(json!({"since": self.since, "fetched": self.found.len(), "written": written.len(), "whoop_api": version()}))
    }
}

const DAY: i64 = 86_400_000_000;

/// Where an import into `store` starts.
pub fn since(store: &Store, days: Option<i64>) -> Result<Moment, Error> {
    let now = Moment::now().micros;
    let micros = match (days, last_start(store, NAME)?) {
        (None, Some(last)) => last.micros.min(now) - 7 * DAY,
        (days, _) => now - days.unwrap_or(90) * DAY,
    };
    Ok(Moment { micros, offset_minutes: 0 })
}

impl Whoop {
    /// WHOOP for an account on a server, whose sign-in is sealed under the key of its logbook at `place`.
    pub fn sealed(place: &Place) -> Whoop {
        let dir = place.path.parent().unwrap_or(Path::new("."));
        let saved =
            place.key.as_ref().map_or_else(|| Credentials::new(dir, NAME), |k| Credentials::sealed(dir, NAME, k));
        Whoop { saved, ..Whoop::new(dir) }
    }

    /// WHOOP itself, for the profile whose store is in `dir`.
    pub fn new(dir: &Path) -> Whoop {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(60)))
            .http_status_as_error(false)
            .user_agent(concat!("byobot/", env!("CARGO_PKG_VERSION"), " (+https://github.com/byobot/byobot)"))
            .accept("application/json")
            .build();
        let loopback = [SocketAddr::from(([127, 0, 0, 1], PORT)), SocketAddr::from(([0, 0, 0, 0, 0, 0, 0, 1], PORT))];
        Whoop {
            http: config.into(),
            api: "https://api.prod.whoop.com/developer".into(),
            auth: "https://api.prod.whoop.com/oauth/oauth2/auth".into(),
            token: "https://api.prod.whoop.com/oauth/oauth2/token".into(),
            catch_at: loopback.into(),
            sign_in_wait: Duration::from_secs(300),
            pace: Duration::from_millis(650),
            backoff: Duration::from_secs(1),
            last: None,
            waited: Duration::ZERO,
            saved: Credentials::new(dir, NAME),
            signed_in: None,
        }
    }

    /// Sign in on this machine with the person's WHOOP app and keep the tokens. `show` is given the sign-in page to
    /// open.
    pub fn connect(&mut self, app: &App, show: impl FnOnce(&str)) -> Result<Value, Error> {
        let listeners: Vec<TcpListener> = self.catch_at.iter().filter_map(|a| TcpListener::bind(a).ok()).collect();
        if listeners.is_empty() {
            return Err(Error::Conflict(format!("port {PORT} is in use; close what's using it and connect again")));
        }
        let port = listeners[0].local_addr().map_err(|e| Error::Store(e.to_string()))?.port();
        let sign_in = SignIn::new(&format!("http://localhost:{port}{CALLBACK}"))?;
        show(&self.sign_in_page(app, &sign_in));
        let code = catch(&listeners, &sign_in.state, self.sign_in_wait)?;
        let _lock = self.saved.lock()?;
        self.finish(app, &sign_in, &code)
    }

    /// WHOOP's page where the person signs in and allows byobot to read their data.
    pub fn sign_in_page(&self, app: &App, sign_in: &SignIn) -> String {
        let challenge = BASE64URL_NOPAD.encode(&Sha256::digest(sign_in.verifier.as_bytes()));
        let query = [
            ("response_type", "code"),
            ("client_id", &app.client_id),
            ("redirect_uri", &sign_in.redirect),
            ("scope", SCOPES),
            ("state", &sign_in.state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ];
        format!("{}?{}", self.auth, form(&query))
    }

    /// `finish`, but only while no WHOOP is connected, so a second one never takes the first one's place.
    pub fn finish_first(&mut self, app: &App, sign_in: &SignIn, code: &str) -> Result<Value, Error> {
        let _lock = self.saved.lock()?;
        if self.connected()? {
            return Err(Error::Conflict("a WHOOP is already connected; disconnect it first".into()));
        }
        self.finish(app, sign_in, code)
    }

    /// Trade the code WHOOP's sign-in sent back for tokens, and keep them. The caller holds the sign-in's lock.
    fn finish(&mut self, app: &App, sign_in: &SignIn, code: &str) -> Result<Value, Error> {
        let answer = self.post_token(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", &sign_in.redirect),
            ("client_id", &app.client_id),
            ("client_secret", &app.client_secret),
            ("code_verifier", &sign_in.verifier),
        ])?;
        if answer["refresh_token"].as_str().is_none() {
            return Err(upstream("WHOOP gave no refresh token; check that your WHOOP app has the offline scope"));
        }
        let blank = Tokens {
            client_id: app.client_id.clone(),
            client_secret: app.client_secret.clone(),
            access_token: String::new(),
            refresh_token: String::new(),
            expires_at: 0,
        };
        let tokens = blank.renewed(&answer)?;
        self.saved.save(&tokens.json())?;
        let scopes: Vec<&str> = answer["scope"].as_str().unwrap_or(SCOPES).split_whitespace().collect();
        Ok(json!({"connected": true, "scopes": scopes}))
    }

    /// Seal the sign-in this keeps in the open for an account whose logbook was just locked with `key`.
    pub fn seal(&self, dir: &Path, key: &Key) -> Result<(), Error> {
        if let Some(tokens) = self.saved.load()? {
            Credentials::sealed(dir, NAME, key).save(&tokens)?;
            self.saved.delete()?;
        }
        Ok(())
    }

    /// Whether a WHOOP sign-in is kept.
    pub fn connected(&self) -> Result<bool, Error> {
        Ok(self.saved.load()?.is_some())
    }

    /// Revoke byobot's access at WHOOP and forget the tokens. What was imported stays.
    pub fn disconnect(&mut self) -> Result<Value, Error> {
        if self.saved.load()?.is_none() {
            return Ok(json!({"disconnected": false}));
        }
        let revoked = self.call("DELETE", "/v2/user/access", &[]).is_ok();
        let _lock = self.saved.lock()?;
        self.saved.delete()?;
        Ok(json!({"disconnected": true, "revoked_at_whoop": revoked}))
    }

    /// Import since a week before the latest record held, so rescores are picked up; or `days` back; else 90 days.
    pub fn import(&mut self, store: &mut Store, days: Option<i64>) -> Result<Value, Error> {
        let since = since(store, days)?;
        self.fetch(since)?.keep(store)
    }

    /// Every record since `since`, without a store.
    pub fn fetch(&mut self, since: Moment) -> Result<Fetched, Error> {
        let most = (Moment::now().micros - since.micros) / DAY + SPARE_PAGES;
        let since = since.stamp().map_err(|_| Error::Store("the clock is out of range".into()))?;
        let mut found = vec![];
        for (source_type, path, schema) in COLLECTIONS {
            for record in self.pages(path, schema, &since, most)? {
                let id = match &record[if source_type == "recovery" { "cycle_id" } else { "id" }] {
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    _ => return Err(upstream(format!("WHOOP sent a {source_type} without its id"))),
                };
                found.push((source_type.to_string(), id, record));
            }
        }
        Ok(Fetched { since, found })
    }

    /// Every record since `start`, on `most` pages or fewer, each page checked before any record is used.
    fn pages(&mut self, path: &str, schema: &str, start: &str, most: i64) -> Result<Vec<Value>, Error> {
        let mut query = vec![("limit", PAGE.to_string()), ("start", start.to_string())];
        let mut seen = HashSet::new();
        let mut records = vec![];
        for _ in 0..most {
            let page = self.call("GET", path, &query)?.unwrap_or_default();
            check(&page, schema)?;
            records.extend(page["records"].as_array().into_iter().flatten().cloned());
            let Some(next) = page["next_token"].as_str().filter(|t| !t.is_empty()) else {
                return Ok(records);
            };
            if !seen.insert(next.to_string()) {
                return Err(upstream(format!("WHOOP sent the same page twice for {path}; try again")));
            }
            query.retain(|(k, _)| *k != "nextToken");
            query.push(("nextToken", next.to_string()));
        }
        Err(upstream(format!("WHOOP kept sending more pages for {path}; try again later")))
    }

    /// One call's JSON. A refused access token is refreshed once; a busy WHOOP is tried again, and a dropped
    /// connection or a page cut short once more.
    fn call(&mut self, method: &str, path: &str, query: &[(&str, String)]) -> Result<Option<Value>, Error> {
        let mut refreshed = false;
        let mut dropped = false;
        for attempt in 0..TRIES {
            let tokens = self.tokens()?;
            self.wait_turn();
            let url = format!("{}{path}", self.api);
            let bearer = format!("Bearer {}", tokens.access_token);
            let sent = match method {
                "DELETE" => self.http.delete(&url).header("Authorization", &bearer).call(),
                _ => {
                    let pairs = query.iter().map(|(k, v)| (*k, v.as_str()));
                    self.http.get(&url).header("Authorization", &bearer).query_pairs(pairs).call()
                }
            };
            let wait = match Answer::from(sent) {
                Answer::Body(body) if body.is_empty() => return Ok(None),
                Answer::Body(body) => {
                    return serde_json::from_str(&body)
                        .map(Some)
                        .map_err(|_| upstream(format!("WHOOP sent something other than JSON for {path}")));
                }
                Answer::Refused(401, ..) if !refreshed => {
                    self.refresh(&tokens)?;
                    refreshed = true;
                    continue;
                }
                Answer::Refused(code @ (429 | 500 | 502 | 503 | 504), after, _) => {
                    let wait = after.unwrap_or(self.backoff * 2u32.pow(attempt));
                    if attempt == TRIES - 1 || wait > LONGEST_WAIT || self.waited + wait > WAITS {
                        return Err(upstream(match code {
                            429 => "WHOOP says too many requests; try again in a few minutes".to_string(),
                            code => format!("WHOOP answered {code} for {path}; try again later"),
                        }));
                    }
                    self.waited += wait;
                    wait
                }
                Answer::Refused(code, _, body) => {
                    return Err(upstream(format!("WHOOP answered {code} for {path}{}", because(&body))));
                }
                Answer::Dropped(_) if !dropped => {
                    dropped = true;
                    self.backoff * 2
                }
                Answer::Dropped(e) => return Err(upstream(format!("can't reach WHOOP for {path}: {e}"))),
            };
            std::thread::sleep(wait);
        }
        Err(upstream("WHOOP didn't answer; try again"))
    }

    fn wait_turn(&mut self) {
        if let Some(last) = self.last {
            std::thread::sleep(self.pace.saturating_sub(last.elapsed()));
        }
        self.last = Some(Instant::now());
    }

    /// The saved tokens, refreshed if they are about to run out.
    fn tokens(&mut self) -> Result<Tokens, Error> {
        if self.signed_in.is_none() {
            self.signed_in = Some(self.saved.load()?.as_ref().and_then(Tokens::read).ok_or_else(not_connected)?);
        }
        let Some(tokens) = self.signed_in.clone() else { return Err(not_connected()) };
        if !tokens.fresh() {
            self.refresh(&tokens)?;
        }
        self.signed_in.clone().ok_or_else(not_connected)
    }

    /// New tokens, one process at a time. A newer refresh another process saved meanwhile is used instead of
    /// spending the refresh token again, and a different sign-in saved meanwhile is never overwritten. A sign-in
    /// WHOOP ended is forgotten, so it shows as not connected.
    fn refresh(&mut self, old: &Tokens) -> Result<(), Error> {
        let _lock = self.saved.lock()?;
        let latest = self.saved.load()?.as_ref().and_then(Tokens::read).ok_or_else(not_connected)?;
        if latest.client_id != old.client_id {
            self.signed_in = Some(latest);
            return Err(upstream("the WHOOP sign-in changed while importing; try again"));
        }
        if latest.refresh_token != old.refresh_token && latest.fresh() {
            self.signed_in = Some(latest);
            return Ok(());
        }
        let answer = self.post_token(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", &latest.refresh_token),
            ("client_id", &latest.client_id),
            ("client_secret", &latest.client_secret),
            ("scope", "offline"),
        ]);
        if let Err(Error::NotFound(_)) = answer {
            self.saved.delete()?;
            self.signed_in = None;
        }
        let answer = answer?;
        let renewed = latest.renewed(&answer)?;
        self.saved.save(&renewed.json())?;
        self.signed_in = Some(renewed);
        Ok(())
    }

    fn post_token(&mut self, fields: &[(&str, &str)]) -> Result<Value, Error> {
        self.wait_turn();
        let body = match Answer::from(self.http.post(&self.token).send_form(fields.to_vec())) {
            Answer::Body(body) => body,
            Answer::Refused(_, _, body)
                if serde_json::from_str::<Value>(&body).is_ok_and(|a| a["error"] == "invalid_grant") =>
            {
                return Err(Error::NotFound(format!("WHOOP signed byobot out; {CONNECT} to sign in again")));
            }
            Answer::Refused(code @ (429 | 500..), ..) => {
                return Err(upstream(format!("WHOOP's sign-in answered {code}; try again later")));
            }
            Answer::Refused(code, _, body) => {
                return Err(upstream(format!("WHOOP refused the sign-in ({code}{}); {CONNECT} again", because(&body))));
            }
            Answer::Dropped(e) => return Err(upstream(format!("can't reach WHOOP's sign-in: {e}"))),
        };
        serde_json::from_str(&body).map_err(|_| upstream("WHOOP sent something other than JSON for the sign-in"))
    }
}

/// What came back for a request.
enum Answer {
    Body(String),
    /// Not a success: the status, its Retry-After, and the body.
    Refused(u16, Option<Duration>, String),
    /// No answer, or one cut short.
    Dropped(String),
}

impl From<Result<ureq::http::Response<ureq::Body>, ureq::Error>> for Answer {
    fn from(sent: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Answer {
        let mut r = match sent {
            Ok(r) => r,
            Err(e) => return Answer::Dropped(e.to_string()),
        };
        let code = r.status().as_u16();
        let after = retry_after(&r);
        match (r.body_mut().read_to_string(), (200..300).contains(&code)) {
            (Ok(body), true) => Answer::Body(body),
            (Err(e), true) => Answer::Dropped(e.to_string()),
            (body, false) => Answer::Refused(code, after, body.unwrap_or_default()),
        }
    }
}

/// Wait for WHOOP's redirect back to this machine and return the authorization code. A request without this sign-in's
/// state is turned away and the wait goes on.
fn catch(listeners: &[TcpListener], state: &str, timeout: Duration) -> Result<String, Error> {
    for l in listeners {
        l.set_nonblocking(true).map_err(|e| Error::Store(e.to_string()))?;
    }
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let Some(stream) = listeners.iter().find_map(|l| l.accept().ok().map(|(s, _)| s)) else {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        if let Some(answer) = answered(stream, state) {
            return answer;
        }
    }
    Err(upstream(format!("no answer from WHOOP's sign-in; {CONNECT} again")))
}

/// What one request to the redirect address says, if it is this sign-in's answer.
fn answered(mut stream: TcpStream, state: &str) -> Option<Result<String, Error>> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut line = String::new();
    let _ = BufReader::new((&stream).take(8192)).read_line(&mut line);
    let target = line.split(' ').nth(1).unwrap_or_default();
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let field = |k: &str| query.split('&').find_map(|kv| kv.strip_prefix(k)?.strip_prefix('=')).map(decode);
    let (status, page, answer) = if path != CALLBACK {
        ("404 Not Found", "Not found.", None)
    } else if field("state").as_deref() != Some(state) {
        ("400 Bad Request", "This isn't the sign-in byobot is waiting for.", None)
    } else if let Some(code) = field("code") {
        ("200 OK", "byobot is connected to WHOOP. You can close this tab.", Some(Ok(code)))
    } else {
        let why = field("error_description").or_else(|| field("error")).unwrap_or_default();
        let why = plain_text(&why, 200);
        (
            "200 OK",
            "byobot couldn't connect to WHOOP. Check the terminal.",
            Some(Err(upstream(format!("WHOOP didn't sign you in: {why}")))),
        )
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
        page.len()
    );
    answer
}

/// Refuse a page that doesn't match the pinned WHOOP API.
fn check(page: &Value, schema: &str) -> Result<(), Error> {
    let mut wanted: Value =
        serde_json::from_str(SNAPSHOT).map_err(|e| Error::Store(format!("the WHOOP snapshot isn't JSON: {e}")))?;
    wanted["$ref"] = format!("#/components/schemas/{schema}").into();
    let validator = jsonschema::options()
        .should_validate_formats(false)
        .build(&wanted)
        .map_err(|e| Error::Store(format!("the WHOOP snapshot doesn't build: {e}")))?;
    let Some(e) = validator.iter_errors(page).next() else { return Ok(()) };
    let at = e.instance_path().to_string();
    let at = if at.is_empty() { "the top".to_string() } else { at };
    Err(upstream(format!(
        "WHOOP sent a {schema} byobot doesn't read (at {at}: {}). byobot reads WHOOP API {}.",
        plain_text(&e.to_string(), 200),
        version()
    )))
}

/// The WHOOP API version the snapshot pins.
pub fn version() -> &'static str {
    static VERSION: OnceLock<String> = OnceLock::new();
    VERSION.get_or_init(|| {
        serde_json::from_str::<Value>(SNAPSHOT)
            .ok()
            .and_then(|snapshot| snapshot["x-whoop-api-version"].as_str().map(str::to_string))
            .unwrap_or_default()
    })
}

fn retry_after(r: &ureq::http::Response<ureq::Body>) -> Option<Duration> {
    let seconds: f64 = r.headers().get("retry-after")?.to_str().ok()?.trim().parse().ok()?;
    Duration::try_from_secs_f64(seconds).ok()
}

/// WHOOP's reason for an error, short and on one line, after a colon; nothing if it gave none.
fn because(body: &str) -> String {
    match why(body) {
        why if why.is_empty() => why,
        why => format!(": {why}"),
    }
}

fn why(body: &str) -> String {
    if let Ok(Value::Object(m)) = serde_json::from_str::<Value>(body) {
        let parts: Vec<String> = ["error", "error_description", "message"]
            .iter()
            .filter_map(|k| match &m.get(*k)? {
                Value::String(s) => Some(s.clone()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            })
            .collect();
        return plain_text(&parts.join(" "), 200);
    }
    let lower = body.to_lowercase();
    if lower.contains("<html") || lower.contains("cloudflare") {
        return "turned away by WHOOP's firewall".into();
    }
    plain_text(body, 200)
}

fn not_connected() -> Error {
    Error::NotFound(format!("byobot isn't signed in to WHOOP yet; {CONNECT}"))
}

fn upstream(message: impl Into<String>) -> Error {
    Error::Upstream(message.into())
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// `bytes` random bytes, URL-safe.
fn random(bytes: usize) -> Result<String, Error> {
    let mut b = vec![0u8; bytes];
    getrandom::fill(&mut b).map_err(|e| Error::Store(format!("no randomness: {e}")))?;
    Ok(BASE64URL_NOPAD.encode(&b))
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    use byobot_core::table;

    use super::*;

    pub(crate) type Reply = (u16, &'static str, String);

    /// A stand-in for WHOOP on this machine: `reply` answers each request, given its method, target and body.
    pub(crate) struct StandIn {
        pub(crate) url: String,
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl StandIn {
        pub(crate) fn new(reply: impl Fn(&str, &str, &str) -> Reply + Send + 'static) -> StandIn {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}", listener.local_addr().unwrap());
            let seen = Arc::new(Mutex::new(vec![]));
            let log = seen.clone();
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let mut stream = stream.unwrap();
                    let (method, target, body) = request(&stream);
                    log.lock().unwrap().push(format!("{method} {target} {body}").trim_end().to_string());
                    let (status, headers, body) = reply(&method, &target, &body);
                    let _ = write!(
                        stream,
                        "HTTP/1.1 {status} X\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                }
            });
            StandIn { url, seen }
        }

        pub(crate) fn seen(&self) -> Vec<String> {
            self.seen.lock().unwrap().clone()
        }
    }

    fn request(stream: &TcpStream) -> (String, String, String) {
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let mut length = 0;
        loop {
            let mut header = String::new();
            reader.read_line(&mut header).unwrap();
            if header.trim().is_empty() {
                break;
            }
            if let Some(v) = header.to_lowercase().strip_prefix("content-length:") {
                length = v.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        let mut parts = line.split(' ');
        (parts.next().unwrap().into(), parts.next().unwrap().into(), String::from_utf8(body).unwrap())
    }

    /// A folder for one test's store and sign-in, removed after.
    struct Temp(PathBuf);

    impl Temp {
        fn new() -> Temp {
            let dir = std::env::temp_dir().join(format!("byobot-whoop-{}", random(9).unwrap()));
            std::fs::create_dir_all(&dir).unwrap();
            Temp(dir)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    impl std::ops::Deref for Temp {
        type Target = Path;

        fn deref(&self) -> &Path {
            &self.0
        }
    }

    /// WHOOP at the stand-in, for the profile in `dir`, at full speed.
    fn whoop(dir: &Path, w: &StandIn) -> Whoop {
        signing_in(Credentials::in_file(dir, NAME), w)
    }

    /// WHOOP at a stand-in for an account on a server.
    pub(crate) fn whoop_at(place: &Place, w: &StandIn) -> Whoop {
        let dir = place.path.parent().unwrap();
        signing_in(Credentials::sealed(dir, NAME, place.key.as_ref().unwrap()), w)
    }

    fn signing_in(saved: Credentials, w: &StandIn) -> Whoop {
        Whoop {
            http: ureq::Agent::config_builder()
                .http_status_as_error(false)
                .proxy(None)
                .timeout_global(Some(Duration::from_secs(5)))
                .build()
                .into(),
            api: w.url.clone(),
            auth: format!("{}/auth", w.url),
            token: format!("{}/token", w.url),
            catch_at: vec![SocketAddr::from(([127, 0, 0, 1], 0))],
            sign_in_wait: Duration::from_secs(10),
            pace: Duration::ZERO,
            backoff: Duration::ZERO,
            last: None,
            waited: Duration::ZERO,
            saved,
            signed_in: None,
        }
    }

    fn signed_in(dir: &Path, expires_at: i64) {
        let tokens = json!({"client_id": "app", "client_secret": "secret", "access_token": "a1",
            "refresh_token": "r1", "expires_at": expires_at});
        Credentials::in_file(dir, NAME).save(&tokens).unwrap();
    }

    fn saved(dir: &Path) -> Value {
        Credentials::in_file(dir, NAME).load().unwrap().unwrap_or_default()
    }

    pub(crate) fn ok(body: Value) -> Reply {
        (200, "", body.to_string())
    }

    fn page(records: Value, next: Option<&str>) -> Reply {
        ok(json!({"records": records, "next_token": next}))
    }

    fn at(hhmm: &str) -> String {
        format!("2026-03-02T{hhmm}:00.000Z")
    }

    fn sleep(id: &str, start: &str) -> Value {
        json!({"id": id, "cycle_id": 7, "user_id": 1, "created_at": at("08:00"), "updated_at": at("08:00"),
            "start": start, "end": at("07:30"), "timezone_offset": "+00:00", "nap": false,
            "score_state": "PENDING_SCORE"})
    }

    fn whoop_with_records(token_twice: bool) -> StandIn {
        StandIn::new(move |_, target, _| records(target, token_twice))
    }

    /// One page of every collection, the sleeps on two.
    fn records(target: &str, token_twice: bool) -> Reply {
        let path = target.split('?').next().unwrap();
        match path {
            "/v2/activity/sleep" if target.contains("nextToken=t1") => {
                page(json!([sleep("s2", &at("01:00"))]), token_twice.then_some("t1"))
            }
            "/v2/activity/sleep" => page(json!([sleep("s1", &at("00:00"))]), Some("t1")),
            "/v2/recovery" => page(
                json!([{"cycle_id": 7, "sleep_id": "s2", "user_id": 1, "created_at": at("08:00"),
                    "updated_at": at("08:00"), "score_state": "PENDING_SCORE"}]),
                None,
            ),
            "/v2/cycle" => page(
                json!([{"id": 7, "user_id": 1, "created_at": at("08:00"), "updated_at": at("08:00"),
                    "start": at("00:00"), "end": null, "timezone_offset": "+00:00",
                    "score_state": "PENDING_SCORE"}]),
                None,
            ),
            "/v2/activity/workout" => page(json!(null), None),
            _ => (404, "", String::new()),
        }
    }

    fn open(dir: &Path) -> Store {
        table::open(dir.join("byobot.db")).unwrap()
    }

    fn held(store: &mut Store) -> Value {
        let list = table::command_named("list").unwrap();
        let me = json!({"kind": "human", "id": "me"});
        let args = json!({"kind": "source_record", "source": "whoop"});
        list.run(store, &me, args.as_object().unwrap().clone()).unwrap()["count"].clone()
    }

    #[test]
    fn an_import_reads_every_page_then_starts_a_week_before_the_latest() {
        let dir = Temp::new();
        signed_in(&dir, now() + 3600);
        let w = whoop_with_records(false);
        let mut store = open(&dir);
        let first = whoop(&dir, &w).import(&mut store, None).unwrap();
        assert_eq!((first["fetched"].clone(), first["written"].clone()), (json!(4), json!(4)), "{first}");
        assert_eq!(first["whoop_api"], version());
        assert_eq!(held(&mut store), 4);
        assert!(w.seen().iter().all(|r| r.contains("limit=25") && r.contains("start=")), "{:?}", w.seen());
        assert!(w.seen().iter().all(|r| !r.contains("a1")), "the token travels in a header");

        let again = whoop(&dir, &w).import(&mut store, None).unwrap();
        assert_eq!(again["written"], 0);
        assert_eq!(again["since"], "2026-02-23T01:00:00.000Z");
        let days = whoop(&dir, &w).import(&mut store, Some(3)).unwrap();
        let back =
            |d: i64| Moment { micros: Moment::now().micros - d * 86_400_000_000, offset_minutes: 0 }.stamp().unwrap();
        let since = days["since"].as_str().unwrap();
        assert!(back(4).as_str() < since && since <= back(3).as_str(), "{since}");
    }

    #[test]
    fn a_record_dated_in_the_future_doesnt_move_where_imports_start() {
        let dir = Temp::new();
        signed_in(&dir, now() + 3600);
        let w = StandIn::new(|_, target, _| match target.starts_with("/v2/activity/sleep") {
            true => page(json!([sleep("s1", "3000-01-01T00:00:00.000Z")]), None),
            false => page(json!([]), None),
        });
        let mut store = open(&dir);
        whoop(&dir, &w).import(&mut store, None).unwrap();
        assert_eq!(held(&mut store), 1);
        let again = whoop(&dir, &w).import(&mut store, None).unwrap();
        let week = Moment { micros: Moment::now().micros - 7 * 86_400_000_000, offset_minutes: 0 }.stamp().unwrap();
        assert!(again["since"].as_str().unwrap() <= week.as_str(), "{again}");
    }

    #[test]
    fn pages_without_end_stop_the_import() {
        let dir = Temp::new();
        signed_in(&dir, now() + 3600);
        let next = std::sync::atomic::AtomicUsize::new(0);
        let w = StandIn::new(move |_, _, _| {
            page(json!([]), Some(&next.fetch_add(1, std::sync::atomic::Ordering::Relaxed).to_string()))
        });
        let e = whoop(&dir, &w).import(&mut open(&dir), Some(3)).unwrap_err();
        assert!(e.to_string().contains("kept sending more pages"), "{e}");
        assert_eq!(w.seen().len(), 13);
    }

    #[test]
    fn a_repeated_page_or_a_changed_shape_writes_nothing() {
        let dir = Temp::new();
        signed_in(&dir, now() + 3600);
        let mut store = open(&dir);
        let e = whoop(&dir, &whoop_with_records(true)).import(&mut store, None).unwrap_err();
        assert!(e.to_string().contains("same page twice"), "{e}");
        let changed = StandIn::new(|_, _, _| page(json!([{"id": "s1", "nap": "no"}]), None));
        let e = whoop(&dir, &changed).import(&mut store, None).unwrap_err();
        assert_eq!(e.to_json()["error"], "upstream");
        assert!(e.to_string().contains("doesn't read (at /records/0"), "{e}");
        assert_eq!(held(&mut store), 0);
        let records = json!({"note": "x".repeat(5000)});
        let big = StandIn::new(move |_, _, _| ok(json!({"records": records, "next_token": null})));
        let e = whoop(&dir, &big).import(&mut store, None).unwrap_err();
        assert!(e.to_string().len() < 400, "{e}");
    }

    #[test]
    fn an_import_cut_short_writes_nothing_so_the_next_starts_where_it_did() {
        let dir = Temp::new();
        signed_in(&dir, now() + 3600);
        let cut = StandIn::new(|_, target, _| match target.starts_with("/v2/activity/workout") {
            true => (502, "", String::new()),
            false => records(target, false),
        });
        let mut store = open(&dir);
        assert!(whoop(&dir, &cut).import(&mut store, None).is_err());
        assert!(cut.seen().iter().any(|r| r.starts_with("GET /v2/cycle")), "{:?}", cut.seen());
        assert_eq!(held(&mut store), 0);
        let again = whoop(&dir, &whoop_with_records(false)).import(&mut store, None).unwrap();
        assert_eq!(again["written"], 4);
    }

    #[test]
    fn a_page_cut_short_is_tried_once_more() {
        let dir = Temp::new();
        signed_in(&dir, now() + 3600);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let w = StandIn { url: format!("http://{}", listener.local_addr().unwrap()), seen: Arc::default() };
        std::thread::spawn(move || {
            for (n, stream) in listener.incoming().enumerate() {
                let mut stream = stream.unwrap();
                request(&stream);
                let body = r#"{"records": []}"#;
                let length = if n == 1 { body.len() } else { body.len() + 9 };
                let _ =
                    write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}");
            }
        });
        let mut whoop = whoop(&dir, &w);
        assert_eq!(whoop.call("GET", "/v2/cycle", &[]).unwrap(), Some(json!({"records": []})));
        let e = whoop.call("GET", "/v2/cycle", &[]).unwrap_err();
        assert!(e.to_string().starts_with("can't reach WHOOP for /v2/cycle"), "{e}");
    }

    #[test]
    fn a_busy_whoop_is_tried_again_unless_the_wait_is_long() {
        let dir = Temp::new();
        signed_in(&dir, now() + 3600);
        let tries = Arc::new(Mutex::new(0));
        let count = tries.clone();
        let w = StandIn::new(move |_, _, _| {
            *count.lock().unwrap() += 1;
            match *count.lock().unwrap() {
                1 => (503, "Retry-After: 0\r\n", String::new()),
                2 => (429, "", String::new()),
                _ => page(json!([]), None),
            }
        });
        assert_eq!(
            whoop(&dir, &w).call("GET", "/v2/cycle", &[]).unwrap(),
            Some(json!({"records": [], "next_token": null}))
        );
        assert_eq!(*tries.lock().unwrap(), 3);

        for after in ["Retry-After: -1\r\n", "Retry-After: inf\r\n", "Retry-After: NaN\r\n", "Retry-After: 1e300\r\n"] {
            let first = Mutex::new(true);
            let odd = StandIn::new(move |_, _, _| match std::mem::replace(&mut *first.lock().unwrap(), false) {
                true => (503, after, String::new()),
                false => page(json!([]), None),
            });
            assert!(whoop(&dir, &odd).call("GET", "/v2/cycle", &[]).is_ok(), "{after}");
        }

        let long = StandIn::new(|_, _, _| (429, "Retry-After: 500\r\n", String::new()));
        let e = whoop(&dir, &long).call("GET", "/v2/cycle", &[]).unwrap_err();
        assert!(e.to_string().contains("too many requests"), "{e}");
        assert_eq!(long.seen().len(), 1);
        let short = StandIn::new(|_, _, _| (429, "Retry-After: 2\r\n", String::new()));
        let mut waited = whoop(&dir, &short);
        waited.waited = WAITS;
        assert!(waited.call("GET", "/v2/cycle", &[]).unwrap_err().to_string().contains("too many requests"));
        assert_eq!(short.seen().len(), 1, "an import that waited long enough gives up its turn");

        let refused = StandIn::new(|_, _, _| (400, "", json!({"message": "bad\nstart"}).to_string()));
        let e = whoop(&dir, &refused).call("GET", "/v2/cycle", &[]).unwrap_err();
        assert_eq!(e.to_string(), "WHOOP answered 400 for /v2/cycle: bad start");
        assert_eq!(refused.seen().len(), 1);
        let silent = StandIn::new(|_, _, _| (403, "", String::new()));
        let e = whoop(&dir, &silent).call("GET", "/v2/cycle", &[]).unwrap_err();
        assert_eq!(e.to_string(), "WHOOP answered 403 for /v2/cycle");

        let busy = StandIn::new(|_, _, _| (502, "", String::new()));
        let mut slow = whoop(&dir, &busy);
        slow.backoff = Duration::from_millis(10);
        let started = Instant::now();
        let e = slow.call("GET", "/v2/cycle", &[]).unwrap_err();
        assert_eq!(e.to_string(), "WHOOP answered 502 for /v2/cycle; try again later");
        assert_eq!(busy.seen().len(), TRIES as usize);
        assert!(started.elapsed() >= Duration::from_millis(10 + 20 + 40 + 80), "each wait twice the last");
    }

    #[test]
    fn a_dropped_connection_is_tried_once_more() {
        let dir = Temp::new();
        signed_in(&dir, now() + 3600);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let gone = StandIn { url: format!("http://{}", listener.local_addr().unwrap()), seen: Arc::default() };
        let log = gone.seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                log.lock().unwrap().push(String::new());
                drop(stream);
            }
        });
        let mut slow = whoop(&dir, &gone);
        slow.backoff = Duration::from_millis(10);
        let started = Instant::now();
        let e = slow.call("GET", "/v2/cycle", &[]).unwrap_err();
        assert!(e.to_string().starts_with("can't reach WHOOP for /v2/cycle"), "{e}");
        assert_eq!(gone.seen().len(), 2);
        assert!(started.elapsed() >= Duration::from_millis(20), "twice the backoff");
    }

    #[test]
    fn the_snapshot_pins_an_api_version() {
        let parts: Vec<&str> = version().split('.').collect();
        assert!(parts.len() == 3 && parts.iter().all(|n| n.parse::<u32>().is_ok()), "{}", version());
    }

    #[test]
    fn whoops_reason_is_read_from_json_or_text() {
        assert_eq!(why(r#"{"error": 429, "error_description": "", "message": "slow\ndown"}"#), "429 slow down");
        assert_eq!(why("<HTML><body>Attention required</body></HTML>"), "turned away by WHOOP's firewall");
        assert_eq!(why("upstream timed out"), "upstream timed out");
        assert_eq!(why(r#"{"other": 1}"#), "");
    }

    #[test]
    fn now_is_seconds_since_1970() {
        assert!(now() > 1_772_463_600, "after March 2026");
    }

    #[test]
    fn calls_are_paced() {
        let dir = Temp::new();
        signed_in(&dir, now() + 3600);
        let w = StandIn::new(|_, _, _| page(json!([]), None));
        let mut paced = whoop(&dir, &w);
        paced.pace = Duration::from_millis(50);
        let started = Instant::now();
        for _ in 0..3 {
            paced.call("GET", "/v2/cycle", &[]).unwrap();
        }
        assert!(started.elapsed() >= Duration::from_millis(100));
    }

    #[test]
    fn an_expired_token_is_refreshed_and_kept() {
        let dir = Temp::new();
        signed_in(&dir, now() - 10);
        let w = StandIn::new(|_, target, _| match target {
            "/token" => ok(json!({"access_token": "a2", "expires_in": 3600})),
            _ => page(json!([]), None),
        });
        whoop(&dir, &w).call("GET", "/v2/cycle", &[]).unwrap();
        let seen = w.seen();
        assert!(seen[0].starts_with("POST /token grant_type=refresh_token&refresh_token=r1"), "{seen:?}");
        assert!(seen[0].ends_with("scope=offline"), "{seen:?}");
        let kept = saved(&dir);
        assert_eq!((kept["access_token"].clone(), kept["refresh_token"].clone()), (json!("a2"), json!("r1")));
        assert!((now() + 3000..=now() + 3600).contains(&kept["expires_at"].as_i64().unwrap()), "{kept}");
    }

    #[test]
    fn a_refused_token_is_refreshed_once() {
        let dir = Temp::new();
        signed_in(&dir, now() + 3600);
        let w = StandIn::new(|_, target, _| match target {
            "/token" => ok(json!({"access_token": "a2", "refresh_token": "r2", "expires_in": 3600})),
            _ => (401, "", String::new()),
        });
        let e = whoop(&dir, &w).call("GET", "/v2/cycle", &[]).unwrap_err();
        assert!(e.to_string().contains("answered 401"), "{e}");
        assert_eq!(w.seen().iter().filter(|r| r.starts_with("POST /token")).count(), 1);
        assert_eq!(saved(&dir)["refresh_token"], "r2");

        let signed_out = StandIn::new(|_, target, _| match target {
            "/token" => (400, "", json!({"error": "invalid_grant"}).to_string()),
            _ => (401, "", String::new()),
        });
        let e = whoop(&dir, &signed_out).call("GET", "/v2/cycle", &[]).unwrap_err();
        assert_eq!(e.to_json()["error"], "not_found");
        assert!(e.to_string().contains("byobot connect whoop"), "{e}");
        assert_eq!(saved(&dir), Value::Null, "a sign-in WHOOP ended is forgotten");

        signed_in(&dir, now() + 3600);
        let refused = StandIn::new(|_, target, _| match target {
            "/token" => (400, "", json!({"error": "invalid_request"}).to_string()),
            _ => (401, "", String::new()),
        });
        let e = whoop(&dir, &refused).call("GET", "/v2/cycle", &[]).unwrap_err();
        assert!(e.to_string().starts_with("WHOOP refused the sign-in (400"), "only invalid_grant signs out: {e}");
    }

    #[test]
    fn a_busy_sign_in_says_to_try_again_not_to_connect_again() {
        let dir = Temp::new();
        signed_in(&dir, now() - 10);
        let w = StandIn::new(|_, _, _| (503, "", String::new()));
        let e = whoop(&dir, &w).call("GET", "/v2/cycle", &[]).unwrap_err();
        assert_eq!(e.to_string(), "WHOOP's sign-in answered 503; try again later");
        assert_eq!(saved(&dir)["refresh_token"], "r1");
    }

    #[test]
    fn a_refresh_another_process_made_is_used_not_repeated() {
        let dir = Temp::new();
        signed_in(&dir, now() + 3600);
        let w = StandIn::new(|_, _, _| page(json!([]), None));
        let mut mine = whoop(&dir, &w);
        mine.tokens().unwrap();
        let theirs = json!({"client_id": "app", "client_secret": "secret", "access_token": "a9",
            "refresh_token": "r9", "expires_at": now() + 3600});
        Credentials::in_file(&dir, NAME).save(&theirs).unwrap();
        let old = mine.signed_in.clone().unwrap();
        mine.refresh(&old).unwrap();
        assert_eq!(mine.signed_in.unwrap().access_token, "a9");
        assert!(w.seen().is_empty());
    }

    /// Sign in at the stand-in: `answer` gets the redirect address and state, and gives the addresses a browser
    /// would then open. The statuses the browser got come back too.
    fn connect(
        dir: &Path,
        w: &StandIn,
        answer: impl Fn(&str, &str) -> Vec<String>,
    ) -> (Result<Value, Error>, Vec<String>) {
        let mut browser = None;
        let app = App { client_id: "app".into(), client_secret: "secret".into() };
        let result = whoop(dir, w).connect(&app, |url| {
            let query = url.split_once('?').unwrap().1;
            let field = |k: &str| query.split('&').find_map(|kv| kv.strip_prefix(k)?.strip_prefix('=')).map(decode);
            assert_eq!(field("code_challenge_method").unwrap(), "S256");
            let state = field("state").unwrap();
            assert!(state.len() >= 22);
            let opened = answer(&field("redirect_uri").unwrap(), &state);
            browser = Some(std::thread::spawn(move || {
                let mut statuses = vec![];
                for url in opened {
                    let (port, path) = url.trim_start_matches("http://localhost:").split_once('/').unwrap();
                    let mut s = TcpStream::connect(("127.0.0.1", port.parse::<u16>().unwrap())).unwrap();
                    write!(s, "GET /{path} HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
                    let mut reply = String::new();
                    s.read_to_string(&mut reply).unwrap();
                    statuses.push(reply.split(' ').nth(1).unwrap().to_string());
                }
                statuses
            }));
        });
        (result, browser.unwrap().join().unwrap())
    }

    #[test]
    fn connect_catches_the_redirect_and_keeps_the_tokens() {
        let dir = Temp::new();
        let w = StandIn::new(|_, _, _| {
            ok(json!({"access_token": "a1", "refresh_token": "r1", "expires_in": 3600, "scope": "offline read:sleep"}))
        });
        let (out, statuses) = connect(&dir, &w, |redirect, state| {
            vec![
                format!("{redirect}?code=stolen&state=wrong"),
                redirect.replace("/whoop/callback", "/elsewhere"),
                format!("{redirect}?code=the%2Bcode&state={state}"),
            ]
        });
        assert_eq!(statuses, ["400", "404", "200"]);
        assert_eq!(out.unwrap(), json!({"connected": true, "scopes": ["offline", "read:sleep"]}));
        let posted = &w.seen()[0];
        assert!(posted.contains("grant_type=authorization_code&code=the%2Bcode&"), "{posted}");
        assert!(posted.contains("code_verifier="), "{posted}");
        let kept = saved(&dir);
        assert_eq!((kept["client_secret"].clone(), kept["refresh_token"].clone()), (json!("secret"), json!("r1")));
    }

    #[test]
    fn a_refused_sign_in_says_why() {
        let dir = Temp::new();
        let w = StandIn::new(|_, _, _| ok(json!({})));
        let (out, statuses) = connect(&dir, &w, |redirect, state| {
            vec![format!("{redirect}?error=access_denied&error_description=The+user+said+no&state={state}")]
        });
        assert_eq!(statuses, ["200"]);
        assert_eq!(out.unwrap_err().to_string(), "WHOOP didn't sign you in: The user said no");
        assert!(w.seen().is_empty());
        assert_eq!(saved(&dir), Value::Null);
    }

    #[test]
    fn disconnect_revokes_and_forgets() {
        let dir = Temp::new();
        signed_in(&dir, now() + 3600);
        let w = StandIn::new(|_, _, _| (204, "", String::new()));
        assert_eq!(whoop(&dir, &w).disconnect().unwrap(), json!({"disconnected": true, "revoked_at_whoop": true}));
        assert_eq!(w.seen(), ["DELETE /v2/user/access"]);
        assert_eq!(saved(&dir), Value::Null);
        assert_eq!(whoop(&dir, &w).disconnect().unwrap(), json!({"disconnected": false}));
        let e = whoop(&dir, &w).import(&mut open(&dir), None).unwrap_err();
        assert!(e.to_string().contains("run `byobot connect whoop`"), "{e}");
    }

    #[test]
    fn disconnect_waits_for_a_refresh_under_way() {
        let dir = Temp::new();
        signed_in(&dir, now() + 3600);
        assert_eq!(saved(&dir)["refresh_token"], "r1", "the sign-in is kept before the refresh starts");
        let w = StandIn::new(|_, _, _| (500, "", String::new()));
        let refreshing = Credentials::in_file(&dir, NAME).lock().unwrap();
        let mut leaving = whoop(&dir, &w);
        let out = std::thread::spawn(move || leaving.disconnect().unwrap());
        let started = Instant::now();
        while w.seen().len() < TRIES as usize {
            assert!(started.elapsed() < Duration::from_secs(5), "the refresh never called WHOOP");
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(300));
        assert_ne!(saved(&dir), Value::Null, "forgotten while the refresh held the lock");
        drop(refreshing);
        assert_eq!(out.join().unwrap(), json!({"disconnected": true, "revoked_at_whoop": false}));
        assert_eq!(saved(&dir), Value::Null);
    }
}
