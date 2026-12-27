//! The pages a link opens to give someone their sign-in key: one shows the key to save, the next takes it back, which
//! proves it was saved. The server makes the key and keeps nothing that shows it. An invite asks for an email address
//! first on a server that wants one.

use std::collections::HashMap;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use byobot_core::error::Error;
use data_encoding::BASE64URL_NOPAD;

use super::Host;
use super::accounts::{Gives, Link};
use super::confirm::Stands;
use super::email::Address;
use super::locks::{seal, sign_in_key, typed, unseal};
use super::oauth::unique;
use super::pages::{escape, message, page};
use super::routes::{blocking, refusal};

/// `text` for a hidden field that only this running server reads back, for the one use `about` names.
pub fn carried(host: &Host, text: &str, about: &str) -> Result<String, Error> {
    Ok(BASE64URL_NOPAD.encode(&seal(text.as_bytes(), host.forms.as_bytes(), about)?))
}

pub fn brought(host: &Host, field: &str, about: &str) -> Option<String> {
    let text = unseal(&BASE64URL_NOPAD.decode(field.as_bytes()).ok()?, host.forms.as_bytes(), about)?;
    String::from_utf8(text.to_vec()).ok()
}

/// The page a link opens. Each opening makes another key and only the one that's finished counts, so a preview of the
/// link changes nothing.
pub async fn show(State(host): State<Arc<Host>>, Path(code): Path<String>) -> Response {
    match host.accounts(|a| a.linked(&code)) {
        Ok(Some(link)) if link.gives == Gives::Fresh => whose_page(&link, ""),
        Ok(Some(link)) if link.gives == Gives::First => first(&host, &link, &code, ""),
        Ok(Some(link)) => new_key(&host, &link, &code),
        Ok(None) => gone(),
        Err(e) => refusal(&e),
    }
}

fn new_key(host: &Host, link: &Link, code: &str) -> Response {
    sign_in_key()
        .and_then(|key| Ok((carried(host, &key, code)?, key)))
        .map_or_else(|e| refusal(&e), |(field, key)| key_page(link, &key, &field))
}

/// Where an invite stands: a server that asks for an email address gives the key only once one is confirmed.
fn first(host: &Host, link: &Link, code: &str, wrong: &str) -> Response {
    if host.asks.is_none() {
        return new_key(host, link, code);
    }
    match host.confirming.stands(code) {
        Ok(Stands::Unasked) => email_page(link, wrong),
        Ok(Stands::Sent) => code_page(None, wrong),
        Ok(Stands::Confirmed(_)) => new_key(host, link, code),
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
        "code" => (host.confirming.answer(&code, &text("code")).map(drop), None),
        _ => return email_page(&link, ""),
    };
    match done {
        Ok(()) if step == "code" => first(&host, &link, &code, ""),
        Ok(()) => code_page(address.as_ref(), ""),
        Err(e @ (Error::Store(_) | Error::Sqlite(_))) => refusal(&e),
        Err(e) if step == "email" => email_page(&link, &sentence(&e)),
        Err(e) => first(&host, &link, &code, &sentence(&e)),
    }
}

fn sentence(e: &Error) -> String {
    let text = e.to_string();
    let mut rest = text.chars();
    rest.next().map_or_else(String::new, |c| format!("{}{}.", c.to_uppercase(), rest.as_str()))
}

/// The key came back. Saved from the first page it's asked for once more, and from the second it's the account's.
pub async fn take(State(host): State<Arc<Host>>, Path(code): Path<String>, body: Bytes) -> Response {
    let given = unique(&String::from_utf8_lossy(&body)).unwrap_or_default();
    let link = match host.accounts(|a| a.linked(&code)) {
        Ok(Some(link)) => link,
        Ok(None) => return gone(),
        Err(e) => return refusal(&e),
    };
    let filled = given.get("password").map_or("", String::as_str);
    if link.gives == Gives::Fresh && given.get("step").map(String::as_str) == Some("start") {
        return match host.accounts(|a| a.may_start_fresh(&link.account, filled)) {
            Ok(true) => new_key(&host, &link, &code),
            Ok(false) => whose_page(&link, NOT_YOURS),
            Err(e) => refusal(&e),
        };
    }
    if link.gives == Gives::First
        && host.asks.is_some()
        && let Some(step) = given.get("step").filter(|s| ["email", "code", "again", "other"].contains(&s.as_str()))
    {
        return confirm(host, link, code, step, &given).await;
    }
    if link.gives == Gives::First && !matches!(host.may_join(&code), Ok(true)) {
        return first(&host, &link, &code, "");
    }
    let field = given.get("made").cloned().unwrap_or_default();
    let Some(made) = brought(&host, &field, &code) else { return show(State(host), Path(code)).await };
    if given.get("step").map(String::as_str) != Some("finish") {
        return proof_page(&link, &field, &code, "");
    }
    if typed(filled) != typed(&made) {
        return proof_page(&link, &field, &code, "That isn't the key byobot showed you. Fill in the one you saved.");
    }
    let (joining, spent) = (host.clone(), link.clone());
    match blocking(move || joining.join(&code, &spent, &made)).await {
        Ok(()) => {
            host.forget_whoop_links(&link.account);
            tracing::warn!(account = link.account, gives = ?link.gives, "a sign-in key was made");
            done(&host, &link)
        }
        Err(Error::NotFound(_)) => gone(),
        Err(e) => refusal(&e),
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

const NOT_YOURS: &str =
    "That isn't your sign-in key. If a new key was made in the last 7 days, fill in the one before it.";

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
         </button></p></form><p>Didn't save it? <a href=\"/invite/{code}\">Start again with a new key</a>.</p>",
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

fn gone() -> Response {
    message(
        StatusCode::NOT_FOUND,
        "This link can't be used",
        "It was already used, it expired or a newer one replaced it. If you didn't use it yourself, tell whoever sent \
         it: someone else may have.",
    )
}
