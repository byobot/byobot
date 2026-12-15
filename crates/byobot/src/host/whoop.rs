//! WHOOP on a server: each person connects their own WHOOP from a link, through the server's one WHOOP app, and the
//! server imports for every connected account on its own.

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{Path, RawQuery, State};
use axum::http::StatusCode;
use axum::response::Response;
use byobot_core::error::Error;
use byobot_core::table::plain_text;
use serde_json::{Value, json};

use super::accounts::{now, when};
use super::pages::{escape, message, page};
use super::routes::refusal;
use super::{Host, Pending};
use crate::home::{Home, profiles};
use crate::urlencoded::parse;
use crate::whoop::{CALLBACK, SignIn};

/// How long a link to connect WHOOP works.
const LINK: Duration = Duration::from_secs(3600);
/// At most this many links wait at once; a new one pushes out the oldest.
const WAITING: usize = 100;
/// How often every connected account is imported.
const EVERY: Duration = Duration::from_secs(3600);

impl Host {
    /// A link that connects the person's WHOOP to `account`, once, within the hour.
    pub fn connect_whoop(&self, account: &str) -> Result<Value, Error> {
        if self.whoop.is_none() {
            return Err(Error::Invalid(
                "this server isn't set up for WHOOP yet; its admin adds the server's WHOOP app first".into(),
            ));
        }
        let sign_in = SignIn::new(&format!("{}{CALLBACK}", self.url))?;
        let code = sign_in.state.clone();
        let expires = Instant::now() + LINK;
        let mut waiting = self.lock_sign_ins()?;
        while waiting.len() >= WAITING {
            let Some(oldest) = waiting.iter().min_by_key(|(_, p)| p.expires).map(|(c, _)| c.clone()) else { break };
            waiting.remove(&oldest);
        }
        waiting.insert(code.clone(), Pending { account: account.into(), sign_in, expires });
        Ok(
            json!({"link": format!("{}/whoop/connect/{code}", self.url), "expires_at": when(now() + LINK.as_secs() as i64),
            "connected": self.whoop_at(account).connected()?}),
        )
    }

    /// Whether the account's WHOOP is connected, or the server has no WHOOP app.
    pub fn whoop_status(&self, account: &str) -> Result<&'static str, Error> {
        Ok(match (&self.whoop, self.whoop_at(account).connected()?) {
            (None, _) => "not_offered",
            (Some(_), true) => "connected",
            (Some(_), false) => "not_connected",
        })
    }

    fn lock_sign_ins(&self) -> Result<std::sync::MutexGuard<'_, std::collections::HashMap<String, Pending>>, Error> {
        self.sign_ins.lock().map_err(|_| Error::Store("the WHOOP sign-ins lock was poisoned".into()))
    }

    /// Import WHOOP for `account` soon.
    fn queue_import(&self, account: &str) {
        if let Ok(mut queued) = self.imports.lock() {
            queued.insert(account.to_string());
        }
        self.nudge.notify_one();
    }

    fn next_import(&self) -> Option<String> {
        self.imports.lock().ok()?.pop_first()
    }

    fn import_whoop(&self, account: &str) {
        let home = Home::named(&self.root, account);
        let result = home.open(false).and_then(|mut store| self.whoop_at(account).import(&mut store, None));
        match result {
            Ok(out) => tracing::info!(%account, written = %out["written"], "imported WHOOP"),
            Err(e) => tracing::warn!(%account, "WHOOP import failed: {}", plain_text(&e.to_string(), 300)),
        }
    }
}

impl Pending {
    fn live(&self) -> bool {
        self.expires > Instant::now()
    }
}

/// Import WHOOP for every connected account each hour, and for one that just connected, one at a time so the
/// server's WHOOP app stays under WHOOP's limit.
pub async fn import(host: Arc<Host>) {
    let mut hourly = tokio::time::interval(EVERY);
    hourly.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = hourly.tick() => {
                for account in profiles(&host.root) {
                    if host.whoop_at(&account).connected().unwrap_or(false) {
                        host.queue_import(&account);
                    }
                }
            }
            _ = host.nudge.notified() => {}
        }
        while let Some(account) = host.next_import() {
            let host = host.clone();
            let _ = tokio::task::spawn_blocking(move || host.import_whoop(&account)).await;
        }
    }
}

