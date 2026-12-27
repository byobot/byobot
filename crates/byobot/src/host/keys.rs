//! A link's code turned into a sign-in key, as the byobot app does it: `POST /key/{code}/new` answers the key to save
//! and `/finish` takes it back, which proves it was saved. An invite asks for an email address first on a server that
//! wants one. The pages in `links` go through the same steps.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use byobot_core::error::Error;
use data_encoding::BASE64URL_NOPAD;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use super::Host;
use super::accounts::{Gives, Link};
use super::confirm::Stands;
use super::email::Address;
use super::locks::{seal, sign_in_key, typed, unseal};
use super::routes::{answer, blocking};

/// What a link waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Email,
    Code,
    Key,
}

impl Next {
    fn name(self) -> &'static str {
        match self {
            Next::Email => "email",
            Next::Code => "code",
            Next::Key => "key",
        }
    }
}

/// `text` for a field that only this running server reads back, for the one use `about` names.
pub fn carried(host: &Host, text: &str, about: &str) -> Result<String, Error> {
    Ok(BASE64URL_NOPAD.encode(&seal(text.as_bytes(), host.forms.as_bytes(), about)?))
}

pub fn brought(host: &Host, field: &str, about: &str) -> Option<String> {
    let text = unseal(&BASE64URL_NOPAD.decode(field.as_bytes()).ok()?, host.forms.as_bytes(), about)?;
    String::from_utf8(text.to_vec()).ok()
}

impl Host {
    pub(super) fn link(&self, code: &str) -> Result<Link, Error> {
        let link = self.accounts(|a| a.linked(code))?;
        link.ok_or_else(|| Error::NotFound("this link was used, expired or was replaced by a newer one".into()))
    }

    pub(super) fn next(&self, link: &Link, code: &str) -> Result<Next, Error> {
        if link.gives != Gives::First || self.asks.is_none() {
            return Ok(Next::Key);
        }
        Ok(match self.confirming.stands(code)? {
            Stands::Unasked => Next::Email,
            Stands::Sent => Next::Code,
            Stands::Confirmed(_) => Next::Key,
        })
    }

    /// A key for whoever saves it, and what brings it back. Each is another one and only the one that's finished counts.
    /// `current` is the account's sign-in key, which a fresh start needs.
    pub(super) fn new_key(&self, link: &Link, code: &str, current: &str) -> Result<(Zeroizing<String>, String), Error> {
        if self.next(link, code)? != Next::Key {
            return Err(Error::Invalid("confirm your email address first".into()));
        }
        if link.gives == Gives::Fresh && !self.accounts(|a| a.may_start_fresh(&link.account, current))? {
            return Err(Error::Forbidden(
                "that isn't your sign-in key; if a new key was made in the last 7 days, fill in the one before it"
                    .into(),
            ));
        }
        let key = sign_in_key()?;
        let made = carried(self, &key, code)?;
        Ok((key, made))
    }

    /// The key came back as `filled`: from now on it opens the account.
    pub(super) fn finish(&self, link: &Link, code: &str, made: &str, filled: &str) -> Result<(), Error> {
        let key = brought(self, made, code)
            .ok_or_else(|| Error::Conflict("the server restarted since it made that key; ask for another".into()))?;
        if typed(filled) != typed(&key) {
            return Err(Error::Invalid("that isn't the key byobot showed you; fill in the one you saved".into()));
        }
        self.join(code, link, &key)?;
        self.forget_whoop_links(&link.account);
        tracing::warn!(account = link.account, gives = ?link.gives, "a sign-in key was made");
        Ok(())
    }

    fn standing(&self, code: &str) -> Result<Value, Error> {
        let link = self.link(code)?;
        Ok(json!({"username": link.account, "gives": link.gives.name(), "next": self.next(&link, code)?.name()}))
    }

    fn step(&self, code: &str, step: &str, sent: &Value) -> Result<Value, Error> {
        let link = self.link(code)?;
        let text = |name: &str| sent[name].as_str().unwrap_or_default();
        match (step, link.gives) {
            ("email", Gives::First) => self.send_code(code, &link.account, Address::parse(text("address"))?)?,
            ("again", Gives::First) => self.send_again(code, &link.account)?,
            ("code", Gives::First) => self.confirm(code, text("code"))?,
            ("new", _) => {
                let (key, made) = self.new_key(&link, code, text("sign_in_key"))?;
                return Ok(json!({"sign_in_key": key.as_str(), "made": made}));
            }
            ("finish", _) => {
                self.finish(&link, code, text("made"), text("sign_in_key"))?;
                return Ok(json!({"username": link.account}));
            }
            _ => return Err(Error::NotFound("a link has no such step".into())),
        }
        self.standing(code)
    }
}

/// `GET /key/{code}`: whose key the link gives, and what it waits for.
pub async fn show(State(host): State<Arc<Host>>, Path(code): Path<String>) -> Response {
    kept_nowhere(blocking(move || host.standing(&code)).await)
}

/// `POST /key/{code}/{step}`: `email` with an `address`, `again`, `code` with the `code`, `new`, and `finish` with what
/// `new` answered.
pub async fn take(
    State(host): State<Arc<Host>>,
    Path((code, step)): Path<(String, String)>,
    Json(sent): Json<Value>,
) -> Response {
    kept_nowhere(blocking(move || host.step(&code, &step, &sent)).await)
}

fn kept_nowhere(result: Result<Value, Error>) -> Response {
    ([(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))], answer(result)).into_response()
}
