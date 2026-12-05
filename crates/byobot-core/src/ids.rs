//! Ids: time-ordered UUIDv7 for new things, UUIDv5 over canonical JSON for derived ones, and MACs.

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

pub(crate) fn sha256_hex(text: &str) -> String {
    hex(&Sha256::digest(text.as_bytes()))
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A new RFC 9562 version 7 id. Ids one process makes sort in the order made, as events with equal times and devices
/// apply in id order.
pub(crate) fn uuid7() -> String {
    Uuid::now_v7().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn uuid7_ids_are_version_7_and_sort_in_the_order_made() {
        let made: Vec<String> = (0..5000).map(|_| uuid7()).collect();
        assert!(made.windows(2).all(|w| w[0] < w[1]));
        assert_eq!(Uuid::parse_str(&made[0]).unwrap().get_version_num(), 7);
    }

    #[test]
    fn derived_ids_hash_canonical_json() {
        let ns = Uuid::parse_str("1d610e03-3b03-5178-b9ee-a682d8d5dc43").unwrap();
        assert_eq!(derived(&ns, &json!(["a", 1.0])).unwrap(), derived(&ns, &json!(["a", 1])).unwrap());
    }
}
