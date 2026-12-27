//! Email addresses and the codes that confirm them. A new address is kept at once, unconfirmed, and a code goes to it;
//! whoever types the code back can read its mail. A confirmed one stays until the code to the next one comes back. The
//! codes are only in memory.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::Request;
use axum::response::Response;
use axum::routing::post;
use byobot_core::error::Error;
use serde_json::{Value, json};

use super::Host;
use super::accounts::{Caller, now};
use super::connections::from_phone;
use super::email::{Address, Sealed};
use super::mail::Asks;
use super::tries::Tries;

/// How long a code works.
const CODE_SECONDS: i64 = 15 * 60;
/// Wrong codes before a code stops working.
const WRONG: u32 = 5;
const DAY: i64 = 24 * 60;
/// Codes sent for one account in a day, and for everyone, so nobody can fill anyone's inbox.
const EACH: u32 = 5;
const ALL: u32 = 50;
const EVERYONE: &str = "everyone";

struct Waiting {
    address: Address,
    code: String,
    wrong: u32,
    until: i64,
}

/// Addresses that wait for their code, by account.
pub struct Confirming {
    waiting: Mutex<HashMap<String, Waiting>>,
    each: Tries,
    all: Tries,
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

    /// Send a new code to `address`, in place of any before it, with `send`.
    fn ask(
        &self,
        account: &str,
        address: &Address,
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
        if let Err(e) = send(address, &code) {
            self.each.undo(account);
            self.all.undo(EVERYONE);
            return Err(e);
        }
        let waiting = Waiting { address: address.clone(), code, wrong: 0, until: now() + CODE_SECONDS };
        self.waiting(|all| all.insert(account.into(), waiting)).map(drop)
    }

