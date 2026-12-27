//! The pages a link opens to give someone their sign-in key: one shows the key to save, the next takes it back, which
//! proves it was saved. The server makes the key and keeps nothing that shows it. An invite asks for an email address
//! first on a server that wants one. `keys` has the steps.

use std::collections::HashMap;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, RawQuery, State};
use axum::http::StatusCode;
use axum::response::Response;
use byobot_core::error::Error;

use super::Host;
use super::accounts::{Gives, Link};
use super::email::Address;
use super::keys::Next;
use super::oauth::unique;
use super::pages::{escape, message, page, page_with};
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

/// The page a link opens. Each opening makes another key and only the one that's finished counts, so a preview of the
/// link changes nothing. An invite offers the app first, and `?here` goes on without it.
pub async fn show(State(host): State<Arc<Host>>, Path(code): Path<String>, RawQuery(query): RawQuery) -> Response {
    match (host.link(&code), &host.app) {
        (Ok(link), Some(app)) if link.gives == Gives::First && query.as_deref() != Some(HERE) => {
            app_page(&host, app, &code)
        }
        (Ok(link), _) => standing(&host, &link, &code, ""),
        (Err(e), _) => refused(&e),
    }
}

const HERE: &str = "here";

/// Copies the invite as the person leaves for the app, all in the one tap a browser allows it in.
const COPY: &str = "document.querySelector('.get').addEventListener('click',e=>{\
    const s=document.createElement('span'),r=document.createRange(),w=getSelection();\
    s.textContent=e.currentTarget.dataset.invite;document.body.append(s);r.selectNodeContents(s);\
    w.removeAllRanges();w.addRange(r);document.execCommand('copy');w.removeAllRanges();s.remove()})";

/// An invite's first page: the app, with the invite copied on the way to it.
fn app_page(host: &Host, app: &AppLink, code: &str) -> Response {
    let invite = format!("{}/invite/{code}", host.url);
    let (about, button) = match app.0.starts_with(TESTFLIGHT) {
        true => ("<p>Get the app from TestFlight. Apple asks you to install TestFlight first.</p>", "Join the beta"),
        false => ("", "Get the app"),
    };
    let body = format!(
        "{about}<p><a class=\"get\" href=\"{app}\" data-invite=\"{shown}\">{button}</a></p><p>This copies your \
         invite too. Paste it in the app.</p><p>Already have the app? <a href=\"io.github.byobot:/invite?{query}\">Open \
         my invite</a><br>No iPhone? <a href=\"/invite/{code}?{HERE}\">Join on this page</a></p>",
        app = escape(&app.0),
        shown = escape(&invite),
        query = form(&[("link", &invite)]),
        code = escape(code),
    );
    page_with(COPY, "You're invited to byobot", &body)
}

/// The page for where a link stands.
fn standing(host: &Host, link: &Link, code: &str, wrong: &str) -> Response {
    match host.next(link, code) {
        Ok(Next::Email) => email_page(link, wrong),
        Ok(Next::Code) => code_page(None, wrong),
        Ok(Next::Key) if link.gives == Gives::Fresh => whose_page(link, wrong),
        Ok(Next::Key) => new_key(host, link, code, ""),
        Err(e) => refusal(&e),
    }
}

fn new_key(host: &Host, link: &Link, code: &str, current: &str) -> Response {
    match host.new_key(link, code, current) {
        Ok((key, made)) => key_page(link, &key, &made),
        Err(e @ Error::Forbidden(_)) => whose_page(link, &sentence(&e)),
        Err(e) => refusal(&e),
    }
}

