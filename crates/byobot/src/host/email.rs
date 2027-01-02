//! People's email addresses, for writing to them and nothing else: an address opens no logbook and signs nobody in. The
//! server seals each one to its notice lock, whose key its owner keeps elsewhere, so by itself it reads none back.

use byobot_core::error::Error;
use byobot_core::table::Key;
use data_encoding::BASE64URL_NOPAD;
use hkdf::Hkdf;
use sha2::Sha256;
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

use super::locks::{seal, sign_in_key, typed, unseal};

/// The longest address mail servers take (RFC 5321). Every sealed one is this long, so its size says nothing.
const LONGEST: usize = 254;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address(String);

impl Address {
    pub fn parse(text: &str) -> Result<Address, Error> {
        let text = text.trim();
        let domain = text.rsplit_once('@').map_or("", |(_, d)| d);
        let plain = text.is_ascii() && !text.contains(|c: char| c.is_ascii_control() || " \"(),:;<>[\\]".contains(c));
        if !plain || text.len() > LONGEST || !domain.contains('.') || text.parse::<lettre::Address>().is_err() {
            return Err(Error::Invalid("that isn't an email address".into()));
        }
        Ok(Address(text.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn padded(&self) -> Zeroizing<Vec<u8>> {
        let mut bytes = Zeroizing::new(self.0.as_bytes().to_vec());
        bytes.resize(LONGEST, 0);
        bytes
    }

    fn unpadded(bytes: &[u8]) -> Option<Address> {
        Address::parse(std::str::from_utf8(bytes).ok()?.trim_end_matches('\0')).ok()
    }
}

/// An account's address as the server keeps it: sealed to its owner's notice key and to the account's own logbook key.
pub struct Sealed {
    pub lock: NoticeLock,
    pub notice: Vec<u8>,
    pub own: Vec<u8>,
    /// Whether its person typed back a code sent there.
    pub confirmed: bool,
}

impl Sealed {
    pub fn new(
        address: &Address,
        confirmed: bool,
        account: &str,
        lock: &NoticeLock,
        key: &Key,
    ) -> Result<Sealed, Error> {
        let (notice, own) = (lock.seal(address, account)?, own(address, account, key)?);
        Ok(Sealed { lock: lock.clone(), notice, own, confirmed })
    }
}

/// An account's address as its own logbook key opens it, and the notice lock it was sealed to.
#[derive(Debug)]
pub struct Own {
    pub address: Address,
    pub confirmed: bool,
    pub lock: Option<NoticeLock>,
}

/// `address` as only the account's logbook key opens it.
pub fn own(address: &Address, account: &str, key: &Key) -> Result<Vec<u8>, Error> {
    seal(&address.padded(), key.bytes(), &own_about(account))
}

pub fn open_own(sealed: &[u8], account: &str, key: &Key) -> Option<Address> {
    Address::unpadded(&unseal(sealed, key.bytes(), &own_about(account))?)
}

fn own_about(account: &str) -> String {
    format!("own email {account}")
}

fn notice_about(account: &str) -> String {
    format!("notice email {account}")
}

/// What seals addresses on the server, and opens none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoticeLock(PublicKey);

impl NoticeLock {
    pub fn parse(text: &str) -> Option<NoticeLock> {
        NoticeLock::from_bytes(&BASE64URL_NOPAD.decode(text.as_bytes()).ok()?)
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<NoticeLock> {
        Some(NoticeLock(PublicKey::from(<[u8; 32]>::try_from(bytes).ok()?)))
    }

    pub fn bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }

    pub fn text(&self) -> String {
        BASE64URL_NOPAD.encode(self.bytes())
    }

    /// `address`, sealed under a secret made for it alone, whose public half goes in front.
    fn seal(&self, address: &Address, account: &str) -> Result<Vec<u8>, Error> {
        let mut bytes = Zeroizing::new([0; 32]);
        getrandom::fill(bytes.as_mut()).map_err(|e| Error::Store(format!("no randomness: {e}")))?;
        let once = StaticSecret::from(*bytes);
        let made = PublicKey::from(&once);
        let shared = once.diffie_hellman(&self.0);
        if !shared.was_contributory() {
            return Err(Error::Invalid("the notice lock isn't one `byobot server notice_key` made".into()));
        }
        let sealed = seal(&address.padded(), &agreed(&shared, &made, &self.0), &notice_about(account))?;
        Ok([&made.as_bytes()[..], &sealed].concat())
    }
}

/// What opens the addresses, which only the server's owner has: typed like a sign-in key.
pub struct NoticeKey(StaticSecret);

impl NoticeKey {
    /// A new key, as its owner keeps it.
    pub fn make() -> Result<Zeroizing<String>, Error> {
        sign_in_key()
    }

    pub fn read(text: &str) -> Result<NoticeKey, Error> {
        let mut bytes = Zeroizing::new([0; 32]);
        let expanded = Hkdf::<Sha256>::new(None, typed(text).as_bytes()).expand(b"byobot notice key 1", bytes.as_mut());
        expanded.map_err(|_| Error::Store("can't make the notice key".into()))?;
        Ok(NoticeKey(StaticSecret::from(*bytes)))
    }

    pub fn lock(&self) -> NoticeLock {
        NoticeLock(PublicKey::from(&self.0))
    }

    pub fn open(&self, sealed: &[u8], account: &str) -> Option<Address> {
        let (made, text) = sealed.split_first_chunk::<32>()?;
        let made = PublicKey::from(*made);
        let agreed = agreed(&self.0.diffie_hellman(&made), &made, &self.lock().0);
        Address::unpadded(&unseal(text, &agreed, &notice_about(account))?)
    }
}

fn agreed(shared: &x25519_dalek::SharedSecret, made: &PublicKey, lock: &PublicKey) -> Zeroizing<Vec<u8>> {
    Zeroizing::new([*shared.as_bytes(), *made.as_bytes(), *lock.as_bytes()].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(text: &str) -> Address {
        Address::parse(text).unwrap()
    }

    #[test]
    fn only_a_plain_address_is_taken() {
        for good in ["sam@example.com", " sam+byobot@mail.example.com ", "a.b-c_d@example.org"] {
            assert_eq!(address(good).as_str(), good.trim());
        }
        let long = format!("{}@example.com", "a".repeat(LONGEST));
        for bad in [
            "",
            "sam",
            "sam@",
            "@example.com",
            "sam@localhost",
            "sam@example.com, other@example.com",
            "Sam <sam@example.com>",
            "sam@example.com\r\nBcc: other@example.com",
            "\"sam x\"@example.com",
            "sam@[192.0.2.1]",
            "sám@example.com",
            &long,
        ] {
            assert!(Address::parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_sealed_address_opens_only_with_the_notice_key_for_its_account() {
        let made = NoticeKey::make().unwrap();
        let key = NoticeKey::read(&made).unwrap();
        let lock = NoticeLock::parse(&key.lock().text()).unwrap();
        let sam = address("sam@example.com");
        let sealed = lock.seal(&sam, "sam").unwrap();
        assert_eq!(NoticeKey::read(&made.to_uppercase().replace('-', " ")).unwrap().open(&sealed, "sam"), Some(sam));
        assert_eq!(key.open(&sealed, "other"), None);
        assert_eq!(NoticeKey::read(&NoticeKey::make().unwrap()).unwrap().open(&sealed, "sam"), None);
        for at in 0..sealed.len() {
            let mut changed = sealed.clone();
            changed[at] ^= 1;
            assert_eq!(key.open(&changed, "sam"), None, "byte {at}");
        }
        assert_eq!(key.open(&sealed[..31], "sam"), None);
    }

    #[test]
    fn a_sealed_address_shows_neither_itself_nor_its_length_nor_that_two_are_the_same() {
        let lock = NoticeKey::read("example").unwrap().lock();
        let key = Key::random().unwrap();
        let (short, long) = (address("a@example.com"), address("a.much.longer.name@mail.example.com"));
        let sealed = |a: &Address| Sealed::new(a, false, "sam", &lock, &key).unwrap();
        let (one, two, other) = (sealed(&short), sealed(&short), sealed(&long));
        assert!(one.notice != two.notice && one.own != two.own);
        assert_eq!((one.notice.len(), one.own.len()), (other.notice.len(), other.own.len()));
        for kept in [&one.notice, &one.own] {
            assert!(!kept.windows(7).any(|w| w == b"example"));
        }
    }

    #[test]
    fn a_person_s_own_copy_opens_only_with_their_logbook_key() {
        let (key, other) = (Key::random().unwrap(), Key::random().unwrap());
        let sam = address("sam@example.com");
        let sealed = own(&sam, "sam", &key).unwrap();
        assert_eq!(open_own(&sealed, "sam", &key), Some(sam));
        assert_eq!(open_own(&sealed, "sam", &other), None);
        assert_eq!(open_own(&sealed, "other", &key), None);
    }

    #[test]
    fn a_lock_that_would_seal_for_everyone_is_refused() {
        let everyone = NoticeLock::from_bytes(&[0; 32]).unwrap();
        assert!(everyone.seal(&address("sam@example.com"), "sam").is_err());
        assert!(NoticeLock::parse("short").is_none() && NoticeLock::parse("").is_none());
    }
}
