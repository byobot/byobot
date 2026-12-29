//! Apps that sign in here. An app's id is its registration written out, so registering leaves nothing on the server and
//! no number of apps can push another out. Whoever writes an id by hand has only registered another app.

use byobot_core::error::Error;
use byobot_core::table::plain_text;
use data_encoding::BASE64URL_NOPAD;
use serde_json::json;

use super::accounts::{hash, secret};

/// The longest name an app may have, in characters.
const NAME: usize = 100;

/// An app as it registered.
pub struct App {
    pub name: String,
    pub redirect_uris: Vec<String>,
    /// The hash of its secret, if it keeps one.
    pub secret: Option<Vec<u8>>,
}

impl App {
    /// Register an app (RFC 7591): what it's known as, its id, and a secret if it asked to be confidential.
    pub fn register(
        name: &str,
        redirect_uris: &[String],
        confidential: bool,
    ) -> Result<(App, String, Option<String>), Error> {
        let own = secret()?;
        let made = json!([plain_text(name, NAME), redirect_uris, confidential, BASE64URL_NOPAD.encode(&hash(&own))]);
        let id = BASE64URL_NOPAD.encode(made.to_string().as_bytes());
        let app = App::from_id(&id).ok_or_else(|| Error::Invalid("that app can't be registered".into()))?;
        Ok((app, id, confidential.then_some(own)))
    }

    /// The app that registered as `id`; None for an id that registering wouldn't give.
    pub fn from_id(id: &str) -> Option<App> {
        let made = BASE64URL_NOPAD.decode(id.as_bytes()).ok()?;
        let (name, redirect_uris, confidential, own): (String, Vec<String>, bool, String) =
            serde_json::from_slice(&made).ok()?;
        let secret = confidential.then_some(BASE64URL_NOPAD.decode(own.as_bytes()).ok()?);
        let allowed = (1..=10).contains(&redirect_uris.len()) && redirect_uris.iter().all(|u| redirect_allowed(u));
        let name = Some(plain_text(&name, NAME)).filter(|n| !n.is_empty()).unwrap_or_else(|| "an app".into());
        allowed.then_some(App { name, redirect_uris, secret })
    }

    /// Whether it returns only to its own scheme, as an app on a phone does, never to a web address.
    pub fn native(&self) -> bool {
        self.redirect_uris.iter().all(|u| !u.starts_with("https:") && !u.starts_with("http:"))
    }

    /// Whether whoever sent `given` as the app's secret may speak for it. A public app has none to send.
    pub fn proved(&self, given: Option<&str>) -> bool {
        self.secret.as_ref().is_none_or(|own| given.is_some_and(|g| *own == hash(g)))
    }
}

/// A redirect URI an app may register: https, http to this machine, or the app's own scheme (RFC 8252).
pub fn redirect_allowed(uri: &str) -> bool {
    if uri.len() > 2000 || uri.chars().any(|c| c.is_control() || c.is_whitespace() || c == '#') {
        return false;
    }
    let Some((scheme, rest)) = uri.split_once(':') else { return false };
    let scheme_ok = scheme.starts_with(|c: char| c.is_ascii_lowercase())
        && scheme.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "+.-".contains(c));
    if !scheme_ok || rest.is_empty() {
        return false;
    }
    match scheme {
        "https" | "http" => {
            let Ok(parsed) = uri.parse::<axum::http::Uri>() else { return false };
            let Some(host) = parsed.host().filter(|h| !h.is_empty()) else { return false };
            let ip_ok = !host.starts_with('[') || host.trim_matches(['[', ']']).parse::<std::net::Ipv6Addr>().is_ok();
            let authority = parsed.authority().map_or("", |a| a.as_str());
            let port_ok = authority.rsplit_once(':').is_none_or(|(_, p)| p.contains(']') || p.parse::<u16>().is_ok());
            !authority.contains('@')
                && ip_ok
                && port_ok
                && (scheme == "https" || ["localhost", "127.0.0.1", "[::1]", "::1"].contains(&host))
        }
        _ => scheme.contains('.'),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BACK: &str = "http://127.0.0.1:9/cb";

    #[test]
    fn an_id_brings_back_the_app_that_registered() {
        let long = format!("Example\u{202e} {}", "coach ".repeat(40));
        for (name, shown) in [("Example coach", "Example coach"), (" ", "an app"), (&long, &plain_text(&long, 100))] {
            let (app, id, _) = App::register(name, &[BACK.into()], false).unwrap();
            assert_eq!((app.name.as_str(), &app.redirect_uris[..]), (shown.trim(), &[BACK.to_string()][..]));
            assert_ne!(App::register(name, &[BACK.into()], false).unwrap().1, id, "each one its own");
        }
    }

    #[test]
    fn a_confidential_app_proves_its_secret_and_a_public_one_has_none() {
        let (app, _, secret) = App::register("Example coach", &[BACK.into()], true).unwrap();
        assert!(app.proved(secret.as_deref()));
        assert!(!app.proved(Some("wrong")) && !app.proved(None));
        let (public, _, none) = App::register("Example coach", &[BACK.into()], false).unwrap();
        assert!(none.is_none() && public.proved(None));
    }

    #[test]
    fn an_id_written_by_hand_gets_no_further_than_registering() {
        let id = |made: serde_json::Value| BASE64URL_NOPAD.encode(made.to_string().as_bytes());
        assert!(App::from_id(&id(json!(["Example coach", [BACK], false, "AAAA"]))).is_some());
        let eleven = vec![BACK; 11];
        for made in [
            json!(["Example coach", ["http://assistant.example.com/cb"], false, "AAAA"]),
            json!(["Example coach", ["javascript:alert(1)"], false, "AAAA"]),
            json!(["Example coach", [], false, "AAAA"]),
            json!(["Example coach", eleven, false, "AAAA"]),
            json!(["Example coach", [BACK], true, "not base64!"]),
            json!(["Example coach", [BACK], false]),
            json!({}),
        ] {
            assert!(App::from_id(&id(made.clone())).is_none(), "{made}");
        }
        assert!(App::from_id("").is_none() && App::from_id("no such app").is_none());
        let shown = App::from_id(&id(json!(["Example\u{0} \n coach", [BACK], false, "AAAA"]))).unwrap();
        assert_eq!(shown.name, "Example coach");
    }

    #[test]
    fn apps_return_to_https_this_machine_or_their_own_scheme() {
        for ok in [
            "https://assistant.example.com/callback",
            "http://localhost:33418/callback",
            "http://127.0.0.1/cb",
            "http://[::1]:9/cb",
            "com.example.app:/oauth",
        ] {
            assert!(redirect_allowed(ok), "{ok}");
        }
        for bad in [
            "http://assistant.example.com/callback",
            "https://assistant.example.com/cb#frag",
            "https://assistant.example.com/c b",
            "https://assistant.example.com/c\r\nb",
            "https://[not-an-ip]/cb",
            "https://assistant.example.com:99999/cb",
            "https://user:pw@assistant.example.com/cb",
            "javascript:alert(1)",
            "app:/oauth",
            "https:",
            "no scheme",
            "1com.example.app:/oauth",
            "com_example.app:/oauth",
            "com.example.app:/o\u{7f}auth",
            "com.example.app:",
            &format!("https://assistant.example.com/{}", "a".repeat(1971)),
        ] {
            assert!(!redirect_allowed(bad), "{bad}");
        }
        assert!(redirect_allowed(&format!("https://assistant.example.com/{}", "a".repeat(1970))), "2000 characters");
    }
}
