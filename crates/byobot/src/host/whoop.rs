//! WHOOP on a server: each person connects their own WHOOP from a link, through the server's one WHOOP app, and the
//! server imports for a connected account when its person or an app of theirs connects, at most hourly.

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use byobot_core::error::Error;
use byobot_core::table::Place;
use byobot_core::table::plain_text;
use serde_json::{Value, json};

use super::accounts::{Caller, now, secret, when};
use super::pages::{escape, message, page};
use super::routes::refusal;
use super::{Host, Pending, logbooks};
use crate::urlencoded::parse;
use crate::whoop::{self, CALLBACK, SignIn};

/// How long a link to connect WHOOP works.
const LINK: Duration = Duration::from_secs(3600);
/// How often a connected account is imported at most.
const EVERY: Duration = Duration::from_secs(3600);

impl Host {
    /// A link that connects the person's WHOOP to `account`, once, within the hour. A new one replaces the account's
    /// last.
    pub fn connect_whoop(&self, caller: &Caller) -> Result<Value, Error> {
        let account = caller.account.as_str();
        if self.whoop.is_none() {
            return Err(Error::Invalid(
                "this server isn't set up for WHOOP yet; its admin adds the server's WHOOP app first".into(),
            ));
        }
        if self.whoop(caller).connected()? {
            return Err(Error::Conflict(format!(
                "a WHOOP is already connected to {account}; disconnect it first, in the byobot app's settings"
            )));
        }
        let sign_in = SignIn::new(&format!("{}{CALLBACK}", self.url))?;
        let code = sign_in.state.clone();
        let expires = Instant::now() + LINK;
        let mut waiting = self.lock_sign_ins()?;
        waiting.retain(|_, p| p.account != account);
        let place = self.place(account, &caller.opens);
        let pending =
            Pending { account: account.into(), place, grant: caller.grant.clone(), sign_in, expires, browser: None };
        waiting.insert(code.clone(), pending);
        Ok(json!({"link": format!("{}/whoop/connect/{code}", self.url),
            "expires_at": when(now() + LINK.as_secs() as i64)}))
    }

    /// Whether the account's WHOOP is connected, or the server has no WHOOP app.
    pub fn whoop_status(&self, caller: &Caller) -> Result<&'static str, Error> {
        Ok(match (&self.whoop, self.whoop(caller).connected()?) {
            (None, _) => "not_offered",
            (Some(_), true) => "connected",
            (Some(_), false) => "not_connected",
        })
    }

    /// End the account's WHOOP links, so one made before its sign-in key was replaced connects nothing.
    pub(super) fn forget_whoop_links(&self, account: &str) {
        if let Ok(mut waiting) = self.lock_sign_ins() {
            waiting.retain(|_, pending| pending.account != account);
        }
    }

    fn lock_sign_ins(&self) -> Result<std::sync::MutexGuard<'_, std::collections::HashMap<String, Pending>>, Error> {
        self.sign_ins.lock().map_err(|_| Error::Store("the WHOOP sign-ins lock was poisoned".into()))
    }

    /// A request brought what opens `account`'s logbook, the one time WHOOP can be imported into it.
    pub(super) fn visited(&self, account: &str, place: &Arc<Place>) {
        let due = self.whoop.is_some()
            && self.imported.lock().is_ok_and(|at| at.get(account).is_none_or(|at| at.elapsed() >= EVERY));
        if due {
            self.queue_import(account, place);
        }
    }

    /// Import WHOOP for `account` soon, if it's connected.
    fn queue_import(&self, account: &str, place: &Arc<Place>) {
        if let (Ok(mut queued), Ok(mut at)) = (self.imports.lock(), self.imported.lock()) {
            at.insert(account.into(), Instant::now());
            queued.insert(account.into(), place.clone());
        }
        self.nudge.notify_one();
    }

    fn next_import(&self) -> Option<(String, Arc<Place>)> {
        self.imports.lock().ok()?.pop_first()
    }

    /// The logbook is open only to see where to start and to keep what came, never while WHOOP is asked.
    fn import_whoop(&self, account: &str, place: &Place) {
        let mut whoop = self.whoop_in(place);
        if !whoop.connected().unwrap_or(false) {
            return;
        }
        let result = logbooks::open(place)
            .and_then(|o| whoop::since(&o.store, None))
            .and_then(|since| whoop.fetch(since))
            .and_then(|found| found.keep(&mut logbooks::open(place)?.store));
        match result {
            Ok(out) => tracing::info!(%account, written = %out["written"], "imported WHOOP"),
            Err(e) => tracing::warn!(%account, "WHOOP import failed: {}", plain_text(&e.to_string(), 300)),
        }
    }
}

