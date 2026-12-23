//! What the server answers where. Everything past sign-in needs an access token, which reaches only its own
//! account's store.

use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::Router;
use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, Path, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use byobot_core::error::Error;
use byobot_core::table::{self, plain_text};
use http_body_util::Limited;
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use serde_json::{Map, Value, json};
use tracing::Instrument;

use super::accounts::Access;
use super::{Host, Served, TOOLS, oauth, whoop};
use crate::commands;
use crate::mcp::{self, Reach, read_only};
use crate::owner::{Owner, WAITING};

/// The largest body a signed-in request may send, and one that isn't signed in yet.
const BODY: usize = WAITING;
/// The largest body of a signed-in request that doesn't say how large its body is.
const UNSIZED: usize = 512 << 10;
const SMALL: usize = 64 << 10;
/// How long one request may take before it gets an answer. A write already handed to its store still finishes.
const DEADLINE: Duration = Duration::from_secs(30);

pub fn router(host: Arc<Host>) -> Router {
    let mcp_service = StreamableHttpService::new(
        || Ok(mcp::Server::hosted()),
        Arc::new(NeverSessionManager::default()),
        mcp_config(&host),
    );
    let open = Router::new()
        .route("/", get(front))
        .route("/.well-known/oauth-protected-resource", get(oauth::resource))
        .route("/.well-known/oauth-protected-resource/mcp", get(oauth::resource))
        .route("/.well-known/oauth-authorization-server", get(oauth::server))
        .route("/oauth/register", post(oauth::register))
        .route("/oauth/authorize", get(oauth::ask).post(oauth::answer))
        .route("/oauth/token", post(oauth::token))
        .route("/oauth/revoke", post(oauth::revoke))
        .route("/invite/{code}", get(oauth::invite).post(oauth::accept))
        .route("/whoop/connect/{code}", get(whoop::ask).post(whoop::go))
        .route("/whoop/callback", get(whoop::callback))
        .route("/api/openapi.json", get(openapi))
        .layer(DefaultBodyLimit::max(SMALL));
    let signed_in = Router::new()
        .route("/sync", post(sync_with))
        .route("/account", get(account))
        .route("/account/invite", post(invite))
        .route("/account/whoop/disconnect", post(disconnect_whoop))
        .route("/api/{name}", post(api))
        .route_service("/mcp", mcp_service)
        .layer(DefaultBodyLimit::disable())
        .layer(middleware::from_fn_with_state(host.clone(), sign_in));
    Router::new().merge(open).merge(signed_in).layer(middleware::from_fn(deadline)).with_state(host)
}

fn mcp_config(host: &Host) -> StreamableHttpServerConfig {
    let (scheme, authority) = host.url.split_once("://").unwrap_or_default();
    let name = authority.rsplit_once(':').filter(|(_, p)| p.parse::<u16>().is_ok()).map_or(authority, |(h, _)| h);
    let origin = match (name == authority, scheme) {
        (false, _) => host.url.clone(),
        (true, "http") => format!("{}:80", host.url),
        (true, _) => format!("{}:443", host.url),
    };
    let mut config = StreamableHttpServerConfig::default();
    config.legacy_session_mode = false;
    config.json_response = true;
    config.allowed_hosts = vec![name.into(), authority.into()];
    config.allowed_origins = vec![origin];
    config.enforce_origin_validation()
}

/// Only a live access token gets past here, and no request from another site, so a page someone visits can't use
/// a token their browser holds. The body isn't read until both pass and there's room for it.
async fn sign_in(State(host): State<Arc<Host>>, request: Request, next: Next) -> Response {
    let path = request.uri().path().to_string();
    match admit(&host, request) {
        Ok((request, account)) => {
            let owner = request.extensions().get::<Reach>().map(|r| r.owner.clone());
            let response = next.run(request).instrument(tracing::error_span!("request", %account, %path)).await;
            match owner {
                Some(owner) => until_sent(owner, response).await,
                None => response,
            }
        }
        Err(mut refused) => {
            // The unread body leaves the connection unusable, so the client mustn't reuse it.
            refused.headers_mut().insert(header::CONNECTION, HeaderValue::from_static("close"));
            refused
        }
    }
}

