//! A cap on what an account may get wrong in a while.

use std::collections::HashMap;
use std::sync::Mutex;

use super::accounts::now;

/// Failed tries an account takes in one window before it refuses more until the window ends.
const TRIES: u32 = 10;
const WINDOW_SECONDS: i64 = 15 * 60;

/// Failed tries per account in the current window.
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
    fn ten_wrong_tries_close_an_account_for_a_while() {
        let tries = Tries::new("WHOOP sign-ins that failed");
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
        let tries = Tries::new("WHOOP sign-ins that failed");
        tries.counts.lock().unwrap().insert("guest".into(), (TRIES, now() - 15 * 60));
        assert!(tries.start("guest"));
        assert_eq!(tries.counts.lock().unwrap()["guest"].0, 1);
        tries.counts.lock().unwrap().insert("guest".into(), (TRIES, now() - 15 * 60 + 60));
        assert!(!tries.start("guest"));
    }
}
