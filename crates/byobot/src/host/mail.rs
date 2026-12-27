//! Sending mail through the mail service a server's owner set, which is on once all of its settings are.

use std::time::Duration;

use byobot_core::error::Error;
use lettre::message::Mailbox;
use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::extension::ClientId;
use lettre::{Message, SmtpTransport, Transport};

use super::accounts::secret;
use super::email::{Address, NoticeLock};

/// How long the mail service may take over each step of a message.
const PATIENCE: Duration = Duration::from_secs(8);
const SETTINGS: [&str; 4] = ["BYOBOT_MAIL_SERVER", "BYOBOT_MAIL_USERNAME", "BYOBOT_MAIL_PASSWORD", "BYOBOT_MAIL_FROM"];
const LOCK: &str = "BYOBOT_NOTICE_LOCK";

pub struct Mail {
    service: SmtpTransport,
    from: Mailbox,
}

/// What a server that asks people for an email address needs: how to send, and what seals the addresses it keeps.
pub struct Asks {
    pub mail: Mail,
    pub lock: NoticeLock,
}

impl Asks {
    /// From the environment that `get` reads; None if nothing is set, so the server asks nobody.
    pub fn from_settings(get: impl Fn(&str) -> Option<String>) -> Result<Option<Asks>, Error> {
        let lock = get(LOCK);
        if lock.is_none() && SETTINGS.iter().all(|name| get(name).is_none()) {
            return Ok(None);
        }
        let lock = lock.ok_or_else(|| missing(LOCK))?;
        let lock = NoticeLock::parse(&lock)
            .ok_or_else(|| Error::Invalid(format!("{LOCK} isn't a lock that `byobot server notice_key` made")))?;
        Ok(Some(Asks { mail: Mail::from_settings(get)?, lock }))
    }
}

fn missing(name: &str) -> Error {
    let names = SETTINGS.join(", ");
    Error::Invalid(format!("{name} isn't set; asking for email needs all of {names} and {LOCK}, or none of them"))
}

impl Mail {
    pub fn from_settings(get: impl Fn(&str) -> Option<String>) -> Result<Mail, Error> {
        let [server, username, password, from] = SETTINGS.map(|name| get(name).ok_or_else(|| missing(name)));
        let from: Mailbox = from?.parse().map_err(|_| {
            Error::Invalid("BYOBOT_MAIL_FROM is an address, such as byobot <hello@byobot.example.com>".into())
        })?;
        let hello = ClientId::Domain(from.email.domain().into());
        let service = service(&server?)?
            .credentials(Credentials::new(username?, password?))
            .hello_name(hello)
            .timeout(Some(PATIENCE))
            .build();
        Ok(Mail { service, from })
    }

    /// Send plain `text` to one address. Neither the address nor what the mail service answered is logged, since its
    /// answers quote addresses.
    pub fn send(&self, to: &Address, subject: &str, text: &str) -> Result<(), Error> {
        let bad = |e: &dyn std::fmt::Display| Error::Store(format!("a message: {e}"));
        let to = to.as_str().parse().map_err(|_| bad(&"its address"))?;
        let message = Message::builder()
            .from(self.from.clone())
            .to(Mailbox::new(None, to))
            .subject(subject)
            .message_id(Some(format!("<{}@{}>", secret()?, self.from.email.domain())))
            .header(ContentType::TEXT_PLAIN)
            .body(text.to_string())
            .map_err(|e| bad(&e))?;
        self.service.send(&message).map(drop).map_err(|e| {
            let status = e.status().map(|s| s.to_string());
            tracing::error!(status, timeout = e.is_timeout(), tls = e.is_tls(), "the mail service took no message");
            Error::Upstream("the email couldn't be sent; try again in a few minutes".into())
        })
    }
}

/// The mail service at `host[:port]`, over TLS from the first byte unless its port is one that starts in plain text and
/// then has to switch. Only one on this machine may stay in plain text.
fn service(server: &str) -> Result<lettre::transport::smtp::SmtpTransportBuilder, Error> {
    let bad =
        || Error::Invalid(format!("BYOBOT_MAIL_SERVER is host or host:port, such as smtp.example.com, not {server:?}"));
    let (host, port) = match server.split_once(':') {
        Some((host, port)) => (host, port.parse().map_err(|_| bad())?),
        None => (server, 465),
    };
    if host.is_empty() || !host.chars().all(|c| c.is_ascii_alphanumeric() || ".-".contains(c)) {
        return Err(bad());
    }
    let service = match (host, port) {
        ("localhost" | "127.0.0.1", _) => Ok(SmtpTransport::builder_dangerous(host)),
        (_, 587 | 2587) => SmtpTransport::starttls_relay(host),
        _ => SmtpTransport::relay(host),
    };
    Ok(service.map_err(|_| bad())?.port(port))
}