impl Pending {
    fn live(&self, host: &Host) -> bool {
        self.expires > Instant::now() && host.accounts(|a| a.holds(&self.grant)).unwrap_or(false)
    }
}

/// Import WHOOP for the accounts that are due, one at a time so the server's WHOOP app stays under WHOOP's limit, and
/// each hour forget what `host.db` no longer needs.
pub async fn import(host: Arc<Host>) {
    let mut hourly = tokio::time::interval(EVERY);
    hourly.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = hourly.tick() => {
                if let Err(e) = host.accounts(|a| a.tidy()) {
                    tracing::error!("pruning host.db: {}", plain_text(&e.to_string(), 300));
                }
            }
            _ = host.nudge.notified() => {}
        }
        while let Some((account, place)) = host.next_import() {
            let host = host.clone();
            let _ = tokio::task::spawn_blocking(move || host.import_whoop(&account, &place)).await;
        }
    }
}

const TITLE: &str = "Connect WHOOP";
const AGAIN: &str = "To try again, tap Connect WHOOP in the byobot app's settings.";

fn gone() -> Response {
    let why = "It was already used, it expired, or you finished in another browser than the one you started in.";
    message(StatusCode::NOT_FOUND, "This link can't be used", &format!("{why} {AGAIN}"))
}

/// The page a link opens: which account WHOOP is about to connect to, and a button on to WHOOP's sign-in.
pub async fn ask(State(host): State<Arc<Host>>, Path(code): Path<String>) -> Response {
    let Ok(waiting) = host.lock_sign_ins() else { return gone() };
    let Some(pending) = waiting.get(&code).filter(|p| p.live(&host)) else { return gone() };
    let body = format!(
        "<p>Your WHOOP recovery, sleep, strain and workouts will come into byobot whenever you or an app of yours \
         connects, for <strong>{}</strong>.</p><p>Not you? Close this page.</p>\
         <form method=\"post\"><button>Continue to WHOOP</button></form>",
        escape(&pending.account)
    );
    page(StatusCode::OK, TITLE, &body)
}

/// The cookie that ties WHOOP's answer to the browser that pressed the button. Its `__Host-` name keeps other
/// sites on the domain from setting it, but browsers take that name only over https.
fn cookie_name(host: &Host) -> &'static str {
    if host.url.starts_with("https:") { "__Host-byobot_whoop" } else { "byobot_whoop" }
}

/// On to WHOOP's sign-in, only from a press of the page's own button, which the browser itself vouches for.
pub async fn go(State(host): State<Arc<Host>>, Path(code): Path<String>, headers: HeaderMap) -> Response {
    if headers.get("sec-fetch-site").is_none_or(|v| v != "same-origin") {
        return message(
            StatusCode::FORBIDDEN,
            "Try another browser",
            "byobot couldn't tell that you pressed the button on its own page, so nothing was connected. Open the \
             link again in an up-to-date browser and press Continue there.",
        );
    }
    let (Some(app), Ok(mut waiting), Ok(browser)) = (&host.whoop, host.lock_sign_ins(), secret()) else {
        return gone();
    };
    let Some(pending) = waiting.get_mut(&code).filter(|p| p.live(&host)) else { return gone() };
    let to = host.whoop_in(&pending.place).sign_in_page(app, &pending.sign_in);
    let name = cookie_name(&host);
    let secure = if name.starts_with("__Host-") { "; Secure" } else { "" };
    let cookie = format!("{name}={browser}; Path=/; Max-Age={}; HttpOnly; SameSite=Lax{secure}", LINK.as_secs());
    pending.browser = Some(browser);
    let sent = [(header::LOCATION, to), (header::SET_COOKIE, cookie), (header::CACHE_CONTROL, "no-store".into())];
    (StatusCode::SEE_OTHER, sent).into_response()
}

