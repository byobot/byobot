//! The pages a link opens to give someone their sign-in key: one shows the key to save, the next takes it back, which
//! proves it was saved. The server makes the key and keeps nothing that shows it. An invite's page offers the app first,
//! and its person picks a username before the key, and gives an email address on a server that asks for one. `keys` has
//! the steps.

use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, RawQuery, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use byobot_core::error::Error;
use data_encoding::HEXLOWER;
use serde_json::json;
use sha2::{Digest, Sha256};

use super::Host;
use super::accounts::{Gives, Link};
use super::oauth::unique;
use super::pages::{escape, message, page, shared_page};
use super::routes::{blocking, refusal};
use crate::urlencoded::form;

/// Where people get the byobot app: its page on TestFlight, or on the App Store once it's there.
pub struct AppLink(String);

const TESTFLIGHT: &str = "https://testflight.apple.com/";

impl AppLink {
    /// From the environment that `get` reads.
    pub fn from_settings(get: impl Fn(&str) -> Option<String>) -> Result<Option<AppLink>, Error> {
        let Some(link) = get("BYOBOT_APP_LINK") else { return Ok(None) };
        if ![TESTFLIGHT, "https://apps.apple.com/"].iter().any(|site| link.starts_with(site)) {
            return Err(Error::Invalid(format!(
                "BYOBOT_APP_LINK is the app's page on TestFlight or the App Store, such as {TESTFLIGHT}join/example"
            )));
        }
        Ok(Some(AppLink(link)))
    }
}

/// The app that opens this server's invites and saves its sign-in keys, as Apple names it: a team, then an app id.
pub struct AppId(String);

impl AppId {
    /// From the environment that `get` reads.
    pub fn from_settings(get: impl Fn(&str) -> Option<String>) -> Result<Option<AppId>, Error> {
        let Some(id) = get("BYOBOT_APP_ID") else { return Ok(None) };
        let part = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '.';
        if id.find('.') != Some(10) || !id.ends_with(|c: char| c.is_ascii_alphanumeric()) || !id.chars().all(part) {
            return Err(Error::Invalid(
                "BYOBOT_APP_ID is your Apple team and the app's id, such as ABCDE12345.com.example.byobot".into(),
            ));
        }
        Ok(Some(AppId(id)))
    }
}