    /// The address that `typed` confirms, which is spent with it.
    fn answer(&self, account: &str, typed: &str) -> Result<Address, Error> {
        let typed: String = typed.chars().filter(|c| !c.is_whitespace()).collect();
        self.waiting(|all| {
            let w = all.get_mut(account).ok_or_else(old_code)?;
            if w.code != typed {
                w.wrong += 1;
                if w.wrong < WRONG {
                    return Err(Error::Invalid("that isn't the code; check the newest email".into()));
                }
            }
            let right = w.code == typed;
            all.remove(account).filter(|_| right).map(|w| w.address).ok_or_else(old_code)
        })?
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

fn send_code(asks: &Asks, to: &Address, code: &str) -> Result<(), Error> {
    let text = "It works for 15 minutes.\n\nIf you didn't ask for it, ignore this email.\n";
    asks.mail.send(to, &format!("{code} is your byobot code"), text)
}

/// The routes, for the router's signed-in side.
pub fn routes() -> Router<Arc<Host>> {
    Router::new().route("/account/email", post(change)).route("/account/email/confirm", post(confirm))
}

/// Send a code to an address for the phone's account, `{"address": address}`: the one it has, again, or a new one.
async fn change(request: Request) -> Response {
    from_phone(request, |host, caller, sent| {
        host.change_email(caller, Address::parse(sent["address"].as_str().unwrap_or_default())?)
    })
    .await
}

/// Confirm the address its code went to, `{"code": code}`, and tell the confirmed one before it.
async fn confirm(request: Request) -> Response {
    from_phone(request, |host, caller, sent| host.confirm_email(caller, sent["code"].as_str().unwrap_or_default()))
        .await
}

impl Host {
    fn asks(&self) -> Result<&Asks, Error> {
        self.asks.as_ref().ok_or_else(|| Error::NotFound("this server doesn't ask for email".into()))
    }

    fn send_code(&self, account: &str, address: &Address) -> Result<(), Error> {
        let asks = self.asks()?;
        self.confirming.ask(account, address, |to, code| send_code(asks, to, code))
    }

    /// Send a code to the address a new account came with. Joining doesn't wait for the mail service or need it.
    pub(super) fn welcome(self: &Arc<Self>, account: &str, address: Address) {
        let (host, account) = (self.clone(), account.to_string());
        std::thread::spawn(move || {
            if let Err(e) = host.send_code(&account, &address) {
                tracing::warn!(account, "couldn't send a new account its code: {e}");
            }
        });
    }

    /// The caller's address, if the server asks for one. It's sealed again if the server's lock was changed since.
    pub(super) fn email(&self, caller: &Caller) -> Result<Value, Error> {
        let Some(asks) = &self.asks else { return Ok(json!({"asked": false, "address": null, "confirmed": false})) };
        let kept = self.accounts(|a| a.own_email(&caller.account, &caller.opens.key))?;
        if let Some(own) = &kept
            && own.lock.as_ref() != Some(&asks.lock)
        {
            self.keep_email(caller, asks, &own.address, own.confirmed)?;
        }
        Ok(json!({"asked": true, "address": kept.as_ref().map(|own| own.address.as_str()),
            "confirmed": kept.as_ref().is_some_and(|own| own.confirmed)}))
    }

    fn keep_email(&self, caller: &Caller, asks: &Asks, address: &Address, confirmed: bool) -> Result<(), Error> {
        let sealed = Sealed::new(address, confirmed, &caller.account, &asks.lock, &caller.opens.key)?;
        self.accounts(|a| a.set_email(&caller.account, &sealed))
    }

    fn change_email(&self, caller: &Caller, address: Address) -> Result<Value, Error> {
        let asks = self.asks()?;
        let kept = self.accounts(|a| a.own_email(&caller.account, &caller.opens.key))?;
        if !kept.is_some_and(|own| own.confirmed) {
            self.keep_email(caller, asks, &address, false)?;
        }
        self.send_code(&caller.account, &address)?;
        self.email(caller)
    }

    fn confirm_email(&self, caller: &Caller, code: &str) -> Result<Value, Error> {
        let asks = self.asks()?;
        let account = caller.account.as_str();
        let address = self.confirming.answer(account, code)?;
        let before = self.accounts(|a| a.own_email(account, &caller.opens.key))?;
        self.keep_email(caller, asks, &address, true)?;
        tracing::warn!(account, "confirmed the account's email address");
        if let Some(before) = before.filter(|own| own.confirmed && own.address != address) {
            let text = format!(
                "The email address of your byobot account {account} was changed. It isn't this one any more.\n\nIf you \
                 didn't change it, open the byobot app and use Lock everyone out and start fresh.\n"
            );
            let _ = asks.mail.send(&before.address, "Your byobot email address was changed", &text);
        }
        self.email(caller)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(text: &str) -> Address {
        Address::parse(text).unwrap()
    }

    /// The code asked for `account`.
    fn asked(c: &Confirming, account: &str, to: &str) -> String {
        let mut sent = String::new();
        c.ask(account, &address(to), |_, code| {
            sent = code.into();
            Ok(())
        })
        .unwrap();
        sent
    }

    #[test]
    fn a_code_confirms_its_own_address_once_and_only_the_newest_one_does() {
        let c = Confirming::new();
        let old = asked(&c, "guest", "sma@example.com");
        assert!(old.len() == 6 && old.bytes().all(|b| b.is_ascii_digit()));
        let new = asked(&c, "guest", "sam@example.com");
        if old != new {
            assert!(c.answer("guest", &old).is_err());
        }
        assert!(c.answer("guest_2", &new).is_err(), "another account's");
        let typed = format!(" {} {} ", &new[..3], &new[3..]);
        assert_eq!(c.answer("guest", &typed).unwrap(), address("sam@example.com"));
        assert!(c.answer("guest", &typed).is_err(), "it's spent");
    }

    #[test]
    fn a_code_stops_after_five_wrong_ones_and_after_its_time() {
        let c = Confirming::new();
        let code = asked(&c, "guest", "sam@example.com");
        let wrong = if code == "000000" { "000001" } else { "000000" };
        for _ in 0..WRONG {
            assert!(c.answer("guest", wrong).is_err());
        }
        assert!(c.answer("guest", &code).is_err());
        let code = asked(&c, "guest", "sam@example.com");
        c.waiting.lock().unwrap().get_mut("guest").unwrap().until = now();
        assert!(c.answer("guest", &code).is_err());
    }

    #[test]
    fn an_account_gets_five_codes_a_day_and_everyone_together_fifty() {
        let c = Confirming::new();
        for _ in 0..EACH {
            asked(&c, "guest", "sam@example.com");
        }
        let unsent = |account: &str| c.ask(account, &address("sam@example.com"), |_, _| panic!("sent"));
        assert!(matches!(unsent("guest"), Err(Error::Busy(_))));
        for n in 0..ALL - EACH {
            c.ask(&format!("guest_{n}"), &address("sam@example.com"), |_, _| Ok(())).unwrap();
        }
        assert!(matches!(unsent("another"), Err(Error::Busy(_))));
    }

    #[test]
    fn a_code_that_couldn_t_be_sent_isnt_counted_and_leaves_the_one_before() {
        let c = Confirming::new();
        let code = asked(&c, "guest", "sam@example.com");
        for _ in 0..=ALL {
            let down = c.ask("guest", &address("new@example.com"), |_, _| Err(Error::Upstream("down".into())));
            assert!(matches!(down, Err(Error::Upstream(_))));
        }
        assert_eq!(c.answer("guest", &code).unwrap(), address("sam@example.com"));
    }
}