/// `response`, counted against its account until the client has taken it.
async fn until_sent(owner: Owner, response: Response) -> Response {
    let (head, body) = response.into_parts();
    let sent = axum::body::to_bytes(body, usize::MAX).await.map_err(|e| Error::Store(format!("the answer: {e}")));
    match sent.and_then(|body| owner.answered(body)) {
        Ok(body) => Response::from_parts(head, Body::from(body)),
        Err(e) => refusal(&e),
    }
}

/// The request with what it may reach, and its account.
fn admit(host: &Arc<Host>, mut request: Request) -> Result<(Request, String), Response> {
    if let Some(origin) = request.headers().get(header::ORIGIN)
        && origin.as_bytes() != host.url.as_bytes()
    {
        return Err(refusal(&Error::Forbidden("requests from other sites are refused".into())));
    }
    let token = request
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer ").or_else(|| v.strip_prefix("bearer ")))
        .map(|t| t.trim().to_string());
    let caller = match token.map(|t| host.accounts(|a| a.caller(&t))).transpose() {
        Ok(caller) => caller.flatten(),
        Err(e) => return Err(refusal(&e)),
    };
    let Some(caller) = caller else {
        let challenge = format!(
            "Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource\", scope=\"read write\"",
            host.url
        );
        let mut response = refusal(&Error::Forbidden("sign in first".into()));
        *response.status_mut() = StatusCode::UNAUTHORIZED;
        if let Ok(value) = HeaderValue::from_str(&challenge) {
            response.headers_mut().insert(header::WWW_AUTHENTICATE, value);
        }
        return Err(response);
    };
    let length = request.headers().get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()?.parse::<usize>().ok());
    if length.is_some_and(|n| n > BODY) {
        let mut response = refusal(&Error::Invalid(format!("a request body is at most {} MiB", BODY >> 20)));
        *response.status_mut() = StatusCode::PAYLOAD_TOO_LARGE;
        return Err(response);
    }
    let size = length.unwrap_or(UNSIZED);
    let actor = json!({"kind": "agent", "id": plain_text(&caller.app, 100)});
    let account = caller.account.clone();
    request.extensions_mut().insert(Reach {
        owner: host.store(&caller.account).and_then(|s| s.admit(size)).map_err(|e| refusal(&e))?,
        actor: Some(actor),
        write: caller.access >= Access::Write,
        served: Some(Served { host: host.clone(), caller }),
    });
    let body = std::mem::take(request.body_mut());
    *request.body_mut() = Body::new(Limited::new(body, size));
    Ok((request, account))
}

async fn deadline(request: Request, next: Next) -> Response {
    match tokio::time::timeout(DEADLINE, next.run(request)).await {
        Ok(response) => response,
        Err(_) => {
            let mut response = refusal(&Error::Conflict("the server took too long; try again".into()));
            *response.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
            response
        }
    }
}

/// One sync exchange with a phone, as the table runs it. Only an app approved to keep a copy of the
/// logbook syncs, since what it pushes can say anyone wrote it.
async fn sync_with(request: Request) -> Response {
    let Some(reach) = request.extensions().get::<Reach>().cloned() else {
        return refusal(&Error::Store("the request wasn't signed in".into()));
    };
    let syncs = reach.served.as_ref().is_some_and(|s| s.caller.access == Access::Sync);
    let sent = match body_json(request).await {
        Ok(v) => v,
        Err(e) => return refusal(&e),
    };
    if !syncs {
        return refusal(&Error::Forbidden("this app wasn't approved to keep a copy of the logbook".into()));
    }
    answer(reach.owner.run(move |store| table::serve(store, &sent, table::BATCH)).await)
}

/// What the byobot app shows about its account: whether it is the admin, and its WHOOP.
async fn account(request: Request) -> Response {
    let Some(served) = request.extensions().get::<Reach>().and_then(|r| r.served.clone()) else {
        return refusal(&Error::Store("the request wasn't signed in".into()));
    };
    let account = served.caller.account.clone();
    answer(blocking(move || served.host.account(&account)).await)
}

