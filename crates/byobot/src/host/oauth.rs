//! OAuth 2.1 for every app that signs in: phones and assistants alike register (RFC 7591), send the person to the
//! sign-in page with a PKCE challenge, trade the code for tokens (RFC 6749, 7636, 8414, 9728) and sign out (RFC 7009).

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use byobot_core::error::Error;
use byobot_core::table::plain_text;
use data_encoding::BASE64;
use serde_json::{Value, json};

use super::Host;
use super::accounts::{Access, App, secret};
use super::pages::{escape, hidden, message, page};
use super::routes::refusal;
use super::signin;
use crate::urlencoded::{decode, form, parse};

const PARAMS: [&str; 8] = [
    "response_type",
    "client_id",
    "redirect_uri",
    "state",
    "code_challenge",
    "code_challenge_method",
    "scope",
    "resource",
];

/// How an app proves who it is at the token and revocation endpoints.
const AUTH_METHODS: [&str; 3] = ["none", "client_secret_post", "client_secret_basic"];

/// Where an assistant finds how to sign in (RFC 9728).
pub async fn resource(State(host): State<Arc<Host>>) -> Json<Value> {
    Json(json!({
        "resource": format!("{}/mcp", host.url),
        "authorization_servers": [host.url],
        "scopes_supported": ["read", "write"],
        "bearer_methods_supported": ["header"],
    }))
}