/// Where WHOOP's sign-in sends the person back, with the link's code as its state: WHOOP's code is traded for
/// tokens kept for the link's account, once, in the browser that pressed the link's button. Another browser's answer
/// leaves the link as it was.
pub async fn callback(State(host): State<Arc<Host>>, RawQuery(query): RawQuery, headers: HeaderMap) -> Response {
    let fields = parse(query.as_deref().unwrap_or_default());
    let field = |k: &str| fields.iter().find(|(f, _)| f == k).map(|(_, v)| v.clone());
    let cookies = headers.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split("; "));
    let browser = cookies.filter_map(|c| c.split_once('=')).find(|(k, _)| *k == cookie_name(&host)).map(|(_, v)| v);
    let pending = match host.lock_sign_ins() {
        Ok(mut waiting) => field("state")
            .filter(|s| browser.is_some() && waiting.get(s).is_some_and(|p| p.browser.as_deref() == browser))
            .and_then(|s| waiting.remove(&s))
            .filter(|p| p.live(&host)),
        Err(e) => return refusal(&e),
    };
    let (Some(pending), Some(app)) = (pending, host.whoop.as_ref()) else {
        return gone();
    };
    let Some(code) = field("code") else {
        let why = field("error_description").or_else(|| field("error")).unwrap_or_default();
        tracing::info!(account = %pending.account, "WHOOP sign-in ended: {}", plain_text(&why, 200));
        return message(StatusCode::OK, "WHOOP isn't connected", &format!("Nothing changed. {AGAIN}"));
    };
    if !host.trades.start(&pending.account) {
        return message(
            StatusCode::TOO_MANY_REQUESTS,
            "WHOOP isn't connected",
            "Connecting WHOOP failed too many times. Wait 15 minutes, then try again from the byobot app's settings.",
        );
    }
    let (account, place) = (pending.account.clone(), pending.place.clone());
    let (connecting, app) = (host.clone(), app.clone());
    let done = tokio::task::spawn_blocking(move || {
        connecting.whoop_in(&pending.place).finish_first(&app, &pending.sign_in, &code)
    })
    .await;
    match done {
        Ok(Ok(_)) => {
            host.trades.right(&account);
            host.queue_import(&account, &place);
            let text = format!(
                "Your WHOOP data will show up in byobot for {account} within a few minutes. You can close this page."
            );
            message(StatusCode::OK, "WHOOP is connected", &text)
        }
        Ok(Err(Error::Conflict(_))) => message(
            StatusCode::CONFLICT,
            "A WHOOP is already connected",
            &format!(
                "Nothing changed. To connect another one to {account}, disconnect the first in the byobot app's settings."
            ),
        ),
        Ok(Err(e)) => {
            tracing::warn!(%account, "connecting WHOOP failed: {}", plain_text(&e.to_string(), 300));
            message(
                StatusCode::BAD_GATEWAY,
                "WHOOP isn't connected",
                &format!("byobot couldn't finish connecting WHOOP. {AGAIN}"),
            )
        }
        Err(_) => refusal(&Error::Store("the WHOOP sign-in stopped".into())),
    }
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use axum::http::{HeaderName, HeaderValue};
    use serde_json::json;

    use super::super::tests::person;
    use super::*;
    use crate::credentials::Credentials;
    use crate::whoop::App;
    use crate::whoop::tests::{StandIn, ok, whoop_at};

    const URL: &str = "https://byobot.example.com";

    struct Test(Arc<Host>, std::path::PathBuf, Arc<StandIn>);

    impl Drop for Test {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.1);
        }
    }

    /// A server whose WHOOP app signs in at a stand-in, with the account guest.
    fn host(app: bool) -> Test {
        host_at(app, |_, _, _| ok(json!({"access_token": "a1", "refresh_token": "r1", "expires_in": 3600})))
    }

    fn host_at(app: bool, reply: impl Fn(&str, &str, &str) -> crate::whoop::tests::Reply + Send + 'static) -> Test {
        let dir = std::env::temp_dir().join(format!("byobot-host-whoop-{}", super::super::accounts::secret().unwrap()));
        let app = app.then(|| App { client_id: "app".into(), client_secret: "secret".into() });
        let mut host =
            Host::new(dir.clone(), URL, super::super::Settings { whoop: app, ..Default::default() }).unwrap();
        let w = Arc::new(StandIn::new(reply));
        let at = w.clone();
        host.whoop_at = Box::new(move |place| whoop_at(place, &at));
        Test(Arc::new(host), dir, w)
    }

    impl Test {
        /// A link for `account`'s phone to connect WHOOP.
        fn link(&self, account: &str) -> String {
            code(&self.0.connect_whoop(&person(&self.0, account)).unwrap())
        }

        fn status(&self, account: &str) -> &'static str {
            self.0.whoop_status(&person(&self.0, account)).unwrap()
        }

        /// What the account keeps of its WHOOP sign-in.
        fn kept(&self, account: &str) -> Credentials {
            let caller = person(&self.0, account);
            Credentials::sealed(&self.1.join("profiles").join(account), "whoop", &caller.opens.key)
        }
    }

    async fn text(response: Response) -> (StatusCode, String) {
        let status = response.status();
        (status, String::from_utf8(to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec()).unwrap())
    }

    fn code(link: &Value) -> String {
        link["link"].as_str().unwrap().strip_prefix(&format!("{URL}/whoop/connect/")).unwrap().into()
    }

    async fn shown(host: &Arc<Host>, code: &str) -> (StatusCode, String) {
        text(ask(State(host.clone()), Path(code.into())).await).await
    }

    /// A press of the link's button, from the site the browser names, if it names one.
    async fn pressed(host: &Arc<Host>, code: &str, site: Option<&'static str>) -> Response {
        let site = site.map(|s| (HeaderName::from_static("sec-fetch-site"), HeaderValue::from_static(s)));
        go(State(host.clone()), Path(code.into()), site.into_iter().collect()).await
    }

    /// The cookie a browser holds once it pressed the button.
    async fn browser(host: &Arc<Host>, code: &str) -> String {
        let response = pressed(host, code, Some("same-origin")).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        response.headers()[header::SET_COOKIE].to_str().unwrap().split(';').next().unwrap().into()
    }

    /// What WHOOP's answer gets, brought by a browser holding `cookie`.
    async fn answered(host: &Arc<Host>, query: &str, cookie: &str) -> (StatusCode, String) {
        let cookie = HeaderMap::from_iter([(header::COOKIE, HeaderValue::from_str(cookie).unwrap())]);
        text(callback(State(host.clone()), RawQuery(Some(query.into())), cookie).await).await
    }

    #[tokio::test]
    async fn a_link_connects_whoop_to_its_own_account_once() {
        let t = host(true);
        assert_eq!(t.status("guest"), "not_connected");
        let code = t.link("guest");

        let (status, page) = shown(&t.0, &code).await;
        assert_eq!(status, StatusCode::OK);
        assert!(page.contains("<strong>guest</strong>"), "{page}");
        assert!(!page.contains(&t.2.url) && !page.contains(&code), "WHOOP's address is only for who presses: {page}");

        let to = pressed(&t.0, &code, Some("same-origin")).await;
        let to = to.headers()[header::LOCATION].to_str().unwrap();
        assert!(to.starts_with(&format!("{}/auth?", t.2.url)) && to.contains(&format!("state={code}")), "{to}");
        assert!(to.contains("redirect_uri=https%3A%2F%2Fbyobot.example.com%2Fwhoop%2Fcallback"), "{to}");

        let browser = browser(&t.0, &code).await;
        let query = format!("code=c1&state={code}");
        let (status, page) = answered(&t.0, &query, &format!("theme=dark; {browser}")).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        assert!(page.contains("WHOOP is connected") && page.contains("for guest"), "{page}");
        let posted = &t.2.seen()[0];
        assert!(posted.contains("code=c1") && posted.contains("code_verifier="), "{posted}");
        let kept = t.kept("guest").load().unwrap().unwrap();
        assert_eq!((kept["client_id"].clone(), kept["refresh_token"].clone()), (json!("app"), json!("r1")));
        assert_eq!(t.status("guest"), "connected");
        assert_eq!(t.0.next_import().map(|(a, _)| a).as_deref(), Some("guest"), "imported right away");

        assert_eq!(answered(&t.0, &query, &browser).await.0, StatusCode::NOT_FOUND, "a link works once");
        assert_eq!(shown(&t.0, &code).await.0, StatusCode::NOT_FOUND);
        assert_eq!(pressed(&t.0, &code, Some("same-origin")).await.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn only_the_browser_that_pressed_the_button_finishes() {
        let t = host(true);
        let mine = t.link("guest");
        let theirs = t.link("guest_2");
        let query = format!("code=c1&state={mine}");
        assert_eq!(answered(&t.0, &query, "__Host-byobot_whoop=").await.0, StatusCode::NOT_FOUND, "nobody pressed yet");
        let first = browser(&t.0, &mine).await;
        let (mine, theirs) = (browser(&t.0, &mine).await, browser(&t.0, &theirs).await);
        let value = mine.split_once('=').unwrap().1;
        for other in ["", "__Host-byobot_whoop=", &theirs, &first, &format!("byobot_whoop={value}")] {
            assert_eq!(answered(&t.0, &query, other).await.0, StatusCode::NOT_FOUND, "{other}");
        }
        assert_eq!(answered(&t.0, "code=c1&state=guessed", &mine).await.0, StatusCode::NOT_FOUND);
        assert!(t.2.seen().is_empty(), "nothing was traded");
        assert_eq!(answered(&t.0, &query, &mine).await.0, StatusCode::OK, "the link still works where it was pressed");
        assert_eq!(t.status("guest_2"), "not_connected");
    }

    #[tokio::test]
    async fn only_a_press_on_the_page_itself_goes_on_to_whoop() {
        let t = host(true);
        let code = t.link("guest");
        for site in [None, Some("cross-site"), Some("same-site"), Some("none")] {
            let response = pressed(&t.0, &code, site).await;
            assert!(response.headers().get(header::SET_COOKIE).is_none(), "{site:?}");
            let (status, page) = text(response).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{site:?}");
            assert!(page.contains("another browser"), "{page}");
        }
        let cookie = pressed(&t.0, &code, Some("same-origin")).await.headers()[header::SET_COOKIE].clone();
        let cookie = cookie.to_str().unwrap();
        let (value, kept) = cookie.strip_prefix("__Host-byobot_whoop=").unwrap().split_once("; ").unwrap();
        assert!(value.len() >= 43, "{cookie}");
        assert_eq!(kept, "Path=/; Max-Age=3600; HttpOnly; SameSite=Lax; Secure");
    }

    #[tokio::test]
    async fn a_server_tried_out_over_http_sets_a_cookie_browsers_keep_there() {
        let mut t = host(true);
        Arc::get_mut(&mut t.0).unwrap().url = "http://localhost:8765".into();
        let link = t.0.connect_whoop(&person(&t.0, "guest")).unwrap();
        let code = link["link"].as_str().unwrap().rsplit('/').next().unwrap();
        let cookie = pressed(&t.0, code, Some("same-origin")).await.headers()[header::SET_COOKIE].clone();
        let cookie = cookie.to_str().unwrap();
        assert!(cookie.starts_with("byobot_whoop=") && !cookie.contains("Secure"), "{cookie}");
        let browser = cookie.split(';').next().unwrap();
        assert_eq!(answered(&t.0, &format!("code=c1&state={code}"), browser).await.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn a_second_whoop_never_takes_the_first_one_s_place() {
        let t = host(true);
        let whoop = |access| {
            let tokens = json!({"client_id": "app", "client_secret": "secret", "access_token": access,
                "refresh_token": "r1", "expires_at": now() + 3600});
            t.kept("guest").save(&tokens).unwrap();
        };
        let late = t.link("guest");
        let cookie = browser(&t.0, &late).await;
        whoop("the first");
        assert!(
            matches!(t.0.connect_whoop(&person(&t.0, "guest")), Err(Error::Conflict(_))),
            "no link while one is connected"
        );
        let (status, page) = answered(&t.0, &format!("code=c1&state={late}"), &cookie).await;
        assert_eq!(status, StatusCode::CONFLICT, "nor does a link made before it");
        assert!(page.contains("already connected"), "{page}");
        assert!(t.2.seen().is_empty(), "nothing was traded");
        let kept = t.kept("guest").load().unwrap().unwrap();
        assert_eq!(kept["access_token"], "the first");

        let out = t.0.whoop(&person(&t.0, "guest")).disconnect().unwrap();
        assert_eq!(out, json!({"disconnected": true, "revoked_at_whoop": true}));
        assert_eq!(t.2.seen(), ["DELETE /v2/user/access"]);
        assert!(t.0.connect_whoop(&person(&t.0, "guest")).is_ok(), "then another connects");
    }

    #[tokio::test]
    async fn a_refused_or_late_sign_in_keeps_nothing() {
        let t = host(true);
        let refused = t.link("guest");
        let cookie = browser(&t.0, &refused).await;
        let query = format!("error=access_denied&error_description=No&state={refused}");
        let (status, page) = answered(&t.0, &query, &cookie).await;
        assert_eq!(status, StatusCode::OK);
        assert!(page.contains("Nothing changed") && !page.contains("No."), "{page}");

        let late = t.link("guest");
        let cookie = browser(&t.0, &late).await;
        t.0.lock_sign_ins().unwrap().get_mut(&late).unwrap().expires = Instant::now();
        assert_eq!(shown(&t.0, &late).await.0, StatusCode::NOT_FOUND);
        assert_eq!(pressed(&t.0, &late, Some("same-origin")).await.status(), StatusCode::NOT_FOUND);
        assert_eq!(answered(&t.0, &format!("code=c1&state={late}"), &cookie).await.0, StatusCode::NOT_FOUND);
        assert!(t.2.seen().is_empty());
        assert_eq!(t.status("guest"), "not_connected");
    }

    #[tokio::test]
    async fn a_connected_account_is_imported_when_a_request_brings_its_key_at_most_hourly() {
        let t = host_at(true, |_, target, _| match target.starts_with("/v2/") {
            true => ok(json!({"records": [], "next_token": null})),
            false => (404, "", String::new()),
        });
        let tokens = json!({"client_id": "app", "client_secret": "secret", "access_token": "a1",
            "refresh_token": "r1", "expires_at": now() + 3600});
        t.kept("guest").save(&tokens).unwrap();
        for account in ["guest", "guest_2", "guest"] {
            let caller = person(&t.0, account);
            t.0.visited(account, &t.0.place(account, &caller.opens));
        }
        let importing = tokio::spawn(import(t.0.clone()));
        let started = Instant::now();
        while t.2.seen().len() < 4 {
            assert!(started.elapsed() < Duration::from_secs(10), "nothing was imported: {:?}", t.2.seen());
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        importing.abort();
        let seen = t.2.seen();
        assert_eq!(seen.len(), 4, "once for the one connected account: {seen:?}");
        assert!(seen.iter().all(|r| r.starts_with("GET /v2/")), "{seen:?}");
    }

    #[test]
    fn a_new_link_replaces_only_its_own_account_s_last() {
        let t = host(true);
        let theirs = t.link("guest_2");
        for _ in 0..200 {
            t.0.connect_whoop(&person(&t.0, "guest")).unwrap();
        }
        let last = t.link("guest");
        let waiting = t.0.lock_sign_ins().unwrap();
        assert_eq!(waiting.len(), 2);
        assert!(waiting.contains_key(&theirs) && waiting.contains_key(&last));
    }

    #[tokio::test]
    async fn an_account_whose_sign_ins_keep_failing_stops_asking_whoop() {
        let t = host_at(true, |_, _, _| (400, "", json!({"error": "invalid_request"}).to_string()));
        let mut answers = vec![];
        for account in [["guest"; 11].as_slice(), &["guest_2"]].concat() {
            let link = t.link(account);
            let cookie = browser(&t.0, &link).await;
            answers.push(answered(&t.0, &format!("code=junk&state={link}"), &cookie).await.0.as_u16());
        }
        assert_eq!(answers, [[502; 10].as_slice(), &[429, 502]].concat(), "and nobody else is held up");
        assert_eq!(t.2.seen().len(), 11);
    }

    #[test]
    fn a_server_without_a_whoop_app_says_so() {
        let t = host(false);
        assert_eq!(t.status("guest"), "not_offered");
        let e = t.0.connect_whoop(&person(&t.0, "guest")).unwrap_err();
        assert!(e.to_string().contains("isn't set up for WHOOP"), "{e}");
    }
}
