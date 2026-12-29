//! Writing to everyone on a server, such as about a break-in. Only who holds the notice key reads the addresses, so it
//! also works from a backup on another computer once the server can't be trusted.

use std::path::Path;

use byobot_core::error::Error;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use super::email::{Address, NoticeKey};
use super::host_db;
use super::mail::Mail;
use crate::home::{Home, tilde};

/// A notice as its file gives it: the subject on the first line, then the message.
struct Notice {
    subject: String,
    text: String,
}

impl Notice {
    fn read(path: &Path) -> Result<Notice, Error> {
        let text = std::fs::read_to_string(path).map_err(|e| Error::Invalid(format!("{}: {e}", tilde(path))))?;
        let (subject, text) = text.split_once('\n').unwrap_or((&text, ""));
        let (subject, text) = (subject.trim(), text.trim());
        if subject.is_empty() || text.is_empty() {
            let shape = "a notice's file has its subject on the first line and the message under it";
            return Err(Error::Invalid(shape.into()));
        }
        Ok(Notice { subject: subject.into(), text: format!("{text}\n") })
    }
}

fn people(n: usize) -> String {
    if n == 1 { "1 person".into() } else { format!("{n} people") }
}

/// A new notice key, which the owner keeps away from the server, and the lock the server seals addresses with.
pub fn key() -> Result<Value, Error> {
    let key = NoticeKey::make()?;
    let lock = NoticeKey::read(&key)?.lock().text();
    Ok(json!({"notice_key": *key, "notice_lock": lock,
        "note": "Save the key in your password manager and never on the server. Put the lock in the server's settings as \
                 BYOBOT_NOTICE_LOCK."}))
}

