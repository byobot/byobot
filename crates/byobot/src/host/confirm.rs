//! Email addresses being confirmed: a code goes to one, and whoever types it back can read its mail. It's all in memory,
//! so an address is kept only once it's confirmed and has an account to belong to.

use std::collections::HashMap;
use std::sync::Mutex;

use axum::Router;
use axum::extract::Request;
use axum::response::Response;
use axum::routing::post;
use byobot_core::error::Error;
use byobot_core::table::Key;
use serde_json::{Value, json};
use std::sync::Arc;

use super::Host;
use super::accounts::{Caller, now};
use super::connections::from_phone;
use super::email::{Address, Sealed};
use super::mail::Asks;
use super::tries::Tries;

/// How long a code works, and how long a confirmed address waits for the person to finish joining.
const CODE_SECONDS: i64 = 15 * 60;
const CONFIRMED_SECONDS: i64 = 60 * 60;
/// Wrong codes before a code stops working.
const WRONG: u32 = 5;
const DAY: i64 = 24 * 60;
/// Codes sent for one account in a day, and for everyone, so a leaked invite can't fill anyone's inbox.
const EACH: u32 = 5;
const ALL: u32 = 50;
const EVERYONE: &str = "everyone";

struct Waiting {
    address: Address,
    /// None once it was typed back.
    code: Option<String>,
    wrong: u32,
    until: i64,
}

/// Addresses being confirmed, by what they're for: an invite's code, or an account that changes its own.
pub struct Confirming {
    waiting: Mutex<HashMap<String, Waiting>>,
    each: Tries,
    all: Tries,
}

/// Where an address stands.
#[derive(Debug, PartialEq, Eq)]
pub enum Stands {
    Unasked,
    Sent,
    Confirmed(Address),
}

impl Confirming {
    pub fn new() -> Confirming {
        Confirming {
            waiting: Mutex::default(),
            each: Tries::new("emails with a code", EACH, DAY),
            all: Tries::new("emails with a code to everyone", ALL, DAY),
        }
    }

    fn waiting<T>(&self, f: impl FnOnce(&mut HashMap<String, Waiting>) -> T) -> Result<T, Error> {
        let mut waiting = self.waiting.lock().map_err(|_| Error::Store("the lock on codes was poisoned".into()))?;
        waiting.retain(|_, w| w.until > now());
        Ok(f(&mut waiting))
    }

    pub fn stands(&self, about: &str) -> Result<Stands, Error> {
        self.waiting(|all| match all.get(about) {
            None => Stands::Unasked,
            Some(Waiting { code: Some(_), .. }) => Stands::Sent,
            Some(Waiting { address, code: None, .. }) => Stands::Confirmed(address.clone()),
        })
    }

    /// Send a new code to `address`, in place of any before it, with `send`.
    fn ask(
        &self,
        about: &str,
        account: &str,
        address: Address,
        send: impl FnOnce(&Address, &str) -> Result<(), Error>,
    ) -> Result<(), Error> {
        if !self.each.start(account) {
            return Err(Error::Busy("that's all the codes for today; try again tomorrow".into()));
        }
        if !self.all.start(EVERYONE) {
            self.each.undo(account);
            return Err(Error::Busy("this server can't send more codes today; try again tomorrow".into()));
        }
        let code = six_digits()?;
        if let Err(e) = send(&address, &code) {
            self.each.undo(account);
            self.all.undo(EVERYONE);
            return Err(e);
        }
        let waiting = Waiting { address, code: Some(code), wrong: 0, until: now() + CODE_SECONDS };
        self.waiting(|all| all.insert(about.into(), waiting)).map(drop)
    }

    /// Send another code to the address that waits for one.
    fn again(
        &self,
        about: &str,
        account: &str,
        send: impl FnOnce(&Address, &str) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let address = self.waiting(|all| all.get(about).map(|w| w.address.clone()))?;
        self.ask(about, account, address.ok_or_else(old_code)?, send)
    }

