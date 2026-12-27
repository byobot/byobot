//! A cap on what an account may do in a while, such as get a password wrong.

use std::collections::HashMap;
use std::sync::Mutex;

use super::accounts::now;

/// Tries per account in the current window.
pub struct Tries {
    /// What is counted, as the log names it.
    what: &'static str,
    /// Tries an account has in one window before it's refused more until the window ends.
    most: u32,
    minutes: i64,
    counts: Mutex<HashMap<String, (u32, i64)>>,
}

impl Tries {
    pub fn new(what: &'static str, most: u32, minutes: i64) -> Tries {
        Tries { what, most, minutes, counts: Mutex::default() }
    }

    /// Count a try for `account` before it's made, so tries at once can't pass the cap; false if the account is closed
    /// until its window ends.
    pub fn start(&self, account: &str) -> bool {
        let Ok(mut tries) = self.counts.lock() else { return false };
        let t = now();
        tries.retain(|_, &mut (_, since)| t - since < self.minutes * 60);
        let (n, _) = tries.entry(account.to_string()).or_insert((0, t));
        if *n >= self.most {
            if *n == self.most {
                tracing::warn!("an account is closed for {} minutes after {} {}", self.minutes, self.most, self.what);
                *n += 1;
            }
            return false;
        }
        *n += 1;
        true
    }

    /// Start the account's count again.
    pub fn right(&self, account: &str) {
        if let Ok(mut tries) = self.counts.lock() {
            tries.remove(account);
        }
    }

    /// Give back a try that came to nothing.
    pub fn undo(&self, account: &str) {
        if let Ok(mut tries) = self.counts.lock()
            && let Some((n, _)) = tries.get_mut(account)
        {
            *n = n.saturating_sub(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ten_wrong_tries_close_an_account_for_a_while() {
        let tries = Tries::new("WHOOP sign-ins that failed", 10, 15);
        for _ in 0..10 {
            assert!(tries.start("guest"));
        }
        assert!(!tries.start("guest"));
        assert!(tries.start("other"));
        tries.right("guest");
        assert!(tries.start("guest"));
    }

    #[test]
    fn a_try_given_back_can_be_made_again() {
        let tries = Tries::new("emails", 1, 15);
        assert!(tries.start("guest"));
        tries.undo("guest");
        assert!(tries.start("guest") && !tries.start("guest"));
    }

    #[test]
    fn a_window_that_ended_starts_the_count_again() {
        let tries = Tries::new("WHOOP sign-ins that failed", 10, 15);
        tries.counts.lock().unwrap().insert("guest".into(), (10, now() - 15 * 60));
        assert!(tries.start("guest"));
        assert_eq!(tries.counts.lock().unwrap()["guest"].0, 1);
        tries.counts.lock().unwrap().insert("guest".into(), (10, now() - 15 * 60 + 60));
        assert!(!tries.start("guest"));
    }
}