/// How to sign in (RFC 8414).
pub async fn server(State(host): State<Arc<Host>>) -> Json<Value> {
    let url = &host.url;
    Json(json!({
        "issuer": url,
        "authorization_endpoint": format!("{url}/oauth/authorize"),
        "token_endpoint": format!("{url}/oauth/token"),
        "registration_endpoint": format!("{url}/oauth/register"),
        "revocation_endpoint": format!("{url}/oauth/revoke"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code", "refresh_token"],
        "code_challenge_methods_supported": ["S256"],
        "token_endpoint_auth_methods_supported": AUTH_METHODS,
        "revocation_endpoint_auth_methods_supported": AUTH_METHODS,
        "scopes_supported": ["read", "write"],
        "authorization_response_iss_parameter_supported": true,
    }))
}

/// An app registers itself: its name, where to send people back, and whether it keeps a secret.
pub async fn register(State(host): State<Arc<Host>>, body: Bytes) -> Response {
    let refuse = |code: &str, why: &str| oauth_error(StatusCode::BAD_REQUEST, code, why);
    let Ok(Value::Object(asked)) = serde_json::from_slice::<Value>(&body) else {
        return refuse("invalid_client_metadata", "send the app's metadata as a JSON object");
    };
    let strings = |field: &str| -> Option<Result<Vec<String>, ()>> {
        asked
            .get(field)
            .map(|v| v.as_array().ok_or(())?.iter().map(|s| s.as_str().map(str::to_string).ok_or(())).collect())
    };
    let uris = match strings("redirect_uris") {
        Some(Ok(uris)) if (1..=10).contains(&uris.len()) => uris,
        _ => return refuse("invalid_redirect_uri", "send 1 to 10 redirect_uris"),
    };
    if let Some(bad) = uris.iter().find(|u| !redirect_allowed(u)) {
        let why = format!("{} isn't https, http to this machine, or an app's own scheme", plain_text(bad, 100));
        return refuse("invalid_redirect_uri", &why);
    }
    for (field, allowed) in
        [("grant_types", &["authorization_code", "refresh_token"][..]), ("response_types", &["code"])]
    {
        match strings(field) {
            None => {}
            Some(Ok(given)) if given.iter().all(|g| allowed.contains(&g.as_str())) => {}
            _ => return refuse("invalid_client_metadata", &format!("{field} may only hold {}", allowed.join(" and "))),
        }
    }
    let method = asked.get("token_endpoint_auth_method").map_or(Some("client_secret_basic"), Value::as_str);
    let confidential = match method {
        Some("none") => false,
        Some("client_secret_post" | "client_secret_basic") => true,
        _ => {
            return refuse(
                "invalid_client_metadata",
                "token_endpoint_auth_method is none, client_secret_post or client_secret_basic",
            );
        }
    };
    let name = asked.get("client_name").and_then(Value::as_str).map(|n| plain_text(n, 100)).unwrap_or_default();
    let name = if name.is_empty() { "an app".to_string() } else { name };
    let app = App { name: name.clone(), redirect_uris: uris.clone(), confidential };
    match host.accounts(|a| a.register(&app)) {
        Ok((id, secret)) => {
            let mut out = json!({
                "client_id": id,
                "client_id_issued_at": super::accounts::now(),
                "client_name": name,
                "redirect_uris": uris,
                "grant_types": ["authorization_code", "refresh_token"],
                "response_types": ["code"],
                "token_endpoint_auth_method": method,
            });
            if let Some(secret) = secret {
                out["client_secret"] = secret.into();
                out["client_secret_expires_at"] = 0.into();
            }
            (StatusCode::CREATED, no_store(), Json(out)).into_response()
        }
        Err(e) => refusal(&e),
    }
}

/// An authorization request, checked.
struct Asked {
    app_id: String,
    app: App,
    redirect: String,
    state: Option<String>,
    challenge: String,
    access: Access,
    fields: Vec<(String, String)>,
}

/// A refused authorization request. An unknown app or return address only ever gets a page; any other mistake goes
/// back to the app, but only once the person has answered (RFC 9700 4.11.2).
enum Refused {
    Page(Response),
    App { redirect: String, state: Option<String>, error: &'static str, why: &'static str },
}

impl Refused {
    /// The refusal shown to the person, as `GET /oauth/authorize` answers it.
    fn shown(self) -> Response {
        match self {
            Refused::Page(response) => response,
            Refused::App { why, .. } => stopped(&format!(
                "This app asked to connect in a way byobot doesn't accept, so nothing was shared. Try again from \
                 the app. If it keeps happening, tell the app's makers: {why}."
            )),
        }
    }

    /// The refusal sent back to the app, as the sign-in page's answer gets it.
    fn sent(self, host: &Host) -> Response {
        match self {
            Refused::Page(response) => response,
            Refused::App { redirect, state, error, why } => {
                back_to(host, &redirect, &state, &[("error", error), ("error_description", why)])
            }
        }
    }
}

/// Check an authorization request.
fn asked(host: &Host, given: &HashMap<String, String>) -> Result<Asked, Refused> {
    let field = |k: &str| given.get(k).filter(|v| !v.is_empty()).cloned();
    let app_id = field("client_id").unwrap_or_default();
    let app = match host.accounts(|a| a.app(&app_id)) {
        Ok(Some(app)) => app,
        Ok(None) => {
            return Err(Refused::Page(stopped("byobot doesn't recognize this app. Start again from the app.")));
        }
        Err(e) => return Err(Refused::Page(refusal(&e))),
    };
    let redirect = match field("redirect_uri") {
        Some(r) if app.redirect_uris.contains(&r) => r,
        None if app.redirect_uris.len() == 1 => app.redirect_uris[0].clone(),
        _ => {
            let why =
                "This app asked to send you somewhere it didn't set up, so byobot stopped here. Nothing was shared.";
            return Err(Refused::Page(stopped(why)));
        }
    };
    let state = field("state");
    let back = |error, why| Err(Refused::App { redirect: redirect.clone(), state: state.clone(), error, why });
    if field("response_type").as_deref() != Some("code") {
        return back("unsupported_response_type", "only response_type=code is supported");
    }
    let challenge = field("code_challenge").unwrap_or_default();
    let base64url = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if field("code_challenge_method").as_deref() != Some("S256")
        || challenge.len() != 43
        || !challenge.chars().all(base64url)
    {
        return back("invalid_request", "send a PKCE code_challenge with code_challenge_method=S256");
    }
    if let Some(r) = field("resource")
        && !ours(host, &r)
    {
        return back("invalid_target", "the resource isn't this server");
    }
    let scope = field("scope").unwrap_or_default();
    let scopes: Vec<&str> = scope.split(' ').filter(|s| !s.is_empty()).collect();
    if !scopes.iter().all(|s| ["read", "write", "sync"].contains(s)) {
        return back("invalid_scope", "the scopes are read, write and sync");
    }
    let access = match () {
        _ if scopes.contains(&"sync") => Access::Sync,
        _ if scopes == ["read"] => Access::Read,
        _ => Access::Write,
    };
    if access == Access::Sync && !app.native() {
        return back(
            "invalid_scope",
            "only an app that returns to its own scheme, as byobot for iPhone does, may sync",
        );
    }
    let fields = PARAMS.iter().filter_map(|k| field(k).map(|v| (k.to_string(), v))).collect::<Vec<_>>();
    Ok(Asked { app_id, app, redirect, state, challenge, access, fields })
}

/// The sign-in page, for `GET /oauth/authorize`.
pub async fn ask(State(host): State<Arc<Host>>, RawQuery(query): RawQuery) -> Response {
    let given = match unique(&query.unwrap_or_default()) {
        Ok(g) => g,
        Err(why) => return stopped(&format!("The link to this page isn't right: {why}. Start again from the app.")),
    };
    match asked(&host, &given) {
        Ok(a) => sign_in(&a, StatusCode::OK, "", if a.access == Access::Sync { Access::Sync } else { Access::Read }),
        Err(refused) => refused.shown(),
    }
}

/// The sign-in page's answer, for `POST /oauth/authorize`.
pub async fn answer(State(host): State<Arc<Host>>, body: Bytes) -> Response {
    let given = match unique(&String::from_utf8_lossy(&body)) {
        Ok(g) => g,
        Err(why) => return stopped(&format!("The link to this page isn't right: {why}. Start again from the app.")),
    };
    let a = match asked(&host, &given) {
        Ok(a) => a,
        Err(refused) => return refused.sent(&host),
    };
    if given.get("decision").map(String::as_str) != Some("allow") {
        return back_to(
            &host,
            &a.redirect,
            &a.state,
            &[("error", "access_denied"), ("error_description", "not allowed")],
        );
    }
    let account = given.get("account").map(|s| s.trim().to_string()).unwrap_or_default();
    let password = given.get("password").cloned().unwrap_or_default();
    let access = match a.access {
        Access::Sync => Access::Sync,
        _ if given.get("changes").is_some_and(|v| v == "on") => Access::Write,
        _ => Access::Read,
    };
    if !crate::home::valid_profile(&account) {
        return sign_in(&a, StatusCode::UNAUTHORIZED, "That username or password isn't right.", access);
    }
    if !host.tries.start(&account) {
        return sign_in(
            &a,
            StatusCode::TOO_MANY_REQUESTS,
            "Too many wrong tries for this username. Wait 15 minutes, then try again.",
            access,
        );
    }
    let kept = match host.accounts(|x| x.password(&account)) {
        Ok(kept) => kept,
        Err(e) => return refusal(&e),
    };
    let known = kept.is_some();
    let right = signin::hashing(move || {
        let hash = kept.as_deref().or(stand_in().ok())?;
        signin::matches(hash, &password).then_some(kept).flatten()
    })
    .await
    .flatten();
    let Some(checked) = right else {
        match known {
            true => tracing::warn!(%account, app = %a.app.name, "wrong password"),
            false => tracing::warn!(app = %a.app.name, "wrong username, not shown since it may be a password"),
        }
        return sign_in(&a, StatusCode::UNAUTHORIZED, "That username or password isn't right.", access);
    };
    match host.accounts(|x| x.approve(&account, &checked, &a.app_id, access, &a.challenge, &a.redirect)) {
        Ok(code) => {
            host.tries.right(&account);
            tracing::warn!(%account, app = %a.app.name, access = access.name(), "approved an app");
            back_to(&host, &a.redirect, &a.state, &[("code", &code)])
        }
        Err(Error::Forbidden(_)) => {
            sign_in(&a, StatusCode::UNAUTHORIZED, "That username or password isn't right.", access)
        }
        Err(e) => refusal(&e),
    }
}

/// A hash of a random password to check against when the account has none, so a wrong account takes as long as a
/// wrong password.
fn stand_in() -> Result<&'static str, Error> {
    static HASH: OnceLock<Result<String, String>> = OnceLock::new();
    match HASH.get_or_init(|| {
        let bits = secret().map_err(|e| e.to_string())?;
        signin::hash(&bits).map_err(|e| e.to_string())
    }) {
        Ok(hash) => Ok(hash.as_str()),
        Err(e) => Err(Error::Store(e.clone())),
    }
}