/// An answer from the pages that ask for an email address and its code.
async fn confirm(host: Arc<Host>, link: Link, code: String, step: &str, given: &HashMap<String, String>) -> Response {
    let text = |name: &str| given.get(name).cloned().unwrap_or_default();
    let (sending, about, account) = (host.clone(), code.clone(), link.account.clone());
    let (done, address) = match step {
        "email" => match Address::parse(&text("email")) {
            Ok(address) => {
                let to = address.clone();
                (blocking(move || sending.send_code(&about, &account, to)).await, Some(address))
            }
            Err(e) => (Err(e), None),
        },
        "again" => (blocking(move || sending.send_again(&about, &account)).await, None),
        "code" => (host.confirm(&code, &text("code")), None),
        _ => return email_page(&link, ""),
    };
    match done {
        Ok(()) if step == "code" => standing(&host, &link, &code, ""),
        Ok(()) => code_page(address.as_ref(), ""),
        Err(e @ (Error::Store(_) | Error::Sqlite(_))) => refusal(&e),
        Err(e) if step == "email" => email_page(&link, &sentence(&e)),
        Err(e) => standing(&host, &link, &code, &sentence(&e)),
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
    match (text("step"), link.gives, host.next(&link, &code)) {
        (_, _, Err(e)) => refusal(&e),
        (step @ ("email" | "code" | "again" | "other"), Gives::First, _) if host.asks.is_some() => {
            confirm(host, link, code, step, &given).await
        }
        ("start", Gives::Fresh, _) => new_key(&host, &link, &code, text("password")),
        ("saved", _, Ok(Next::Key)) => proof_page(&link, text("made"), &code, ""),
        ("finish", _, Ok(Next::Key)) => {
            let (made, filled) = (text("made").to_string(), text("password").to_string());
            let (finishing, given, about) = (host.clone(), link.clone(), code.clone());
            let field = made.clone();
            match blocking(move || finishing.finish(&given, &about, &made, &filled)).await {
                Ok(()) => done(&host, &link),
                Err(e @ Error::Invalid(_)) => proof_page(&link, &field, &code, &sentence(&e)),
                Err(Error::Conflict(_)) => standing(&host, &link, &code, ""),
                Err(e) => refused(&e),
            }
        }
        _ => standing(&host, &link, &code, ""),
    }
}

fn username(account: &str) -> String {
    let account = escape(account);
    format!("<label>Username<input name=\"account\" autocomplete=\"username\" value=\"{account}\" readonly></label>")
}

fn email_page(link: &Link, wrong: &str) -> Response {
    let body = format!(
        "<p>You're invited to byobot with the username <strong>{account}</strong>.</p>{wrong}<form method=\"post\">\
         <label>Email<input type=\"email\" name=\"email\" autocomplete=\"email\" maxlength=\"254\" required></label>\
         <p><button name=\"step\" value=\"email\">Continue</button></p></form>",
        account = escape(&link.account),
        wrong = wrong_line(wrong),
    );
    page(StatusCode::OK, "Join byobot", &body)
}

/// The page that takes the code. It shows the address only to whoever just typed it, not to anyone who opens the link.
fn code_page(sent_to: Option<&Address>, wrong: &str) -> Response {
    let sent = sent_to.map_or_else(
        || "It's in the email byobot sent.".to_string(),
        |a| format!("Sent to <strong>{}</strong>.", escape(a.as_str())),
    );
    let body = format!(
        "<p>{sent}</p>{wrong}<form method=\"post\"><label>Code<input name=\"code\" inputmode=\"numeric\" \
         autocomplete=\"one-time-code\" maxlength=\"20\" required></label><p><button name=\"step\" value=\"code\">\
         Continue</button></p></form><form method=\"post\"><p><button name=\"step\" value=\"again\">Send it again\
         </button><button name=\"step\" value=\"other\">Change email</button></p></form>",
        wrong = wrong_line(wrong),
    );
    page(StatusCode::OK, "Enter the code", &body)
}

/// Before a fresh start: only who holds the sign-in key locks everyone out, not just anyone with the phone.
fn whose_page(link: &Link, wrong: &str) -> Response {
    let body = format!(
        "<p>This signs out every phone and app, disconnects WHOOP and gives you a new sign-in key. Your logbook stays \
         whole.</p>{wrong}<form method=\"post\">{username}<label>Your sign-in key<input type=\"password\" \
         name=\"password\" autocomplete=\"current-password\" required></label><p><button name=\"step\" \
         value=\"start\">Continue</button></p></form>",
        wrong = wrong_line(wrong),
        username = username(&link.account),
    );
    page(StatusCode::OK, "Lock everyone out", &body)
}

fn wrong_line(wrong: &str) -> String {
    if wrong.is_empty() { String::new() } else { format!("<p class=\"wrong\">{}</p>", escape(wrong)) }
}

fn key_page(link: &Link, key: &str, field: &str) -> Response {
    let account = escape(&link.account);
    let (title, why) = match link.gives {
        Gives::First => (
            "Save your sign-in key",
            format!(
                "You're invited to byobot with the username <strong>{account}</strong>. This key opens your logbook."
            ),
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
        username = username(&link.account),
    );
    page(StatusCode::OK, title, &body)
}

fn proof_page(link: &Link, field: &str, code: &str, wrong: &str) -> Response {
    let body = format!(
        "<p>Fill in the key you just saved, to make sure you have it.</p>{wrong}<form method=\"post\">{username}\
         <label>Sign-in key<input type=\"password\" name=\"password\" autocomplete=\"current-password\" required>\
         </label><input type=\"hidden\" name=\"made\" value=\"{field}\"><p><button name=\"step\" value=\"finish\">Finish\
         </button></p></form><p>Didn't save it? <a href=\"/invite/{code}?{HERE}\">Start again with a new key</a>.</p>",
        username = username(&link.account),
        wrong = wrong_line(wrong),
        field = escape(field),
        code = escape(code),
    );
    page(StatusCode::OK, "Check your sign-in key", &body)
}

fn done(host: &Host, link: &Link) -> Response {
    let server = escape(host.url.trim_start_matches("https://"));
    let (account, url) = (escape(&link.account), escape(&host.url));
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