    /// The address that `typed` confirms.
    pub fn answer(&self, about: &str, typed: &str) -> Result<Address, Error> {
        let typed: String = typed.chars().filter(|c| !c.is_whitespace()).collect();
        self.waiting(|all| {
            let w = all.get_mut(about).ok_or_else(old_code)?;
            match &w.code {
                None => {}
                Some(code) if *code == typed => {
                    w.code = None;
                    w.until = now() + CONFIRMED_SECONDS;
                }
                Some(_) => {
                    w.wrong += 1;
                    if w.wrong < WRONG {
                        return Err(Error::Invalid("that isn't the code; check the newest email".into()));
                    }
                    all.remove(about);
                    return Err(old_code());
                }
            }
            Ok(w.address.clone())
        })?
    }

    pub fn forget(&self, about: &str) {
        let _ = self.waiting(|all| all.remove(about));
    }
}

fn old_code() -> Error {
    Error::Invalid("that code doesn't work any more; ask for a new one".into())
}

fn six_digits() -> Result<String, Error> {
    let mut bytes = [0; 8];
    getrandom::fill(&mut bytes).map_err(|e| Error::Store(format!("no randomness: {e}")))?;
    Ok(format!("{:06}", u64::from_be_bytes(bytes) % 1_000_000))
}

/// What an account's own change of address waits under, which no invite's code can be.
fn own(account: &str) -> String {
    format!("account {account}")
}

fn send_code(asks: &Asks, to: &Address, code: &str) -> Result<(), Error> {
    let text = "It works for 15 minutes.\n\nIf you didn't ask for it, ignore this email.\n";
    asks.mail.send(to, &format!("{code} is your byobot code"), text)
}

/// The routes, for the router's signed-in side.
pub fn routes() -> Router<Arc<Host>> {
    Router::new().route("/account/email", post(change)).route("/account/email/confirm", post(confirm))
}

/// Send a code to a new address for the phone's account, `{"address": address}`.
async fn change(request: Request) -> Response {
    from_phone(request, |host, caller, sent| {
        let address = Address::parse(sent["address"].as_str().unwrap_or_default())?;
        host.send_code(&own(&caller.account), &caller.account, address)?;
        Ok(json!({"sent": true}))
    })
    .await
}

/// Keep the address its code confirms, `{"code": code}`, and tell the one before it.
async fn confirm(request: Request) -> Response {
    from_phone(request, |host, caller, sent| host.change_email(caller, sent["code"].as_str().unwrap_or_default())).await
}

impl Host {
    fn asks(&self) -> Result<&Asks, Error> {
        self.asks.as_ref().ok_or_else(|| Error::NotFound("this server doesn't ask for email".into()))
    }

    pub(super) fn send_code(&self, about: &str, account: &str, address: Address) -> Result<(), Error> {
        let asks = self.asks()?;
        self.confirming.ask(about, account, address, |to, code| send_code(asks, to, code))
    }

    pub(super) fn send_again(&self, about: &str, account: &str) -> Result<(), Error> {
        let asks = self.asks()?;
        self.confirming.again(about, account, |to, code| send_code(asks, to, code))
    }

    /// The address a new account needs, sealed for its logbook's `key`: None on a server that asks for none.
    pub(super) fn confirmed_email(&self, link: &str, account: &str, key: &Key) -> Result<Option<Sealed>, Error> {
        let Some(asks) = &self.asks else { return Ok(None) };
        match self.confirming.stands(link)? {
            Stands::Confirmed(address) => Ok(Some(Sealed::new(&address, account, &asks.lock, key)?)),
            _ => Err(Error::Invalid("confirm your email address first".into())),
        }
    }

    /// Whether the invite with this code has the confirmed address it needs.
    pub(super) fn may_join(&self, link: &str) -> Result<bool, Error> {
        Ok(self.asks.is_none() || matches!(self.confirming.stands(link)?, Stands::Confirmed(_)))
    }

    /// The caller's address, if the server asks for one. It's sealed again if the server's lock was changed since.
    pub(super) fn email(&self, caller: &Caller) -> Result<Value, Error> {
        let Some(asks) = &self.asks else { return Ok(json!({"asked": false, "address": null})) };
        let (account, key) = (caller.account.as_str(), &caller.opens.key);
        let kept = self.accounts(|a| a.own_email(account, key))?;
        if let Some((address, lock)) = &kept
            && lock.as_ref() != Some(&asks.lock)
        {
            self.accounts(|a| a.set_email(account, &Sealed::new(address, account, &asks.lock, key)?))?;
        }
        Ok(json!({"asked": true, "address": kept.as_ref().map(|(address, _)| address.as_str())}))
    }