fn sign_in(a: &Asked, status: StatusCode, wrong: &str, access: Access) -> Response {
    let wrong = if wrong.is_empty() { String::new() } else { format!("<p class=\"wrong\">{}</p>", escape(wrong)) };
    let checked = if access == Access::Write { " checked" } else { "" };
    let (title, ask, changes, button) = match access {
        Access::Sync => (
            "Sign in to byobot".to_string(),
            format!(
                "<p>{} will keep a copy of your whole logbook. It can change anything in it as you.</p>",
                escape(&a.app.name)
            ),
            String::new(),
            "Sign in",
        ),
        _ => (
            format!("Connect {} to your byobot?", a.app.name),
            "<p>It will be able to read your logbook.</p>".to_string(),
            format!(
                "<p><label><input type=\"checkbox\" name=\"changes\" value=\"on\"{checked}> Also let it make \
                 changes</label></p>"
            ),
            "Allow",
        ),
    };
    let back = back(&a.redirect);
    let body = format!(
        "{ask}<p>Afterwards you'll go back to {back}.</p><p>Go on only if you just started this yourself. If someone \
         sent you here press Cancel.</p>{wrong}<form method=\"post\" action=\"/oauth/authorize\">{fields}\
         <label>Username<input name=\"account\" autocomplete=\"username\" autocapitalize=\"none\" required>\
         </label><label>Password<input type=\"password\" name=\"password\" autocomplete=\"current-password\" \
         required></label>{changes}<p><button name=\"decision\" value=\"allow\">{button}</button>\
         <button name=\"decision\" value=\"deny\" formnovalidate>Cancel</button></p></form>",
        fields = hidden(&a.fields),
    );
    page(status, &title, &body)
}

/// Where an app sends people back to, as HTML: the one sign that a link came from who it says.
fn back(redirect: &str) -> String {
    let (scheme, rest) = redirect.split_once(':').unwrap_or((redirect, ""));
    let site = rest.trim_start_matches('/').split(['/', '?']).next().unwrap_or_default();
    match scheme {
        "https" => format!("<strong>{}</strong>", escape(site)),
        "http" => format!("an app on this computer at <strong>{}</strong>", escape(site)),
        _ => format!("the app that opens <strong>{}</strong> links", escape(scheme)),
    }
}

/// A page for a sign-in that can't go on.
fn stopped(text: &str) -> Response {
    message(StatusCode::BAD_REQUEST, "Something went wrong", text)
}

/// Send the person back to the app with `fields`, the request's state and who answered (RFC 9207).
fn back_to(host: &Host, redirect: &str, state: &Option<String>, fields: &[(&str, &str)]) -> Response {
    let mut all = fields.to_vec();
    if let Some(s) = state {
        all.push(("state", s));
    }
    all.push(("iss", &host.url));
    let join = if redirect.contains('?') { '&' } else { '?' };
    let to = format!("{redirect}{join}{}", form(&all));
    match HeaderValue::from_str(&to) {
        Ok(location) => (StatusCode::SEE_OTHER, [(header::LOCATION, location)], no_store()).into_response(),
        Err(_) => stopped("byobot couldn't send you back to the app. Nothing was shared."),
    }
}

/// An app trades a code, or a refresh token, for tokens.
pub async fn token(State(host): State<Arc<Host>>, headers: HeaderMap, body: Bytes) -> Response {
    let given = match unique(&String::from_utf8_lossy(&body)) {
        Ok(g) => g,
        Err(why) => return oauth_error(StatusCode::BAD_REQUEST, "invalid_request", &why),
    };
    let field = |k: &str| given.get(k).map(String::as_str).filter(|v| !v.is_empty());
    let id = match client(&host, &headers, &given) {
        Ok(id) => id,
        Err(response) => return response,
    };
    if let Some(r) = field("resource")
        && !ours(&host, r)
    {
        return oauth_error(StatusCode::BAD_REQUEST, "invalid_target", "the resource isn't this server");
    }
    let issued = match field("grant_type") {
        Some("authorization_code") => match (field("code"), field("code_verifier")) {
            (Some(code), Some(verifier)) => host.accounts(|a| a.exchange(code, &id, verifier, field("redirect_uri"))),
            _ => return oauth_error(StatusCode::BAD_REQUEST, "invalid_request", "send the code and its code_verifier"),
        },
        Some("refresh_token") => match field("refresh_token") {
            Some(token) => host.accounts(|a| a.refresh(token, &id)),
            None => return oauth_error(StatusCode::BAD_REQUEST, "invalid_request", "send the refresh_token"),
        },
        _ => {
            let why = "grant_type is authorization_code or refresh_token";
            return oauth_error(StatusCode::BAD_REQUEST, "unsupported_grant_type", why);
        }
    };
    match issued {
        Ok(tokens) => (no_store(), Json(tokens)).into_response(),
        Err(Error::Forbidden(m)) => {
            let why = m.strip_prefix("invalid_grant: ").unwrap_or(&m);
            oauth_error(StatusCode::BAD_REQUEST, "invalid_grant", why)
        }
        Err(e) => refusal(&e),
    }
}