const TITLE: &str = "Connect WHOOP";
const GONE: &str = "This link was used or has expired. Ask for a new one from the byobot app.";

/// The page a link opens: which account WHOOP is about to connect to, and the way on to WHOOP's sign-in.
pub async fn ask(State(host): State<Arc<Host>>, Path(code): Path<String>) -> Response {
    let (Some(app), Ok(waiting)) = (&host.whoop, host.lock_sign_ins()) else {
        return message(StatusCode::NOT_FOUND, TITLE, GONE);
    };
    let Some(pending) = waiting.get(&code).filter(|p| p.live()) else {
        return message(StatusCode::NOT_FOUND, TITLE, GONE);
    };
    let to = host.whoop_at(&pending.account).sign_in_page(app, &pending.sign_in);
    let body = format!(
        "<p>This connects your WHOOP to the byobot account <strong>{}</strong> on {}, which then imports your \
         recovery, sleep, strain and workouts each hour.</p><p>If that isn't your account, close this page.</p>\
         <p><a class=\"button\" href=\"{}\">Continue to WHOOP</a></p>",
        escape(&pending.account),
        escape(&host.url),
        escape(&to)
    );
    page(StatusCode::OK, TITLE, &body)
}

/// Where WHOOP's sign-in sends the person back, with the link's code as its state: WHOOP's code is traded for
/// tokens kept for the link's account, once.
pub async fn callback(State(host): State<Arc<Host>>, RawQuery(query): RawQuery) -> Response {
    let fields = parse(query.as_deref().unwrap_or_default());
    let field = |k: &str| fields.iter().find(|(f, _)| f == k).map(|(_, v)| v.clone());
    let pending = match host.lock_sign_ins() {
        Ok(mut waiting) => field("state").and_then(|s| waiting.remove(&s)).filter(Pending::live),
        Err(e) => return refusal(&e),
    };
    let (Some(pending), Some(app)) = (pending, host.whoop.as_ref()) else {
        return message(StatusCode::NOT_FOUND, TITLE, GONE);
    };
    let Some(code) = field("code") else {
        let why = field("error_description").or_else(|| field("error")).unwrap_or_default();
        let text = format!("WHOOP didn't connect: {}. Ask for a new link to try again.", plain_text(&why, 200));
        return message(StatusCode::OK, TITLE, &text);
    };
    let (account, connecting, app) = (pending.account.clone(), host.clone(), app.clone());
    let done = tokio::task::spawn_blocking(move || {
        connecting.whoop_at(&pending.account).finish(&app, &pending.sign_in, &code)
    })
    .await;
    match done {
        Ok(Ok(_)) => {
            host.queue_import(&account);
            let text = format!(
                "WHOOP is connected to {account}. Its data shows in byobot within a few minutes. You can close this \
                 page."
            );
            message(StatusCode::OK, "WHOOP is connected", &text)
        }
        Ok(Err(e)) => {
            tracing::warn!(%account, "connecting WHOOP failed: {}", plain_text(&e.to_string(), 300));
            message(
                StatusCode::BAD_GATEWAY,
                TITLE,
                "byobot couldn't finish connecting WHOOP. Ask for a new link to try again.",
            )
        }
        Err(_) => refusal(&Error::Store("the WHOOP sign-in stopped".into())),
    }
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use serde_json::json;

    use super::*;
    use crate::credentials::Credentials;
    use crate::whoop::App;
    use crate::whoop::tests::{StandIn, ok, whoop};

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
        let mut host = Host::new(dir.clone(), "https://byobot.example.com", app).unwrap();
        let w = Arc::new(StandIn::new(reply));
        let at = w.clone();
        host.whoop_at = Box::new(move |d| whoop(d, &at));
        Home::named(&dir, "guest").open(true).unwrap();
        Test(Arc::new(host), dir, w)
    }

    async fn text(response: Response) -> (StatusCode, String) {
        let status = response.status();
        (status, String::from_utf8(to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec()).unwrap())
    }

    fn code(link: &Value) -> String {
        link["link"].as_str().unwrap().strip_prefix("https://byobot.example.com/whoop/connect/").unwrap().into()
    }

    #[tokio::test]
    async fn a_link_connects_whoop_to_its_own_account_once() {
        let t = host(true);
        assert_eq!(t.0.whoop_status("guest").unwrap(), "not_connected");
        let link = t.0.connect_whoop("guest").unwrap();
        assert_eq!(link["connected"], false);
        let code = code(&link);

        let (status, page) = text(ask(State(t.0.clone()), Path(code.clone())).await).await;
        assert_eq!(status, StatusCode::OK);
        assert!(page.contains("<strong>guest</strong>"), "{page}");
        assert!(page.contains(&format!("{}/auth?", t.2.url)) && page.contains(&format!("state={code}")), "{page}");
        assert!(page.contains("redirect_uri=https%3A%2F%2Fbyobot.example.com%2Fwhoop%2Fcallback"), "{page}");

        let wrong = callback(State(t.0.clone()), RawQuery(Some("code=c1&state=guessed".into()))).await;
        assert_eq!(wrong.status(), StatusCode::NOT_FOUND);
        assert!(t.2.seen().is_empty());

        let query = RawQuery(Some(format!("code=c1&state={code}")));
        let (status, page) = text(callback(State(t.0.clone()), query).await).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        assert!(page.contains("WHOOP is connected to guest"), "{page}");
        let posted = &t.2.seen()[0];
        assert!(posted.contains("code=c1") && posted.contains("code_verifier="), "{posted}");
        let kept = Credentials::in_file(&Home::named(&t.1, "guest").dir, "whoop").load().unwrap().unwrap();
        assert_eq!((kept["client_id"].clone(), kept["refresh_token"].clone()), (json!("app"), json!("r1")));
        assert_eq!(t.0.whoop_status("guest").unwrap(), "connected");
        assert_eq!(t.0.next_import().as_deref(), Some("guest"), "imported right away");

        let again = callback(State(t.0.clone()), RawQuery(Some(format!("code=c1&state={code}")))).await;
        assert_eq!(again.status(), StatusCode::NOT_FOUND, "a link works once");
        assert_eq!(ask(State(t.0.clone()), Path(code)).await.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn a_refused_or_late_sign_in_keeps_nothing() {
        let t = host(true);
        let refused = code(&t.0.connect_whoop("guest").unwrap());
        let query = RawQuery(Some(format!("error=access_denied&error_description=No&state={refused}")));
        let (status, page) = text(callback(State(t.0.clone()), query).await).await;
        assert_eq!(status, StatusCode::OK);
        assert!(page.contains("connect: No."), "{page}");

        let late = code(&t.0.connect_whoop("guest").unwrap());
        t.0.lock_sign_ins().unwrap().get_mut(&late).unwrap().expires = Instant::now();
        assert_eq!(ask(State(t.0.clone()), Path(late.clone())).await.status(), StatusCode::NOT_FOUND);
        let query = RawQuery(Some(format!("code=c1&state={late}")));
        assert_eq!(callback(State(t.0.clone()), query).await.status(), StatusCode::NOT_FOUND);
        assert!(t.2.seen().is_empty());
        assert_eq!(t.0.whoop_status("guest").unwrap(), "not_connected");
    }

    #[tokio::test]
    async fn every_connected_account_is_imported_without_being_asked() {
        let t = host_at(true, |_, target, _| match target.starts_with("/v2/") {
            true => ok(json!({"records": [], "next_token": null})),
            false => (404, "", String::new()),
        });
        let tokens = json!({"client_id": "app", "client_secret": "secret", "access_token": "a1",
            "refresh_token": "r1", "expires_at": now() + 3600});
        Credentials::in_file(&Home::named(&t.1, "guest").dir, "whoop").save(&tokens).unwrap();
        Home::named(&t.1, "guest_2").open(true).unwrap();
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
    fn links_wait_in_a_bounded_list() {
        let t = host(true);
        let first = code(&t.0.connect_whoop("guest").unwrap());
        for _ in 0..WAITING {
            t.0.connect_whoop("guest").unwrap();
        }
        let waiting = t.0.lock_sign_ins().unwrap();
        assert_eq!(waiting.len(), WAITING);
        assert!(!waiting.contains_key(&first), "the oldest makes room");
    }

    #[test]
    fn a_server_without_a_whoop_app_says_so() {
        let t = host(false);
        assert_eq!(t.0.whoop_status("guest").unwrap(), "not_offered");
        let e = t.0.connect_whoop("guest").unwrap_err();
        assert!(e.to_string().contains("isn't set up for WHOOP"), "{e}");
    }
}