/// The admin invites a person from the byobot app: `{"account": name}` makes the account and answers the link
/// that sets its password, as `byobot account invite` does.
async fn invite(request: Request) -> Response {
    let Some(served) = request.extensions().get::<Reach>().and_then(|r| r.served.clone()) else {
        return refusal(&Error::Store("the request wasn't signed in".into()));
    };
    let sent = match body_json(request).await {
        Ok(v) => v,
        Err(e) => return refusal(&e),
    };
    let account = sent["account"].as_str().unwrap_or_default().to_string();
    let Served { host, caller } = served;
    answer(blocking(move || host.invite(&caller.account, caller.access, &account)).await)
}

/// The byobot app disconnects its account's WHOOP, as `byobot disconnect whoop` does.
async fn disconnect_whoop(request: Request) -> Response {
    let Some(served) = request.extensions().get::<Reach>().and_then(|r| r.served.clone()) else {
        return refusal(&Error::Store("the request wasn't signed in".into()));
    };
    if let Err(e) = body_json(request).await {
        return refusal(&e);
    }
    let Served { host, caller } = served;
    answer(blocking(move || host.disconnect_whoop(&caller.account, caller.access)).await)
}

/// `f` on a blocking thread.
async fn blocking(f: impl FnOnce() -> Result<Value, Error> + Send + 'static) -> Result<Value, Error> {
    tokio::task::spawn_blocking(f).await.unwrap_or_else(|_| Err(Error::Store("the request stopped".into())))
}

/// A command from the table, or one only the server answers, as over MCP: `POST /api/<tool name>` with its
/// arguments as a JSON object.
async fn api(Path(name): Path<String>, request: Request) -> Response {
    let Some(reach) = request.extensions().get::<Reach>().cloned() else {
        return refusal(&Error::Store("the request wasn't signed in".into()));
    };
    let args = match body_json(request).await {
        Ok(Value::Object(args)) => args,
        Ok(Value::Null) => Map::new(),
        Ok(_) => return refusal(&Error::Invalid("send the arguments as a JSON object".into())),
        Err(e) => return refusal(&e),
    };
    if let Some(served) = reach.served.clone()
        && let Some(t) = TOOLS.iter().find(|t| t.name == name)
    {
        return answer(blocking(move || t.call(&served, &args)).await);
    }
    let Some(c) = commands::for_agents(true).find(|c| c.tool() == name) else {
        return refusal(&Error::NotFound(format!("no command {}", plain_text(&name, 60))));
    };
    if c.writes && !reach.write {
        return refusal(&read_only());
    }
    let Some(actor) = reach.actor.clone() else {
        return refusal(&Error::Store("a signed-in app has no actor".into()));
    };
    answer(reach.owner.run(move |store| c.run(store, &actor, args)).await)
}

/// The HTTP API's commands as OpenAPI, for tools that read it.
async fn openapi(State(host): State<Arc<Host>>) -> Json<Value> {
    let mut paths = Map::new();
    for c in commands::for_agents(true) {
        let mut operation = json!({
            "operationId": c.tool(),
            "summary": c.summary,
            "requestBody": {"content": {"application/json": {"schema": c.input_schema()}}},
            "responses": {
                "200": {"description": "The answer", "content": {"application/json": {}}},
                "default": {"description": "An error: {error, message, details?}"},
            },
        });
        if !c.description.is_empty() {
            operation["description"] = c.description.into();
        }
        paths.insert(format!("/api/{}", c.tool()), json!({"post": operation}));
    }
    for t in &TOOLS {
        let operation = json!({
            "operationId": t.name,
            "summary": t.summary,
            "requestBody": {"content": {"application/json": {"schema": super::Tool::input_schema()}}},
            "responses": {
                "200": {"description": "The answer", "content": {"application/json": {}}},
                "default": {"description": "An error: {error, message, details?}"},
            },
        });
        paths.insert(format!("/api/{}", t.name), json!({"post": operation}));
    }
    let url = &host.url;
    Json(json!({
        "openapi": "3.1.0",
        "info": {"title": "byobot", "version": env!("CARGO_PKG_VERSION")},
        "servers": [{"url": url}],
        "paths": paths,
        "components": {"securitySchemes": {"oauth": {"type": "oauth2", "flows": {"authorizationCode": {
            "authorizationUrl": format!("{url}/oauth/authorize"),
            "tokenUrl": format!("{url}/oauth/token"),
            "scopes": {"read": "Read the logbook", "write": "Make changes"},
        }}}}},
        "security": [{"oauth": ["read"]}],
    }))
}