#[cfg(test)]
pub mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::mpsc::{Receiver, channel};

    use super::super::email::NoticeKey;
    use super::*;

    /// A mail service on this machine that takes every message, or refuses each one to an address that has `refuse` in
    /// it. Each message it took comes out of the receiver.
    pub fn postbox(refuse: &'static str) -> (String, Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = listener.local_addr().unwrap().to_string();
        let (took, messages) = channel();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let stream = stream.unwrap();
                let mut say = stream.try_clone().unwrap();
                say.write_all(b"220 ready\r\n").unwrap();
                let (mut message, mut inside) = (String::new(), false);
                for line in BufReader::new(stream).lines().map_while(Result::ok) {
                    let answer = match line.as_str() {
                        "." if inside => {
                            inside = false;
                            let _ = took.send(std::mem::take(&mut message));
                            "250 taken"
                        }
                        text if inside => {
                            message += &format!("{text}\n");
                            continue;
                        }
                        "DATA" => {
                            inside = true;
                            "354 go on"
                        }
                        text if text.starts_with("EHLO") => "250-here\r\n250 AUTH PLAIN",
                        text if text.starts_with("AUTH") => "235 in",
                        text if text.starts_with("RCPT") && !refuse.is_empty() && text.contains(refuse) => "550 no",
                        "QUIT" => "221 bye",
                        _ => "250 ok",
                    };
                    if say.write_all(format!("{answer}\r\n").as_bytes()).is_err() {
                        break;
                    }
                }
            }
        });
        (at, messages)
    }

    /// The settings of a server that sends through the mail service at `server`, and its notice key.
    pub fn settings(server: &str) -> (impl Fn(&str) -> Option<String> + use<>, String) {
        let key = NoticeKey::make().unwrap();
        let lock = NoticeKey::read(&key).unwrap().lock().text();
        let server = server.to_string();
        let get = move |name: &str| {
            Some(match name {
                "BYOBOT_MAIL_SERVER" => server.clone(),
                "BYOBOT_MAIL_FROM" => "byobot <hello@byobot.example.com>".into(),
                "BYOBOT_NOTICE_LOCK" => lock.clone(),
                _ => "example".into(),
            })
        };
        (get, key.to_string())
    }

    #[test]
    fn a_message_says_who_it_s_from_and_goes_to_one_address() {
        let (at, messages) = postbox("");
        let mail = Mail::from_settings(settings(&at).0).unwrap();
        mail.send(&Address::parse("sam@example.com").unwrap(), "407218 is your byobot code", "It works.").unwrap();
        let took = messages.recv().unwrap();
        for line in
            ["From: byobot <hello@byobot.example.com>", "To: sam@example.com", "Subject: 407218 is your byobot code"]
        {
            assert!(took.contains(&format!("{line}\n")), "{took}");
        }
        assert!(took.contains("Message-ID: <") && took.contains("@byobot.example.com>\n") && took.contains("Date: "));
        assert!(took.ends_with("\n\nIt works.\n"), "{took}");
    }

    #[test]
    fn a_refused_message_says_nothing_of_the_address() {
        let (at, _) = postbox("example.com");
        let mail = Mail::from_settings(settings(&at).0).unwrap();
        let e = mail.send(&Address::parse("sam@example.com").unwrap(), "Hello", "Hello").unwrap_err();
        assert!(matches!(&e, Error::Upstream(m) if !m.contains("example")), "{e}");
    }

    #[test]
    fn a_server_asks_for_email_only_with_every_setting() {
        assert!(Asks::from_settings(|_| None).unwrap().is_none());
        let (get, _) = settings("smtp.example.com");
        assert!(Asks::from_settings(&get).unwrap().is_some());
        for gone in SETTINGS.into_iter().chain([LOCK]) {
            let e = Asks::from_settings(|name| get(name).filter(|_| name != gone)).err().unwrap();
            assert!(e.to_string().starts_with(gone), "{e}");
        }
        for (name, bad) in
            [(LOCK, "short"), ("BYOBOT_MAIL_FROM", "nobody"), ("BYOBOT_MAIL_SERVER", "https://example.com")]
        {
            let e = Asks::from_settings(|n| if n == name { Some(bad.into()) } else { get(n) }).err().unwrap();
            assert!(e.to_string().starts_with(name), "{e}");
        }
    }
}
