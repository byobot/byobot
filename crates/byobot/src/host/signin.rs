//! Passwords: kept as Argon2id hashes, and a cap on wrong tries per account.

use std::collections::HashMap;
use std::sync::Mutex;

use argon2::Argon2;
use argon2::password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash};
use byobot_core::error::Error;
use tokio::sync::Semaphore;

use super::accounts::now;

pub const SHORTEST: usize = 10;
pub const LONGEST: usize = 200;
/// Failed tries an account takes in one window before it refuses more until the window ends.
const TRIES: u32 = 10;
const WINDOW_SECONDS: i64 = 15 * 60;
/// Password hashes and checks at once. Each takes about 19 MiB, and goes on after its request is dropped.
static HASHING: Semaphore = Semaphore::const_new(4);

/// `f`, a password hash or check, on a blocking thread once there is room; None if the thread failed.
pub async fn hashing<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let Ok(room) = HASHING.acquire().await else { return None };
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

/// Failed tries per account name in the current window, whether or not the account exists, so being closed doesn't
/// tell a stranger it does.
pub struct Tries {
    /// What fails, as the log names it.
    failures: &'static str,
    counts: Mutex<HashMap<String, (u32, i64)>>,
}

impl Tries {
    pub fn new(failures: &'static str) -> Tries {
        Tries { failures, counts: Mutex::default() }
    }

    /// Count a try for `account` before it's checked, so tries at once can't pass the cap; false if the account is
    /// closed until its window ends.
    pub fn start(&self, account: &str) -> bool {
        let Ok(mut tries) = self.counts.lock() else { return false };
        let t = now();
        tries.retain(|_, &mut (_, since)| t - since < WINDOW_SECONDS);
        let (n, _) = tries.entry(account.to_string()).or_insert((0, t));
        if *n >= TRIES {
            if *n == TRIES {
                tracing::warn!("an account is closed for 15 minutes after {TRIES} {}", self.failures);
                *n += 1;
            }
            return false;
        }
        *n += 1;
        true
    }

    pub fn right(&self, account: &str) {
        if let Ok(mut tries) = self.counts.lock() {
            tries.remove(account);
        }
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
        let tries = Tries::new("wrong passwords");
        for _ in 0..TRIES {
            assert!(tries.start("guest"));
        }
        assert!(!tries.start("guest"));
        assert!(tries.start("other"));
        tries.right("guest");
        assert!(tries.start("guest"));
    }

    #[test]
    fn a_window_that_ended_starts_the_count_again() {
        let tries = Tries::new("wrong passwords");
        tries.counts.lock().unwrap().insert("guest".into(), (TRIES, now() - 15 * 60));
        assert!(tries.start("guest"));
        assert_eq!(tries.counts.lock().unwrap()["guest"].0, 1);
        tries.counts.lock().unwrap().insert("guest".into(), (TRIES, now() - 15 * 60 + 60));
        assert!(!tries.start("guest"));
    }

    #[test]
    fn a_password_has_ten_to_two_hundred_characters() {
        assert!(hash(&"é".repeat(SHORTEST)).is_ok(), "characters, not bytes");
        assert!(hash(&"a".repeat(SHORTEST - 1)).is_err());
        assert!(hash(&"a".repeat(LONGEST)).is_ok());
        assert!(hash(&"a".repeat(LONGEST + 1)).is_err());
    }
}