/// An app signs out (RFC 7009): the approval behind a token it holds ends.
pub async fn revoke(State(host): State<Arc<Host>>, headers: HeaderMap, body: Bytes) -> Response {
    let given = match unique(&String::from_utf8_lossy(&body)) {
        Ok(g) => g,
        Err(why) => return oauth_error(StatusCode::BAD_REQUEST, "invalid_request", &why),
    };
    let id = match client(&host, &headers, &given) {
        Ok(id) => id,
        Err(response) => return response,
    };
    let Some(token) = given.get("token").filter(|t| !t.is_empty()) else {
        return oauth_error(StatusCode::BAD_REQUEST, "invalid_request", "send the token");
    };
    match host.accounts(|a| a.sign_out(token, &id)) {
        Ok(()) => (no_store(), StatusCode::OK).into_response(),
        Err(e) => refusal(&e),
    }
}

/// The app a token or revocation request comes from, once a confidential one proved its secret.
fn client(host: &Host, headers: &HeaderMap, given: &HashMap<String, String>) -> Result<String, Response> {
    let field = |k: &str| given.get(k).filter(|v| !v.is_empty()).cloned();
    let (id, secret) = match basic(headers) {
        Some((id, secret)) => (id, Some(secret)),
        None => (field("client_id").unwrap_or_default(), field("client_secret")),
    };
    let unknown =
        || oauth_error(StatusCode::UNAUTHORIZED, "invalid_client", "the app isn't known or its secret is wrong");
    let app = match host.accounts(|a| a.app(&id)) {
        Ok(Some(app)) => app,
        Ok(None) => return Err(unknown()),
        Err(e) => return Err(refusal(&e)),
    };
    if app.confidential {
        let Some(secret) = secret else { return Err(unknown()) };
        match host.accounts(|a| a.app_secret_is(&id, &secret)) {
            Ok(true) => {}
            Ok(false) => return Err(unknown()),
            Err(e) => return Err(refusal(&e)),
        }
    }
    Ok(id)
}

/// The invite page: set the password an invite is for.
pub async fn invite(State(host): State<Arc<Host>>, Path(code): Path<String>) -> Response {
    match host.accounts(|a| a.invited(&code)) {
        Ok(Some((account, resets))) => password_form(&account, resets, ""),
        Ok(None) => invite_gone(),
        Err(e) => refusal(&e),
    }
}

pub async fn accept(State(host): State<Arc<Host>>, Path(code): Path<String>, body: Bytes) -> Response {
    let given = match unique(&String::from_utf8_lossy(&body)) {
        Ok(g) => g,
        Err(why) => {
            return message(
                StatusCode::BAD_REQUEST,
                "Something went wrong",
                &format!("This form came back wrong: {why}. Open your invite link again."),
            );
        }
    };
    let (account, resets) = match host.accounts(|a| a.invited(&code)) {
        Ok(Some(invited)) => invited,
        Ok(None) => {
            return invite_gone();
        }
        Err(e) => return refusal(&e),
    };
    let (password, again) = (given.get("password").cloned().unwrap_or_default(), given.get("again"));
    if Some(&password) != again {
        return password_form(&account, resets, "The two passwords don't match. Type them again.");
    }
    let hashed = match signin::hashing(move || signin::hash(&password)).await {
        Some(Ok(h)) => h,
        Some(Err(Error::Invalid(_))) => {
            let why = format!("Use a password of {} to {} characters.", signin::SHORTEST, signin::LONGEST);
            return password_form(&account, resets, &why);
        }
        Some(Err(e)) => return refusal(&e),
        None => return refusal(&Error::Store("can't hash the password".into())),
    };
    match host.accounts(|a| a.accept(&code, &hashed)) {
        Ok(account) => {
            host.tries.right(&account);
            let body = format!(
                "<p>In the byobot app, enter <strong>{}</strong> as your server and sign in as <strong>{}</strong>.</p>\
                 <p>To connect an AI assistant, give it this address: <strong>{}/mcp</strong></p>",
                escape(host.url.trim_start_matches("https://")),
                escape(&account),
                escape(&host.url)
            );
            page(StatusCode::OK, "You're all set", &body)
        }
        Err(Error::NotFound(_)) => invite_gone(),
        Err(e) => refusal(&e),
    }
}

