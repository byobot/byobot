//! Passwords: kept as Argon2id hashes, and a cap on wrong tries per account.

use std::collections::HashMap;
use std::sync::Mutex;

use argon2::Argon2;
use argon2::password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash};
use byobot_core::error::Error;
use tokio::sync::Semaphore;

use super::accounts::now;

const SHORTEST: usize = 10;
const LONGEST: usize = 200;
/// Wrong passwords an account takes in one window before it refuses more until the window ends.
const TRIES: u32 = 10;
const WINDOW_SECONDS: i64 = 15 * 60;
/// Password hashes and checks at once. Each takes about 19 MiB, and goes on after its request is dropped.
static HASHING: Semaphore = Semaphore::const_new(4);

/// `f`, a password hash or check, on a blocking thread once there is room; None if the thread failed.
pub async fn hashing<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let room = HASHING.acquire().await.expect("never closed");
    tokio::task::spawn_blocking(move || {
        let _room = room;
        f()
    })
    .await
    .ok()
}

pub fn hash(password: &str) -> Result<String, Error> {
    let n = password.chars().count();
    if n < SHORTEST {
        return Err(Error::Invalid(format!("a password is at least {SHORTEST} characters")));
    }
    if n > LONGEST {
        return Err(Error::Invalid(format!("a password is at most {LONGEST} characters")));
    }
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|h| h.to_string())
        .map_err(|e| Error::Store(format!("can't hash the password: {e}")))
}

pub fn matches(hash: &str, password: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok())
}

/// Wrong tries per account in the current window.
#[derive(Default)]
pub struct Tries(Mutex<HashMap<String, (u32, i64)>>);

impl Tries {
    /// Whether `account` may try a password now.
    pub fn open(&self, account: &str) -> bool {
        let tries = self.0.lock().expect("not poisoned");
        tries.get(account).is_none_or(|&(n, since)| n < TRIES || now() - since >= WINDOW_SECONDS)
    }

    pub fn wrong(&self, account: &str) {
        let mut tries = self.0.lock().expect("not poisoned");
        let entry = tries.entry(account.to_string()).or_insert((0, now()));
        if now() - entry.1 >= WINDOW_SECONDS {
            *entry = (0, now());
        }
        entry.0 += 1;
    }

    pub fn right(&self, account: &str) {
        self.0.lock().expect("not poisoned").remove(account);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_is_kept_as_a_hash_that_only_it_matches() {
        assert!(hash("short").is_err());
        let h = hash("correct horse battery").unwrap();
        assert!(h.starts_with("$argon2id$") && !h.contains("horse"));
        assert!(matches(&h, "correct horse battery"));
        assert!(!matches(&h, "correct horse battery!"));
        assert!(!matches("not a hash", "correct horse battery"));
    }

    #[test]
    fn ten_wrong_tries_close_an_account_for_a_while() {
        let tries = Tries::default();
        for _ in 0..TRIES {
            assert!(tries.open("guest"));
            tries.wrong("guest");
        }
        assert!(!tries.open("guest"));
        assert!(tries.open("other"));
        tries.right("guest");
        assert!(tries.open("guest"));
    }
}
