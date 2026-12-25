//! What locks an account on the server: its sign-in key, and copies of its logbook's key that only a secret its person
//! or one of their apps holds can open. The server keeps the copies and no secret, so by itself it opens nothing.

use byobot_core::error::Error;
use byobot_core::table::Key;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{Key as Cipher, XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use sha2::Sha256;
use zeroize::Zeroizing;

const NONCE: usize = 24;

/// `text` sealed under `secret`, which must be long and random, for the one use `about` names.
pub fn seal(text: &[u8], secret: &[u8], about: &str) -> Result<Vec<u8>, Error> {
    let mut nonce = [0; NONCE];
    getrandom::fill(&mut nonce).map_err(|e| Error::Store(format!("no randomness: {e}")))?;
    let sealed = cipher(secret)?
        .encrypt(&XNonce::from(nonce), Payload { msg: text, aad: about.as_bytes() })
        .map_err(|_| Error::Store("can't seal".into()))?;
    Ok([&nonce[..], &sealed].concat())
}

/// What `seal` sealed; None under another secret, for another use or if it was changed.
pub fn unseal(sealed: &[u8], secret: &[u8], about: &str) -> Option<Zeroizing<Vec<u8>>> {
    let (nonce, text) = sealed.split_first_chunk::<NONCE>()?;
    let payload = Payload { msg: text, aad: about.as_bytes() };
    cipher(secret).ok()?.decrypt(&XNonce::from(*nonce), payload).ok().map(Zeroizing::new)
}

/// A copy of the logbook's `key` that `secret` opens.
pub fn lock(key: &Key, secret: &str, about: &str) -> Result<Vec<u8>, Error> {
    seal(key.bytes(), secret.as_bytes(), about)
}

pub fn unlock(locked: &[u8], secret: &str, about: &str) -> Option<Key> {
    Key::from_bytes(&unseal(locked, secret.as_bytes(), about)?)
}

fn cipher(secret: &[u8]) -> Result<XChaCha20Poly1305, Error> {
    let mut key = Zeroizing::new([0; 32]);
    let expanded = Hkdf::<Sha256>::new(None, secret).expand(b"byobot lock 1", key.as_mut());
    expanded.map_err(|_| Error::Store("can't make a lock's key".into()))?;
    Ok(XChaCha20Poly1305::new(&Cipher::from(*key)))
}

/// The letters and digits of a sign-in key: none that read alike.
const LETTERS: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";

/// A new sign-in key: 125 random bits in five groups of five.
pub fn sign_in_key() -> Result<Zeroizing<String>, Error> {
    let mut bytes = Zeroizing::new([0u8; 25]);
    getrandom::fill(bytes.as_mut()).map_err(|e| Error::Store(format!("no randomness: {e}")))?;
    let groups = bytes.chunks(5).map(|g| g.iter().map(|b| LETTERS[usize::from(b % 32)] as char).collect::<String>());
    Ok(Zeroizing::new(groups.collect::<Vec<_>>().join("-")))
}

/// A sign-in key as it's checked, however it was typed.
pub fn typed(key: &str) -> Zeroizing<String> {
    let read = key.chars().filter(char::is_ascii_alphanumeric).map(|c| match c.to_ascii_lowercase() {
        'o' => '0',
        'i' | 'l' => '1',
        c => c,
    });
    Zeroizing::new(read.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_opens_only_with_its_secret_for_its_use_and_unchanged() {
        let key = Key::random().unwrap();
        let locked = lock(&key, "secret", "a use").unwrap();
        assert!(unlock(&locked, "secret", "a use").is_some_and(|k| k == key));
        assert!(unlock(&locked, "another", "a use").is_none());
        assert!(unlock(&locked, "secret", "another use").is_none());
        for i in 0..locked.len() {
            let mut changed = locked.clone();
            changed[i] ^= 1;
            assert!(unlock(&changed, "secret", "a use").is_none(), "byte {i}");
            assert!(unlock(&locked[..i], "secret", "a use").is_none(), "cut at {i}");
        }
        assert_ne!(locked, lock(&key, "secret", "a use").unwrap(), "each lock is its own");
    }

    #[test]
    fn a_sign_in_key_reads_the_same_however_its_typed() {
        let key = sign_in_key().unwrap();
        assert_eq!((key.len(), key.split('-').count()), (29, 5));
        assert_eq!(typed(&key.to_uppercase()), typed(&key));
        assert_eq!(typed(&key.replace('-', " ")), typed(&key));
        assert_eq!(typed(" Oil1-0abc ").as_str(), "01110abc");
        assert_ne!(key, sign_in_key().unwrap());
    }
}