/// What Apple reads to let that app open invites and save keys for this server.
pub async fn association(State(host): State<Arc<Host>>) -> Response {
    match &host.app_id {
        Some(AppId(id)) => {
            Json(json!({"applinks": {"details": [{"appIDs": [id], "components": [{"/": "/invite/*"}]}]},
            "webcredentials": {"apps": [id]}}))
            .into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// The page a link opens. Opening one changes nothing, so a preview of the link doesn't either. An invite offers the app,
/// and `?here` goes on without it.
pub async fn show(State(host): State<Arc<Host>>, Path(code): Path<String>, RawQuery(query): RawQuery) -> Response {
    match host.link(&code) {
        Ok(link) if link.gives == Gives::First && query.as_deref() != Some(HERE) => app_page(&host, &code),
        Ok(link) => first_page(&host, &link, &code, ""),
        Err(e) => refused(&e),
    }
}

const PICTURE: &[u8] = include_bytes!("invite.png");

/// The picture an invite shows as where it's shared.
pub async fn picture() -> Response {
    let headers = [(header::CONTENT_TYPE, "image/png"), (header::CACHE_CONTROL, "public, max-age=86400")];
    (headers, PICTURE).into_response()
}

/// The picture's address, a new one for each new picture, since whoever shows it keeps the one they have.
fn picture_address(host: &Host) -> String {
    format!("{}/invite.png?{}", host.url, HEXLOWER.encode(&Sha256::digest(PICTURE)[..8]))
}

const HERE: &str = "here";
const INVITED: &str = "You're invited to byobot";

/// Copies the invite as the person leaves for the app, all in the one tap a browser allows it in.
const COPY: &str = "document.querySelector('.get').addEventListener('click',e=>{\
    const s=document.createElement('span'),r=document.createRange(),w=getSelection();\
    s.textContent=e.currentTarget.dataset.invite;document.body.append(s);r.selectNodeContents(s);\
    w.removeAllRanges();w.addRange(r);document.execCommand('copy');w.removeAllRanges();s.remove()})";

/// An invite's first page: the app, with the invite copied on the way to it, or the invite in the app that's there.
fn app_page(host: &Host, code: &str) -> Response {
    let server = match host.accounts(|a| a.server_name()) {
        Ok(name) => name,
        Err(e) => return refusal(&e),
    };
    let invite = escape(&format!("{}/invite/{code}", host.url));
    let open = format!("io.github.byobot:/invite?{}", form(&[("link", &format!("{}/invite/{code}", host.url))]));
    let button =
        |to: &str, name: &str| format!("<a class=\"get\" href=\"{}\" data-invite=\"{invite}\">{name}</a>", escape(to));
    let quiet = |to: &str, name: &str| format!("<a class=\"quiet\" href=\"{}\">{name}</a>", escape(to));
    let have = quiet(&open, "I have the app");
    let get = match &host.app {
        Some(AppLink(to)) if to.starts_with(TESTFLIGHT) => {
            button(to, "Join the beta") + "<p>Opens TestFlight and copies your invite</p>" + &have
        }
        Some(AppLink(to)) => button(to, "Get byobot") + "<p>Opens the App Store and copies your invite</p>" + &have,
        None => button(&open, "Open byobot") + "<p>Copies your invite too</p>",
    };
    let body = get + &quiet(&format!("/invite/{code}?{HERE}"), "Join without an iPhone");
    let tag = |name: &str, value: &str| format!("<meta property=\"og:{name}\" content=\"{}\">", escape(value));
    let mut preview = tag("title", INVITED) + &tag("image", &picture_address(host));
    preview += "<meta name=\"twitter:card\" content=\"summary_large_image\">";
    if let Some(name) = server.filter(|name| !name.eq_ignore_ascii_case("byobot")) {
        preview += &(tag("site_name", &name) + &tag("description", &name));
    }
    shared_page(INVITED, &preview, &body, COPY)
}

/// The page that a link starts with, or starts again with.
fn first_page(host: &Host, link: &Link, code: &str, wrong: &str) -> Response {
    match link.gives {
        Gives::First if !link.fixed => username_page(link.username.as_deref().unwrap_or_default(), wrong),
        Gives::First => named(host, link, code),
        Gives::Fresh => whose_page(link, wrong),
        Gives::Again => new_key(host, link, code, "", ""),
    }
}

/// The page after an invite has its username.
fn named(host: &Host, link: &Link, code: &str) -> Response {
    if host.asks.is_some() { email_page("", "") } else { new_key(host, link, code, "", "") }
}

fn picked(host: &Host, link: &Link, code: &str, name: &str) -> Response {
    match host.pick(code, link, name) {
        Ok((username, None)) => named(host, &Link { username: Some(username), ..link.clone() }, code),
        Ok((username, Some(like))) => username_page(&username, &format!("Someone has this one. {like} is free.")),
        Err(e @ (Error::Invalid(_) | Error::Conflict(_) | Error::Busy(_))) => username_page(name, &sentence(&e)),
        Err(e) => refusal(&e),
    }
}

fn new_key(host: &Host, link: &Link, code: &str, current: &str, email: &str) -> Response {
    match host.new_key(link, code, current, email) {
        Ok((key, made)) => key_page(link, &key, &made),
        Err(e @ Error::Forbidden(_)) => whose_page(link, &sentence(&e)),
        Err(e @ Error::Invalid(_)) if link.username.is_some() => email_page(email, &sentence(&e)),
        Err(e @ Error::Invalid(_)) => first_page(host, link, code, &sentence(&e)),
        Err(e) => refusal(&e),
    }
}

fn sentence(e: &Error) -> String {
    let text = e.to_string();
    let mut rest = text.chars();
    rest.next().map_or_else(String::new, |c| format!("{}{}.", c.to_uppercase(), rest.as_str()))
}

/// An answer from a link's page. A key that was saved from the first page is asked for once more, and once it comes back
/// it's the account's.
pub async fn take(State(host): State<Arc<Host>>, Path(code): Path<String>, body: Bytes) -> Response {
    let given = unique(&String::from_utf8_lossy(&body)).unwrap_or_default();
    let text = |name: &str| given.get(name).map_or("", String::as_str);
    let link = match host.link(&code) {
        Ok(link) => link,
        Err(e) => return refused(&e),
    };
    match (text("step"), link.gives) {
        ("username", Gives::First) => picked(&host, &link, &code, text("username")),
        ("email", Gives::First) => new_key(&host, &link, &code, "", text("email")),
        ("start", Gives::Fresh) => new_key(&host, &link, &code, text("password"), ""),
        ("saved", _) if link.username.is_some() => proof_page(&link, text("made"), &code, ""),
        ("finish", _) => {
            let (made, filled) = (text("made").to_string(), text("password").to_string());
            let (finishing, given, about) = (host.clone(), link.clone(), code.clone());
            let field = made.clone();
            match blocking(move || finishing.finish(&given, &about, &made, &filled)).await {
                Ok(()) => done(&host, &link),
                Err(e @ Error::Invalid(_)) if link.username.is_some() => {
                    proof_page(&link, &field, &code, &sentence(&e))
                }
                Err(e @ (Error::Invalid(_) | Error::Conflict(_))) => first_page(&host, &link, &code, &sentence(&e)),
                Err(e) => refused(&e),
            }
        }
        _ => first_page(&host, &link, &code, ""),
    }
}

fn username(link: &Link) -> String {
    let account = escape(link.username.as_deref().unwrap_or_default());
    format!("<label>Username<input name=\"account\" autocomplete=\"username\" value=\"{account}\" readonly></label>")
}

fn username_page(typed: &str, wrong: &str) -> Response {
    let body = format!(
        "{wrong}<form method=\"post\"><label>Username<input name=\"username\" autocomplete=\"username\" \
         autocapitalize=\"none\" autocorrect=\"off\" spellcheck=\"false\" maxlength=\"40\" value=\"{typed}\" required>\
         </label><p><button name=\"step\" value=\"username\">Continue</button></p></form>",
        wrong = wrong_line(wrong),
        typed = escape(typed),
    );
    page(StatusCode::OK, "Pick a username", &body)
}

fn email_page(typed: &str, wrong: &str) -> Response {
    let body = format!(
        "{wrong}<form method=\"post\"><label>Email<input type=\"email\" name=\"email\" autocomplete=\"email\" \
         maxlength=\"254\" value=\"{typed}\" required></label><p><button name=\"step\" value=\"email\">Continue\
         </button></p></form>",
        wrong = wrong_line(wrong),
        typed = escape(typed),
    );
    page(StatusCode::OK, "What's your email?", &body)
}

/// Before a fresh start: only who holds the sign-in key locks everyone out, not just anyone with the phone.
fn whose_page(link: &Link, wrong: &str) -> Response {
    let body = format!(
        "<p>This signs out every phone and app, disconnects WHOOP and gives you a new sign-in key. Your logbook stays \
         whole.</p>{wrong}<form method=\"post\">{username}<label>Your sign-in key<input type=\"password\" \
         name=\"password\" autocomplete=\"current-password\" required></label><p><button name=\"step\" \
         value=\"start\">Continue</button></p></form>",
        wrong = wrong_line(wrong),
        username = username(link),
    );
    page(StatusCode::OK, "Lock everyone out", &body)
}

fn wrong_line(wrong: &str) -> String {
    if wrong.is_empty() { String::new() } else { format!("<p class=\"wrong\">{}</p>", escape(wrong)) }
}

fn key_page(link: &Link, key: &str, field: &str) -> Response {
    let account = escape(link.username.as_deref().unwrap_or_default());
    let (title, why) = match link.gives {
        Gives::First => (
            "This key is yours",
            format!("It opens <strong>{account}</strong>'s logbook. You need it to sign in on a new phone."),
        ),
        Gives::Again => (
            "Save your new sign-in key",
            format!(
                "This key opens <strong>{account}</strong>'s logbook from now on. The old one works for 7 more days, so \
                 if someone else may have it, use Lock everyone out and start fresh instead."
            ),
        ),
        Gives::Fresh => (
            "Lock everyone out",
            format!(
                "This is a new key to <strong>{account}</strong>'s logbook. Once you finish, the old key stops working, \
                 every phone and app is signed out and WHOOP is disconnected."
            ),
        ),
    };
    let body = format!(
        "<p>{why}</p><p class=\"key\">{key}</p><p>Save it in your password manager. Nobody can get it back for you, not \
         even whoever runs this server.</p><form method=\"post\">{username}<label>Sign-in key<input type=\"password\" \
         name=\"password\" autocomplete=\"new-password\" value=\"{key}\" required></label><input type=\"hidden\" \
         name=\"made\" value=\"{field}\"><p><button name=\"step\" value=\"saved\">I saved it</button></p></form><p>If \
         nothing offers to save it, open this page in Safari or Chrome instead of inside another app, or write the key \
         down.</p>",
        username = username(link),
    );
    page(StatusCode::OK, title, &body)
}

fn proof_page(link: &Link, field: &str, code: &str, wrong: &str) -> Response {
    let body = format!(
        "<p>Fill in the key you just saved, to make sure you have it.</p>{wrong}<form method=\"post\">{username}\
         <label>Sign-in key<input type=\"password\" name=\"password\" autocomplete=\"current-password\" required>\
         </label><input type=\"hidden\" name=\"made\" value=\"{field}\"><p><button name=\"step\" value=\"finish\">Finish\
         </button></p></form><a class=\"quiet\" href=\"/invite/{code}?{HERE}\">I didn't save it</a>",
        username = username(link),
        wrong = wrong_line(wrong),
        field = escape(field),
        code = escape(code),
    );
    page(StatusCode::OK, "Check your sign-in key", &body)
}

fn done(host: &Host, link: &Link) -> Response {
    let server = escape(host.url.trim_start_matches("https://"));
    let (account, url) = (escape(link.username.as_deref().unwrap_or_default()), escape(&host.url));
    let body = match link.gives {
        Gives::Again => {
            "<p>Your new sign-in key works now. You stay signed in everywhere. If you lose the new key, the \
                         old one still signs you in for 7 days.</p>"
                .to_string()
        }
        _ => format!(
            "<p>In the byobot app, enter <strong>{server}</strong> as your server and sign in as \
             <strong>{account}</strong>.</p><p>To connect an AI assistant, give it this address: \
             <strong>{url}/mcp</strong></p>"
        ),
    };
    page(StatusCode::OK, "You're all set", &body)
}

/// A link that opens nothing gets a page that says so.
fn refused(e: &Error) -> Response {
    if !matches!(e, Error::NotFound(_)) {
        return refusal(e);
    }
    message(
        StatusCode::NOT_FOUND,
        "This link can't be used",
        "It was already used, it expired or a newer one replaced it. If you didn't use it yourself, tell whoever sent \
         it: someone else may have.",
    )
}