/// Send the notice in the file at `path` to everyone with an address, or only to a named profile, each in a message of
/// their own. `ask` gets the notice key, and `confirm` shows what would go out and answers whether it should.
pub fn send(
    home: &Home,
    path: &Path,
    mail: &Mail,
    ask: impl FnOnce() -> Result<Zeroizing<String>, Error>,
    confirm: impl FnOnce(&str) -> Result<bool, Error>,
) -> Result<Value, Error> {
    let notice = Notice::read(path)?;
    let key = NoticeKey::read(&ask()?)?;
    let mut everyone = host_db(home)?.emails(&key)?;
    if let Some(only) = &home.profile {
        everyone.retain(|(name, ..)| name == only);
    }
    let (mut to, mut unreached): (Vec<(String, Address)>, Vec<String>) = (vec![], vec![]);
    let mut unconfirmed = vec![];
    for (name, address, confirmed) in everyone {
        let Some(address) = address else {
            unreached.push(name);
            continue;
        };
        if !confirmed {
            unconfirmed.push(name.clone());
        }
        to.push((name, address));
    }
    if to.is_empty() {
        return Err(Error::NotFound("this key opens no address here, so there's nobody to write to".into()));
    }
    let names: Vec<&str> = to.iter().map(|(name, _)| name.as_str()).collect();
    let line = |what: &str, names: &[String]| match names {
        [] => String::new(),
        names => format!("{what}: {}\n", names.join(", ")),
    };
    let shown = format!(
        "Subject: {}\n\n{}\nTo {}: {}\n{}{}",
        notice.subject,
        notice.text,
        people(to.len()),
        names.join(", "),
        line("Of those, not confirmed", &unconfirmed),
        line("No address", &unreached),
    );
    if !confirm(&shown)? {
        return Err(Error::Invalid("nothing was sent".into()));
    }
    let mut failed = vec![];
    for (name, address) in &to {
        if mail.send(address, &notice.subject, &notice.text).is_err() {
            failed.push(name.as_str());
        }
    }
    Ok(json!({"sent": to.len() - failed.len(), "failed": failed, "no_address": unreached}))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::super::accounts::tests::join;
    use super::super::accounts::{for_backup, secret};
    use super::super::email::Sealed;
    use super::super::mail::tests::{postbox, settings};
    use super::*;

    const TEXT: &str = "Someone got into the byobot server\n\nHere is what they could read.\n";

    /// A home with three accounts, of which two gave an address, and a notice to send them.
    struct Test {
        home: Home,
        file: PathBuf,
        key: Zeroizing<String>,
    }

    impl Test {
        fn new() -> Test {
            let root = std::env::temp_dir().join(format!("byobot-notice-{}", secret().unwrap()));
            let home = Home { dir: root.clone(), root, profile: None };
            let mut db = host_db(&home).unwrap();
            let key = NoticeKey::make().unwrap();
            let lock = NoticeKey::read(&key).unwrap().lock();
            for (name, address) in
                [("alex", Some("alex@example.com")), ("robin", None), ("sam", Some("sam@example.org"))]
            {
                let opens = join(&mut db, name, name);
                if let Some(address) = address {
                    let address = Address::parse(address).unwrap();
                    db.set_email(name, &Sealed::new(&address, name == "sam", name, &lock, &opens.key).unwrap())
                        .unwrap();
                }
            }
            let file = home.root.join("notice.txt");
            std::fs::write(&file, TEXT).unwrap();
            Test { home, file, key }
        }

        fn send(&self, mail: &Mail, key: &str, yes: bool) -> Result<Value, Error> {
            let key = Zeroizing::new(key.to_string());
            send(
                &self.home,
                &self.file,
                mail,
                || Ok(key),
                |shown| {
                    assert!(shown.starts_with("Subject: Someone got into the byobot server\n\nHere is"), "{shown}");
                    assert!(!shown.contains('@'), "{shown}");
                    let who = "To 2 people: alex, sam\nOf those, not confirmed: alex\nNo address: robin\n";
                    assert!(self.home.profile.is_some() || shown.ends_with(who), "{shown}");
                    Ok(yes)
                },
            )
        }
    }

    impl Drop for Test {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.home.root);
        }
    }

    #[test]
    fn a_notice_goes_to_each_person_alone_and_names_who_it_missed() {
        let mut t = Test::new();
        let (at, messages) = postbox("example.org");
        let mail = Mail::from_settings(settings(&at).0).unwrap();
        assert!(t.send(&mail, &t.key, false).is_err());
        assert!(messages.try_recv().is_err(), "nothing goes out before the owner says so");
        let sent = t.send(&mail, &t.key, true).unwrap();
        assert_eq!(sent, json!({"sent": 1, "failed": ["sam"], "no_address": ["robin"]}));
        let message = messages.recv().unwrap();
        assert!(message.contains("To: alex@example.com\n") && !message.contains("example.org"), "{message}");
        assert!(message.ends_with("\n\nHere is what they could read.\n"), "{message}");
        assert!(messages.try_recv().is_err());

        t.home.profile = Some("robin".into());
        assert!(matches!(t.send(&mail, &t.key, true), Err(Error::NotFound(_))));
    }

    #[test]
    fn a_notice_goes_out_from_a_backup_too() {
        let t = Test::new();
        let copy = t.home.root.join("copy");
        std::fs::create_dir_all(&copy).unwrap();
        let to = copy.join("host.db");
        let db = rusqlite::Connection::open(t.home.root.join("host.db")).unwrap();
        db.execute("VACUUM INTO ?", [to.to_string_lossy()]).unwrap();
        for_backup(&to).unwrap();
        let (at, messages) = postbox("");
        let mail = Mail::from_settings(settings(&at).0).unwrap();
        let there = Home { dir: copy.clone(), root: copy, profile: None };
        let sent = send(&there, &t.file, &mail, || Ok(t.key.clone()), |_| Ok(true)).unwrap();
        assert_eq!((&sent["sent"], messages.iter().take(2).count()), (&json!(2), 2));
    }

    #[test]
    fn a_notice_needs_the_right_key_and_a_subject_and_a_message() {
        let t = Test::new();
        let mail = Mail::from_settings(settings("127.0.0.1:9").0).unwrap();
        assert!(matches!(t.send(&mail, "another", true), Err(Error::NotFound(_))));
        for text in ["", "Only a subject", "Only a subject\n\n", "\nNo subject"] {
            std::fs::write(&t.file, text).unwrap();
            assert!(matches!(t.send(&mail, &t.key, true), Err(Error::Invalid(_))), "{text:?}");
        }
    }
}
