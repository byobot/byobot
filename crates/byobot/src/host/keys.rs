//! A link's code turned into a sign-in key, as the byobot app does it: `POST /key/{code}/new` answers the key to save
//! and `/finish` takes it back, which proves it was saved. An invite's person picks a username first, and gives an email
//! address with `new` on a server that asks for one. The pages in `links` go through the same steps.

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
use super::email::Address;
use super::locks::{seal, sign_in_key, typed, unseal};
use super::routes::{answer, blocking};
use crate::home::{LONGEST_PROFILE, valid_profile};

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

    /// Hold `name` for the invite until it's used, so what the page says is free stays free; None if it's held, or a free
    /// one like it if someone has it.
    pub(super) fn pick(&self, code: &str, link: &Link, name: &str) -> Result<(String, Option<String>), Error> {
        let name = name.trim().to_ascii_lowercase();
        if link.username.as_ref() == Some(&name) {
            return Ok((name, None));
        }
        if link.fixed {
            let theirs = link.username.as_deref().unwrap_or_default();
            return Err(Error::Conflict(format!("this invite is for the username {theirs}")));
        }
        if !valid_profile(&name) {
            return Err(Error::Invalid("use 1 to 40 lowercase letters, digits and underscores".into()));
        }
        if !self.picks.start(code) {
            return Err(Error::Busy("that's a lot of usernames; try again in 15 minutes".into()));
        }
        if !self.folder(&name).exists() && self.accounts(|a| a.hold(code, &name))? {
            return Ok((name, None));
        }
        for n in 2..100 {
            let end = format!("_{n}");
            let like = format!("{}{end}", &name[..name.len().min(LONGEST_PROFILE - end.len())]);
            if !self.folder(&like).exists() && !self.accounts(|a| a.taken(&like))? {
                return Ok((name, Some(like)));
            }
        }
        Err(Error::Conflict("someone has that username; try another".into()))
    }

    /// A key for whoever saves it, and what brings it back with the `email` a new account gives. Each is another one and
    /// only the one that's finished counts. `current` is the account's sign-in key, which a fresh start needs.
    pub(super) fn new_key(
        &self,
        link: &Link,
        code: &str,
        current: &str,
        email: &str,
    ) -> Result<(Zeroizing<String>, String), Error> {
        let username = link.account()?;
        let email = match (link.gives, &self.asks) {
            (Gives::First, Some(_)) => Some(Address::parse(email)?),
            _ => None,
        };
        if link.gives == Gives::Fresh && !self.accounts(|a| a.may_start_fresh(username, current))? {
            return Err(Error::Forbidden(
                "that isn't your sign-in key; if a new key was made in the last 7 days, fill in the one before it"
                    .into(),
            ));
        }
        let key = sign_in_key()?;
        let made = json!({"key": key.as_str(), "username": username, "email": email.as_ref().map(Address::as_str)});
        Ok((key, carried(self, &made.to_string(), code)?))
    }

    /// The key came back as `filled`: from now on it opens the account.
    pub(super) fn finish(self: &Arc<Self>, link: &Link, code: &str, made: &str, filled: &str) -> Result<(), Error> {
        let username = link.account()?;
        let made: Option<Value> = brought(self, made, code).and_then(|made| serde_json::from_str(&made).ok());
        let made = made
            .filter(|made| made["username"] == username)
            .ok_or_else(|| Error::Conflict("something changed since that key was made; ask for another".into()))?;
        let key = made["key"].as_str().unwrap_or_default();
        if typed(filled) != typed(key) {
            return Err(Error::Invalid("that isn't the key byobot showed you; fill in the one you saved".into()));
        }
        let email = made["email"].as_str().map(Address::parse).transpose()?;
        self.join(code, link, key, email.as_ref())?;
        self.forget_whoop_links(username);
        tracing::warn!(account = username, gives = ?link.gives, "a sign-in key was made");
        if let Some(address) = email {
            self.welcome(username, address);
        }
        Ok(())
    }

    fn standing(&self, code: &str) -> Result<Value, Error> {
        let link = self.link(code)?;
        Ok(json!({"gives": link.gives.name(), "username": link.username, "fixed": link.fixed,
            "server_name": self.accounts(|a| a.server_name())?,
            "asks_email": link.gives == Gives::First && self.asks.is_some()}))
    }

    fn step(self: &Arc<Self>, code: &str, step: &str, sent: &Value) -> Result<Value, Error> {
        let link = self.link(code)?;
        let text = |name: &str| sent[name].as_str().unwrap_or_default();
        match (step, link.gives) {
            ("username", Gives::First) => {
                let (username, like) = self.pick(code, &link, text("username"))?;
                Ok(json!({"username": username, "free": like.is_none(), "like": like}))
            }
            ("new", _) => {
                let (key, made) = self.new_key(&link, code, text("sign_in_key"), text("email"))?;
                Ok(json!({"sign_in_key": key.as_str(), "made": made}))
            }
            ("finish", _) => {
                self.finish(&link, code, text("made"), text("sign_in_key"))?;
                Ok(json!({"username": link.username}))
            }
            _ => Err(Error::NotFound("a link has no such step".into())),
        }
    }
}

/// `GET /key/{code}`: what the link gives, the username it's for if it has one yet, and what a new account is asked.
pub async fn show(State(host): State<Arc<Host>>, Path(code): Path<String>) -> Response {
    kept_nowhere(blocking(move || host.standing(&code)).await)
}

/// `POST /key/{code}/{step}`: `username` with the one to hold for an invite, `new`, and `finish` with what `new` answered.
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
