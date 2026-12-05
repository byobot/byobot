//! Ids: time-ordered UUIDv7 for new things, UUIDv5 over canonical JSON for derived ones, and MACs.

use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use hmac::{Hmac, KeyInit, Mac};
use serde_json::Value;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::canonical::{BadNumber, jcs};

pub fn derived(namespace: &Uuid, parts: &Value) -> Result<String, BadNumber> {
    Ok(Uuid::new_v5(namespace, jcs(parts)?.as_bytes()).to_string())
}

pub fn mac(key: &[u8], payload: &Value) -> Result<String, BadNumber> {
    let mut m = Hmac::<Sha256>::new_from_slice(key).expect("HMAC takes any key length");
    m.update(jcs(payload)?.as_bytes());
    Ok(hex(&m.finalize().into_bytes()))
}

pub fn sha256_hex(text: &str) -> String {
    hex(&Sha256::digest(text.as_bytes()))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// RFC 9562 version 7 ids. Ids made in the same millisecond still sort in the order they were made
/// (a 12-bit counter in `rand_a`, method 1), because events with equal times and devices apply in id order.
#[derive(Debug, Default)]
pub struct Uuid7 {
    last_ms: u64,
    last_counter: u16,
}

impl Uuid7 {
    pub const fn new() -> Self {
        Uuid7 { last_ms: 0, last_counter: 0 }
    }

    /// The next id at wall time `now_ms`, from 80 random bits.
    pub fn make(&mut self, now_ms: u64, random: u128) -> String {
        let rand_b = random & ((1 << 62) - 1);
        let mut ms = now_ms.max(self.last_ms);
        let counter = if ms == self.last_ms {
            if self.last_counter >= 0xFFF {
                ms += 1;
                0
            } else {
                self.last_counter + 1
            }
        } else {
            ((random >> 62) & 0x7FF) as u16
        };
        (self.last_ms, self.last_counter) = (ms, counter);
        let value =
            (u128::from(ms) & ((1 << 48) - 1)) << 80 | 0x7 << 76 | u128::from(counter) << 64 | 0b10 << 62 | rand_b;
        Uuid::from_u128(value).to_string()
    }
}

pub fn uuid7() -> String {
    static STATE: Mutex<Uuid7> = Mutex::new(Uuid7::new());
    let now_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes[6..]).expect("the system has a random source");
    STATE.lock().unwrap_or_else(|e| e.into_inner()).make(now_ms, u128::from_be_bytes(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn uuid7_ids_are_version_7_and_sort_in_the_order_made() {
        let mut ids = Uuid7::new();
        let made: Vec<String> = (0..5000).map(|_| ids.make(1_795_100_000_000, u128::MAX)).collect();
        assert!(made.windows(2).all(|w| w[0] < w[1]));
        let first = Uuid::parse_str(&made[0]).unwrap();
        assert_eq!(first.get_version_num(), 7);
        assert_eq!(first.get_variant(), uuid::Variant::RFC4122);
    }

    /// An id's milliseconds, counter and the random bits after them.
    fn parts(id: &str) -> (u64, u128, u128) {
        let v = Uuid::parse_str(id).unwrap().as_u128();
        ((v >> 80) as u64, v >> 64 & 0xFFF, v & ((1 << 62) - 1))
    }

    #[test]
    fn the_counter_starts_random_and_rolls_into_the_next_millisecond() {
        let mut ids = Uuid7::new();
        let random = 0x5A5 << 62 | 0x1234;
        assert_eq!(parts(&ids.make(1_000, random)), (1_000, 0x5A5, 0x1234));
        let last = (0x5A5..0xFFF).map(|_| ids.make(1_000, random)).last().unwrap();
        assert_eq!(parts(&last), (1_000, 0xFFF, 0x1234));
        assert_eq!(parts(&ids.make(1_000, random)), (1_001, 0, 0x1234));
    }

    #[test]
    fn a_clock_that_steps_back_doesnt_reorder_ids() {
        let mut ids = Uuid7::new();
        let a = ids.make(2_000, 0);
        assert!(ids.make(1_000, 0) > a);
    }

    #[test]
    fn derived_ids_hash_canonical_json() {
        let ns = Uuid::parse_str("1d610e03-3b03-5178-b9ee-a682d8d5dc43").unwrap();
        assert_eq!(derived(&ns, &json!(["a", 1.0])).unwrap(), derived(&ns, &json!(["a", 1])).unwrap());
    }
}