fn password_form(account: &str, resets: bool, wrong: &str) -> Response {
    let wrong = if wrong.is_empty() { String::new() } else { format!("<p class=\"wrong\">{}</p>", escape(wrong)) };
    let account = escape(account);
    let (title, ask) = if resets {
        (
            "Choose a new password",
            format!(
                "This link resets the password of <strong>{account}</strong>. Every app signed in as {account} is \
                 signed out. The link works once, for a day."
            ),
        )
    } else {
        (
            "Choose a password",
            format!(
                "You're invited to byobot with the username <strong>{account}</strong>. Choose a password to finish. \
                 This link works once, for 7 days."
            ),
        )
    };
    let body = format!(
        "<p>{ask}</p>{wrong}<form method=\"post\"><input autocomplete=\"username\" \
         value=\"{account}\" hidden><label>Password, at least {} characters<input type=\"password\" name=\"password\" \
         autocomplete=\"new-password\" minlength=\"{}\" required></label><label>Password again<input \
         type=\"password\" name=\"again\" autocomplete=\"new-password\" required></label>\
         <p><button>Save password</button></p></form>",
        signin::SHORTEST,
        signin::SHORTEST,
    );
    page(StatusCode::OK, title, &body)
}

fn invite_gone() -> Response {
    message(
        StatusCode::NOT_FOUND,
        "This link can't be used",
        "It was already used, it expired or a newer one replaced it. Ask the person who sent it for a new one.",
    )
}

/// A redirect URI an app may register: https, http to this machine, or the app's own scheme (RFC 8252).
fn redirect_allowed(uri: &str) -> bool {
    if uri.len() > 2000 || uri.chars().any(|c| c.is_control() || c.is_whitespace() || c == '#') {
        return false;
    }
    let Some((scheme, rest)) = uri.split_once(':') else { return false };
    let scheme_ok = scheme.starts_with(|c: char| c.is_ascii_lowercase())
        && scheme.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "+.-".contains(c));
    if !scheme_ok || rest.is_empty() {
        return false;
    }
    match scheme {
        "https" | "http" => {
            let Ok(parsed) = uri.parse::<axum::http::Uri>() else { return false };
            let Some(host) = parsed.host().filter(|h| !h.is_empty()) else { return false };
            let ip_ok = !host.starts_with('[') || host.trim_matches(['[', ']']).parse::<std::net::Ipv6Addr>().is_ok();
            let authority = parsed.authority().map_or("", |a| a.as_str());
            let port_ok = authority.rsplit_once(':').is_none_or(|(_, p)| p.contains(']') || p.parse::<u16>().is_ok());
            !authority.contains('@')
                && ip_ok
                && port_ok
                && (scheme == "https" || ["localhost", "127.0.0.1", "[::1]", "::1"].contains(&host))
        }
        _ => scheme.contains('.'),
    }
}

fn ours(host: &Host, resource: &str) -> bool {
    let r = resource.trim_end_matches('/');
    r == host.url || r == format!("{}/mcp", host.url)
}

/// A form's fields; a field given twice is refused.
fn unique(text: &str) -> Result<HashMap<String, String>, String> {
    let mut out = HashMap::new();
    for (k, v) in parse(text) {
        if out.insert(k.clone(), v).is_some() {
            return Err(format!("{} was given twice", plain_text(&k, 40)));
        }
    }
    Ok(out)
}

/// The app's id and secret from `Authorization: Basic` (RFC 6749 2.3.1).
fn basic(headers: &HeaderMap) -> Option<(String, String)> {
    let value = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let encoded = value.strip_prefix("Basic ").or_else(|| value.strip_prefix("basic "))?;
    let decoded = String::from_utf8(BASE64.decode(encoded.trim().as_bytes()).ok()?).ok()?;
    let (id, secret) = decoded.split_once(':')?;
    Some((decode(id), decode(secret)))
}

fn oauth_error(status: StatusCode, code: &str, why: &str) -> Response {
    let mut response = (status, no_store(), Json(json!({"error": code, "error_description": why}))).into_response();
    if status == StatusCode::UNAUTHORIZED {
        response.headers_mut().insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Basic"));
    }
    response
}