    fn change_email(&self, caller: &Caller, code: &str) -> Result<Value, Error> {
        let asks = self.asks()?;
        let (account, key) = (caller.account.as_str(), &caller.opens.key);
        let address = self.confirming.answer(&own(account), code)?;
        let before = self.accounts(|a| a.own_email(account, key))?.map(|(address, _)| address);
        self.accounts(|a| a.set_email(account, &Sealed::new(&address, account, &asks.lock, key)?))?;
        self.confirming.forget(&own(account));
        tracing::warn!(account, "changed the account's email address");
        if let Some(before) = before.filter(|b| *b != address) {
            let text = format!(
                "The email address of your byobot account {account} was changed. It isn't this one any more.\n\nIf you \
                 didn't change it, open the byobot app and use Lock everyone out and start fresh.\n"
            );
            let _ = asks.mail.send(&before, "Your byobot email address was changed", &text);
        }
        Ok(json!({"address": address.as_str()}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(text: &str) -> Address {
        Address::parse(text).unwrap()
    }

    /// The code asked for `about`.
    fn asked(c: &Confirming, about: &str, to: &str) -> String {
        let mut sent = String::new();
        c.ask(about, "guest", address(to), |_, code| {
            sent = code.into();
            Ok(())
        })
        .unwrap();
        sent
    }

    #[test]
    fn a_code_confirms_its_own_address_and_only_the_newest_one_does() {
        let c = Confirming::new();
        assert_eq!(c.stands("link").unwrap(), Stands::Unasked);
        let old = asked(&c, "link", "sma@example.com");
        assert!(old.len() == 6 && old.bytes().all(|b| b.is_ascii_digit()));
        assert_eq!(c.stands("link").unwrap(), Stands::Sent);
        let new = asked(&c, "link", "sam@example.com");
        if old != new {
            assert!(c.answer("link", &old).is_err());
        }
        assert!(c.answer("other", &new).is_err(), "another invite's");
        let typed = format!(" {} {} ", &new[..3], &new[3..]);
        assert_eq!(c.answer("link", &typed).unwrap(), address("sam@example.com"));
        assert_eq!(c.stands("link").unwrap(), Stands::Confirmed(address("sam@example.com")));
        asked(&c, "link", "other@example.com");
        assert_eq!(c.stands("link").unwrap(), Stands::Sent, "another address has to be confirmed too");
    }

    #[test]
    fn a_code_stops_after_five_wrong_ones_and_after_its_time() {
        let c = Confirming::new();
        let code = asked(&c, "link", "sam@example.com");
        let wrong = if code == "000000" { "000001" } else { "000000" };
        for _ in 0..WRONG {
            assert!(c.answer("link", wrong).is_err());
        }
        assert!(c.answer("link", &code).is_err());
        let code = asked(&c, "link", "sam@example.com");
        c.waiting.lock().unwrap().get_mut("link").unwrap().until = now();
        assert!(c.answer("link", &code).is_err());
        assert_eq!(c.stands("link").unwrap(), Stands::Unasked);
    }

    #[test]
    fn an_account_gets_five_codes_a_day_and_everyone_together_fifty() {
        let c = Confirming::new();
        for _ in 0..EACH {
            asked(&c, "link", "sam@example.com");
        }
        let unsent = |account: &str| c.ask("link", account, address("sam@example.com"), |_, _| panic!("sent"));
        assert!(matches!(unsent("guest"), Err(Error::Busy(_))));
        for n in 0..ALL - EACH {
            c.ask("link", &format!("guest_{n}"), address("sam@example.com"), |_, _| Ok(())).unwrap();
        }
        assert!(matches!(unsent("another"), Err(Error::Busy(_))));
    }

    #[test]
    fn a_code_that_couldn_t_be_sent_isnt_counted_and_confirms_nothing() {
        let c = Confirming::new();
        for _ in 0..=ALL {
            let down = c.ask("link", "guest", address("sam@example.com"), |_, _| Err(Error::Upstream("down".into())));
            assert!(matches!(down, Err(Error::Upstream(_))));
        }
        assert_eq!(c.stands("link").unwrap(), Stands::Unasked);
        asked(&c, "link", "sam@example.com");
    }
}