async fn front(State(host): State<Arc<Host>>) -> Response {
    let body = format!(
        "<p>To use it, enter <strong>{}</strong> as your server in the byobot app.</p>\
         <p>To connect an AI assistant, give it this address: <strong>{}/mcp</strong></p>",
        super::pages::escape(host.url.trim_start_matches("https://")),
        super::pages::escape(&host.url)
    );
    super::pages::page(StatusCode::OK, "This is a byobot server", &body)
}

/// A signed-in request's body. Read before any refusal, so the client can reuse the connection.
async fn body_json(request: Request) -> Result<Value, Error> {
    let bytes: Bytes = axum::body::to_bytes(request.into_body(), usize::MAX).await.map_err(|_| {
        let (most, unsized_most) = (BODY >> 20, UNSIZED >> 10);
        Error::Invalid(format!("a request body is at most {most} MiB, or {unsized_most} KiB without a Content-Length"))
    })?;
    if bytes.is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_slice(&bytes).map_err(|e| Error::Invalid(format!("the body isn't JSON: {e}")))
}

fn answer(result: Result<Value, Error>) -> Response {
    match result {
        Ok(out) => Json(out).into_response(),
        Err(e) => refusal(&e),
    }
}

/// An error as every byobot caller gets it, with its HTTP status. A fault in the server itself keeps its text in
/// the server's log.
pub fn refusal(e: &Error) -> Response {
    let mut body = e.to_json();
    let status = match body["error"].as_str().unwrap_or_default() {
        "invalid" => StatusCode::BAD_REQUEST,
        "forbidden" => StatusCode::FORBIDDEN,
        "not_found" => StatusCode::NOT_FOUND,
        "conflict" => StatusCode::CONFLICT,
        "busy" => StatusCode::SERVICE_UNAVAILABLE,
        "upstream" => StatusCode::BAD_GATEWAY,
        _ => {
            tracing::error!("{}", plain_text(&e.to_string(), 500));
            body["message"] = "something went wrong on the server; its log says what".into();
            StatusCode::INTERNAL_SERVER_ERROR
        }
    };
    (status, Json(body)).into_response()
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderName;
    use data_encoding::BASE64URL_NOPAD;
    use sha2::{Digest, Sha256};

    use super::super::accounts::App;
    use super::*;

    /// A server's state in a fresh home, removed when dropped.
    struct Test(Arc<Host>, std::path::PathBuf);

    impl Drop for Test {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.1);
        }
    }

    /// A host and an access token for an app approved for `access`.
    fn signed_in(access: Access) -> (Test, String) {
        let dir = std::env::temp_dir().join(format!("byobot-routes-{}", super::super::accounts::secret().unwrap()));
        let host = Arc::new(Host::new(dir.clone(), "https://byobot.example.com", None).unwrap());
        let verifier = "a-verifier-of-at-least-forty-three-characters-long";
        let challenge = BASE64URL_NOPAD.encode(&Sha256::digest(verifier.as_bytes()));
        let back = "http://127.0.0.1:9/cb";
        let tokens = host
            .accounts(|a| {
                a.set_password("guest", "hash")?;
                let app = App { name: "Example coach".into(), redirect_uris: vec![back.into()], confidential: false };
                let (id, _) = a.register(&app)?;
                let code = a.approve("guest", "hash", &id, access, &challenge, back)?;
                a.exchange(&code, &id, verifier, None)
            })
            .unwrap();
        (Test(host, dir), tokens["access_token"].as_str().unwrap().to_string())
    }

    fn request(headers: &[(HeaderName, &str)]) -> Request {
        let mut r = Request::new(Body::empty());
        for (name, value) in headers {
            r.headers_mut().insert(name, HeaderValue::from_str(value).unwrap());
        }
        r
    }

    #[test]
    fn assistants_are_let_in_from_the_servers_own_address_and_port() {
        let (test, _) = signed_in(Access::Read);
        let config = mcp_config(&test.0);
        assert_eq!(config.allowed_hosts, ["byobot.example.com", "byobot.example.com"]);
        assert_eq!(config.allowed_origins, ["https://byobot.example.com:443"]);
    }

    #[test]
    fn a_live_token_from_this_site_is_admitted_with_its_reach() {
        let (test, token) = signed_in(Access::Read);
        let host = &test.0;
        let (admitted, account) =
            admit(host, request(&[(header::AUTHORIZATION, &format!("bearer  {token} "))])).unwrap();
        assert_eq!(account, "guest");
        let reach = admitted.extensions().get::<Reach>().unwrap();
        assert_eq!(reach.served.as_ref().unwrap().caller.access, Access::Read);
        assert!(!reach.write);
        assert_eq!(reach.actor, Some(json!({"kind": "agent", "id": "Example coach"})));
        drop(admitted);

        let bearer = format!("Bearer {token}");
        let own = [(header::AUTHORIZATION, bearer.as_str()), (header::ORIGIN, "https://byobot.example.com")];
        assert!(admit(host, request(&own)).is_ok());
        let largest = BODY.to_string();
        assert!(admit(host, request(&[(header::AUTHORIZATION, &bearer), (header::CONTENT_LENGTH, &largest)])).is_ok());
        let over = (BODY + 1).to_string();
        let refused = admit(host, request(&[(header::AUTHORIZATION, &bearer), (header::CONTENT_LENGTH, &over)]));
        assert_eq!(refused.unwrap_err().status(), StatusCode::PAYLOAD_TOO_LARGE);
        let elsewhere = [(header::AUTHORIZATION, bearer.as_str()), (header::ORIGIN, "https://byobot.example.com.evil")];
        assert_eq!(admit(host, request(&elsewhere)).unwrap_err().status(), StatusCode::FORBIDDEN);
        for unsigned in [&[][..], &[(header::AUTHORIZATION, "Basic abc")], &[(header::AUTHORIZATION, "Bearer abc")]] {
            let refused = admit(host, request(unsigned)).unwrap_err();
            assert_eq!(refused.status(), StatusCode::UNAUTHORIZED);
            assert!(refused.headers()[header::WWW_AUTHENTICATE].to_str().unwrap().contains("resource_metadata"));
        }
    }

    #[test]
    fn write_and_sync_approvals_reach_writes() {
        for access in [Access::Write, Access::Sync] {
            let (test, token) = signed_in(access);
            let (admitted, _) =
                admit(&test.0, request(&[(header::AUTHORIZATION, &format!("Bearer {token}"))])).unwrap();
            assert!(admitted.extensions().get::<Reach>().unwrap().write, "{access:?}");
        }
    }

    #[tokio::test]
    async fn each_error_has_its_status_and_a_fault_keeps_its_text_in_the_log() {
        for (e, status) in [
            (Error::Invalid("x".into()), StatusCode::BAD_REQUEST),
            (Error::Forbidden("x".into()), StatusCode::FORBIDDEN),
            (Error::NotFound("x".into()), StatusCode::NOT_FOUND),
            (Error::Conflict("x".into()), StatusCode::CONFLICT),
            (Error::Upstream("x".into()), StatusCode::BAD_GATEWAY),
            (
                Error::Sqlite(rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(5), None)),
                StatusCode::SERVICE_UNAVAILABLE,
            ),
            (Error::Store("a secret path".into()), StatusCode::INTERNAL_SERVER_ERROR),
        ] {
            assert_eq!(refusal(&e).status(), status, "{e}");
        }
        let body = refusal(&Error::Store("a secret path".into())).into_body();
        let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
        assert!(!String::from_utf8_lossy(&body).contains("secret"));
    }

    #[tokio::test]
    async fn the_front_page_says_what_to_enter_in_the_app_and_give_an_assistant() {
        let (test, _) = signed_in(Access::Read);
        let body = axum::body::to_bytes(front(State(test.0.clone())).await.into_body(), usize::MAX).await.unwrap();
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("<strong>byobot.example.com</strong> as your server"), "{text}");
        assert!(text.contains("<strong>https://byobot.example.com/mcp</strong>"), "{text}");
    }
}