fn no_store() -> [(header::HeaderName, HeaderValue); 2] {
    [
        (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        (header::PRAGMA, HeaderValue::from_static("no-cache")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://byobot.example.com";
    const BACK: &str = "http://127.0.0.1:9/cb";
    const VERIFIER: &str = "a-verifier-of-at-least-forty-three-characters-long";

    /// A server's state in a fresh home, removed when dropped.
    struct Test(Arc<Host>, std::path::PathBuf);

    impl Drop for Test {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.1);
        }
    }

    fn host() -> Test {
        let dir = std::env::temp_dir().join(format!("byobot-oauth-{}", secret().unwrap()));
        Test(Arc::new(Host::new(dir.clone(), URL, None).unwrap()), dir)
    }

    async fn read(response: Response) -> (StatusCode, HeaderMap, String) {
        let (parts, body) = response.into_parts();
        let bytes = axum::body::to_bytes(body, usize::MAX).await.unwrap();
        (parts.status, parts.headers, String::from_utf8(bytes.to_vec()).unwrap())
    }

    async fn json_of(response: Response) -> (StatusCode, Value) {
        let (status, _, text) = read(response).await;
        (status, serde_json::from_str(&text).unwrap())
    }

    async fn register_app(host: &Arc<Host>, metadata: Value) -> (StatusCode, Value) {
        json_of(register(State(host.clone()), Bytes::from(metadata.to_string())).await).await
    }

    fn challenge() -> String {
        use sha2::Digest;
        data_encoding::BASE64URL_NOPAD.encode(&sha2::Sha256::digest(VERIFIER.as_bytes()))
    }

    /// An authorization request's query for a public app, with `changes` applied.
    fn query(id: &str, changes: &[(&str, &str)]) -> String {
        let challenge = challenge();
        let mut fields = vec![
            ("client_id", id),
            ("redirect_uri", BACK),
            ("response_type", "code"),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
            ("state", "s1"),
        ];
        for (k, v) in changes {
            fields.retain(|(f, _)| f != k);
            if !v.is_empty() {
                fields.push((k, v));
            }
        }
        form(&fields)
    }

    /// Where the person is sent back to, and with what.
    fn location(headers: &HeaderMap) -> HashMap<String, String> {
        let to = headers[header::LOCATION].to_str().unwrap();
        assert!(to.starts_with(BACK), "{to}");
        parse(to.split_once('?').unwrap().1).into_iter().collect()
    }

    #[tokio::test]
    async fn registration_takes_only_what_the_server_supports() {
        let Test(host, _dir) = &host();
        let (status, app) = register_app(host, json!({"redirect_uris": [BACK]})).await;
        assert_eq!(status, StatusCode::CREATED);
        assert_eq!(app["client_name"], "an app");
        assert_eq!(app["token_endpoint_auth_method"], "client_secret_basic");
        assert!(app["client_secret"].is_string());
        let asked = json!({"redirect_uris": [BACK], "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code", "refresh_token"], "response_types": ["code"]});
        let (status, public) = register_app(host, asked).await;
        assert_eq!(status, StatusCode::CREATED);
        assert!(public.get("client_secret").is_none());

        let eleven: Vec<String> = (0..11).map(|n| format!("{BACK}{n}")).collect();
        for (metadata, error) in [
            (json!([BACK]), "invalid_client_metadata"),
            (json!({}), "invalid_redirect_uri"),
            (json!({"redirect_uris": []}), "invalid_redirect_uri"),
            (json!({"redirect_uris": eleven}), "invalid_redirect_uri"),
            (json!({"redirect_uris": [1]}), "invalid_redirect_uri"),
            (json!({"redirect_uris": ["http://assistant.example.com/cb"]}), "invalid_redirect_uri"),
            (json!({"redirect_uris": [BACK], "grant_types": ["client_credentials"]}), "invalid_client_metadata"),
            (json!({"redirect_uris": [BACK], "grant_types": "authorization_code"}), "invalid_client_metadata"),
            (json!({"redirect_uris": [BACK], "response_types": ["token"]}), "invalid_client_metadata"),
            (
                json!({"redirect_uris": [BACK], "token_endpoint_auth_method": "private_key_jwt"}),
                "invalid_client_metadata",
            ),
        ] {
            let (status, refused) = register_app(host, metadata.clone()).await;
            assert_eq!((status, refused["error"].as_str()), (StatusCode::BAD_REQUEST, Some(error)), "{metadata}");
        }
    }

    #[tokio::test]
    async fn a_mistaken_authorization_request_goes_back_to_the_app_only_once_answered() {
        let Test(host, _dir) = &host();
        let (_, app) = register_app(host, json!({"redirect_uris": [BACK], "token_endpoint_auth_method": "none"})).await;
        let id = app["client_id"].as_str().unwrap();
        let ask = |changes: &[(&str, &str)]| ask(State(host.clone()), RawQuery(Some(query(id, changes))));

        let (status, _, page) = read(ask(&[("redirect_uri", "")]).await).await;
        assert_eq!(status, StatusCode::OK, "the one registered address is the default");
        assert!(page.contains("Connect an app to your byobot?") && !page.contains("checked"), "{page}");
        assert!(page.contains("an app on this computer at <strong>127.0.0.1:9</strong>"), "{page}");
        assert!(page.contains("only if you just started this yourself"), "{page}");
        let (_, _, page) = read(ask(&[("scope", "read")]).await).await;
        assert!(!page.contains("checked") && page.contains("read your logbook"), "{page}");
        let (_, _, page) = read(ask(&[("resource", &format!("{URL}/mcp/"))]).await).await;
        assert!(page.contains("Connect an app"), "{page}");

        let wrong_length = &challenge()[1..];
        for (changes, error) in [
            (&[("response_type", "token")][..], "unsupported_response_type"),
            (&[("code_challenge_method", "plain")], "invalid_request"),
            (&[("code_challenge", "")], "invalid_request"),
            (&[("code_challenge", wrong_length)], "invalid_request"),
            (&[("code_challenge", &"*".repeat(43))], "invalid_request"),
            (&[("resource", "https://elsewhere.example.com")], "invalid_target"),
            (&[("scope", "read admin")], "invalid_scope"),
            (&[("scope", "read sync")], "invalid_scope"),
        ] {
            let (status, headers, page) = read(ask(changes).await).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{changes:?}");
            assert!(headers.get(header::LOCATION).is_none() && page.contains("doesn&#39;t accept"), "{changes:?}");
            let denied = format!("{}&decision=deny", query(id, changes));
            let (status, headers, _) = read(answer(State(host.clone()), Bytes::from(denied)).await).await;
            assert_eq!(status, StatusCode::SEE_OTHER, "{changes:?}");
            let back = location(&headers);
            assert_eq!(back.get("error").map(String::as_str), Some(error), "{changes:?}");
            assert_eq!((back["state"].as_str(), back["iss"].as_str()), ("s1", URL));
        }
        for changes in [&[("client_id", "unknown")][..], &[("redirect_uri", "http://127.0.0.1:9/other")]] {
            let (status, headers, _) = read(ask(changes).await).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "never sent anywhere: {changes:?}");
            assert!(headers.get(header::LOCATION).is_none());
        }
        let two = json!({"redirect_uris": [BACK, format!("{BACK}2")], "token_endpoint_auth_method": "none"});
        let (_, two) = register_app(host, two).await;
        let guess = query(two["client_id"].as_str().unwrap(), &[("redirect_uri", "")]);
        let (status, _, _) = read(super::ask(State(host.clone()), RawQuery(Some(guess))).await).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "no default between two addresses");
        let twice = format!("{}&state=s2", query(id, &[]));
        assert_eq!(read(super::ask(State(host.clone()), RawQuery(Some(twice))).await).await.0, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn only_an_app_on_its_own_scheme_may_sync() {
        let Test(host, _dir) = &host();
        let phone = "com.example.phone:/signin";
        for (uris, allowed) in
            [(vec![phone], true), (vec![BACK], false), (vec![phone, "https://assistant.example.com/cb"], false)]
        {
            let metadata = json!({"redirect_uris": uris, "token_endpoint_auth_method": "none"});
            let (_, app) = register_app(host, metadata).await;
            let asked = query(app["client_id"].as_str().unwrap(), &[("redirect_uri", uris[0]), ("scope", "sync")]);
            let (status, headers, page) = read(ask(State(host.clone()), RawQuery(Some(asked.clone()))).await).await;
            if allowed {
                assert!(
                    status == StatusCode::OK && page.contains("Sign in to byobot") && !page.contains("changes"),
                    "{page}"
                );
                assert!(page.contains("a copy of your whole logbook") && page.contains("change anything"), "{page}");
                assert!(page.contains("the app that opens <strong>com.example.phone</strong>"), "{page}");
                assert!(page.contains("only if you just started this yourself"), "{page}");
                let body = format!("{asked}&account=guest&password=correct+horse+battery&decision=allow");
                host.accounts(|a| a.set_password("guest", &signin::hash("correct horse battery")?)).unwrap();
                let (_, headers, _) = read(answer(State(host.clone()), Bytes::from(body)).await).await;
                let to = headers[header::LOCATION].to_str().unwrap();
                let code = parse(to.split_once('?').unwrap().1).into_iter().find(|(k, _)| k == "code").unwrap().1;
                let id = app["client_id"].as_str().unwrap();
                let trade = [
                    ("grant_type", "authorization_code"),
                    ("code", &code),
                    ("code_verifier", VERIFIER),
                    ("client_id", id),
                ];
                let (_, tokens) =
                    json_of(token(State(host.clone()), HeaderMap::new(), Bytes::from(form(&trade))).await).await;
                assert_eq!(tokens["scope"], "read write sync", "a whole copy needs no box ticked");
            } else {
                assert!(status == StatusCode::BAD_REQUEST && headers.get(header::LOCATION).is_none(), "{uris:?}");
                assert!(page.contains("may sync"), "{page}");
            }
        }
    }

    #[tokio::test]
    async fn a_wrong_password_keeps_what_the_person_ticked() {
        let Test(host, _dir) = &host();
        let (_, app) = register_app(host, json!({"redirect_uris": [BACK], "token_endpoint_auth_method": "none"})).await;
        let asked = query(app["client_id"].as_str().unwrap(), &[]);
        for (changes, ticked) in [("&changes=on", true), ("", false)] {
            let body = format!("{asked}&account=guest&password=wrong+password&decision=allow{changes}");
            let (status, _, page) = read(answer(State(host.clone()), Bytes::from(body)).await).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
            assert_eq!(page.contains("checked"), ticked, "{page}");
        }
    }

    #[tokio::test]
    async fn a_confidential_app_proves_its_secret_and_a_code_needs_its_verifier() {
        let Test(host, _dir) = &host();
        host.accounts(|a| a.set_password("guest", &signin::hash("correct horse battery")?)).unwrap();
        let (_, app) = register_app(host, json!({"redirect_uris": [BACK]})).await;
        let (id, secret) = (app["client_id"].as_str().unwrap(), app["client_secret"].as_str().unwrap());
        let allow = |extra: &[(&str, &str)]| {
            let mut body = format!("{}&account=guest&password=correct+horse+battery", query(id, &[]));
            for (k, v) in extra {
                body.push_str(&format!("&{}", form(&[(k, v)])));
            }
            answer(State(host.clone()), Bytes::from(body))
        };
        let (_, headers, _) = read(allow(&[("decision", "deny")]).await).await;
        assert_eq!(location(&headers)["error"], "access_denied");

        let (_, headers, _) = read(allow(&[("decision", "allow")]).await).await;
        let code = location(&headers)["code"].clone();
        let trade = |headers: HeaderMap, fields: &[(&str, &str)]| {
            token(State(host.clone()), headers, Bytes::from(form(fields)))
        };
        let grant = [("grant_type", "authorization_code"), ("code", code.as_str()), ("code_verifier", VERIFIER)];
        let (status, headers, text) =
            read(trade(HeaderMap::new(), &[&grant[..], &[("client_id", id)]].concat()).await).await;
        assert_eq!((status, headers[header::WWW_AUTHENTICATE].to_str().unwrap()), (StatusCode::UNAUTHORIZED, "Basic"));
        assert!(text.contains("invalid_client"), "{text}");
        let (status, _) = json_of(
            trade(HeaderMap::new(), &[&grant[..], &[("client_id", id), ("client_secret", "wrong")]].concat()).await,
        )
        .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);

        let mut basic = HeaderMap::new();
        let pair = BASE64.encode(format!("{id}:{secret}").as_bytes());
        basic.insert(header::AUTHORIZATION, HeaderValue::from_str(&format!("Basic {pair}")).unwrap());
        let (status, refused) = json_of(
            trade(basic.clone(), &[&grant[..], &[("resource", "https://elsewhere.example.com")]].concat()).await,
        )
        .await;
        assert_eq!((status, refused["error"].as_str()), (StatusCode::BAD_REQUEST, Some("invalid_target")));
        for (fields, error) in [
            (&[("grant_type", "password")][..], "unsupported_grant_type"),
            (&[("grant_type", "authorization_code"), ("code", "c")], "invalid_request"),
            (&[("grant_type", "refresh_token")], "invalid_request"),
        ] {
            let (status, refused) = json_of(trade(basic.clone(), fields).await).await;
            assert_eq!((status, refused["error"].as_str()), (StatusCode::BAD_REQUEST, Some(error)), "{fields:?}");
        }
        let wrong = [("grant_type", "authorization_code"), ("code", code.as_str()), ("code_verifier", "wrong")];
        let (status, refused) = json_of(trade(basic.clone(), &wrong).await).await;
        assert_eq!((status, refused["error"].as_str()), (StatusCode::BAD_REQUEST, Some("invalid_grant")));
        assert_eq!(json_of(trade(basic.clone(), &grant).await).await.1["error"], "invalid_grant", "spent");

        let (_, headers, _) = read(allow(&[("decision", "allow")]).await).await;
        let code = location(&headers)["code"].clone();
        let grant = [("grant_type", "authorization_code"), ("code", code.as_str()), ("code_verifier", VERIFIER)];
        let (status, headers, text) = read(trade(basic.clone(), &grant).await).await;
        assert_eq!(status, StatusCode::OK, "{text}");
        assert_eq!(headers[header::CACHE_CONTROL], "no-store");
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["scope"], "read");

        let (_, headers, _) = read(allow(&[("decision", "allow"), ("changes", "on")]).await).await;
        let code = location(&headers)["code"].clone();
        let grant = [("grant_type", "authorization_code"), ("code", code.as_str()), ("code_verifier", VERIFIER)];
        assert_eq!(json_of(trade(basic, &grant).await).await.1["scope"], "read write");
    }

    #[tokio::test]
    async fn an_invite_sets_a_password_that_was_typed_the_same_twice() {
        let Test(host, _dir) = &host();
        let code = host.accounts(|a| a.invite("guest")).unwrap().code;
        let open = |code: &str| invite(State(host.clone()), Path(code.to_string()));
        let set = |code: &str, fields: &[(&str, &str)]| {
            accept(State(host.clone()), Path(code.to_string()), Bytes::from(form(fields)))
        };
        let (status, _, text) = read(open(&code).await).await;
        assert!(
            status == StatusCode::OK && text.contains("username <strong>guest</strong>") && text.contains("7 days")
        );
        assert_eq!(read(open("unknown").await).await.0, StatusCode::NOT_FOUND);

        let (_, _, text) = read(set(&code, &[("password", "correct horse battery"), ("again", "other")]).await).await;
        assert!(text.contains("don&#39;t match"), "{text}");
        let (_, _, text) = read(set(&code, &[("password", "short"), ("again", "short")]).await).await;
        assert!(text.contains("10 to 200 characters"), "{text}");
        assert_eq!(host.accounts(|a| a.password("guest")).unwrap(), None);

        let good = [("password", "correct horse battery"), ("again", "correct horse battery")];
        let (status, _, text) = read(set(&code, &good).await).await;
        assert!(status == StatusCode::OK && text.contains("all set"), "{text}");
        assert!(signin::matches(&host.accounts(|a| a.password("guest")).unwrap().unwrap(), "correct horse battery"));
        assert_eq!(read(set(&code, &good).await).await.0, StatusCode::NOT_FOUND, "used once");

        let code = host.accounts(|a| a.invite("guest")).unwrap().code;
        let (_, _, text) = read(open(&code).await).await;
        assert!(text.contains("resets the password of <strong>guest</strong>") && text.contains("for a day"), "{text}");
        assert!(!text.contains("invited"), "{text}");
    }

    #[test]
    fn an_unknown_account_is_checked_against_a_real_hash() {
        assert!(stand_in().unwrap().starts_with("$argon2id$"));
        assert_eq!(stand_in().unwrap(), stand_in().unwrap(), "made once");
    }

    #[test]
    fn apps_return_to_https_this_machine_or_their_own_scheme() {
        for ok in [
            "https://assistant.example.com/callback",
            "http://localhost:33418/callback",
            "http://127.0.0.1/cb",
            "http://[::1]:9/cb",
            "com.example.app:/oauth",
        ] {
            assert!(redirect_allowed(ok), "{ok}");
        }
        for bad in [
            "http://assistant.example.com/callback",
            "https://assistant.example.com/cb#frag",
            "https://assistant.example.com/c b",
            "https://assistant.example.com/c\r\nb",
            "https://[not-an-ip]/cb",
            "https://assistant.example.com:99999/cb",
            "https://user:pw@assistant.example.com/cb",
            "javascript:alert(1)",
            "app:/oauth",
            "https:",
            "no scheme",
            "1com.example.app:/oauth",
            "com_example.app:/oauth",
            "com.example.app:/o\u{7f}auth",
            "com.example.app:",
            &format!("https://assistant.example.com/{}", "a".repeat(1971)),
        ] {
            assert!(!redirect_allowed(bad), "{bad}");
        }
        assert!(redirect_allowed(&format!("https://assistant.example.com/{}", "a".repeat(1970))), "2000 characters");
    }

    #[test]
    fn the_page_always_says_where_people_go_back() {
        for (redirect, shown) in [
            ("https://assistant.example.com/cb?x=1", "<strong>assistant.example.com</strong>"),
            ("https://assistant.example.com?x=/cb", "<strong>assistant.example.com</strong>"),
            ("http://127.0.0.1:5000/cb", "an app on this computer at <strong>127.0.0.1:5000</strong>"),
            ("com.example.app://oauth", "the app that opens <strong>com.example.app</strong> links"),
        ] {
            assert_eq!(back(redirect), shown);
        }
    }
}
