//! The server's few web pages: signing in to approve an app, and saving a sign-in key from a link.

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use data_encoding::BASE64;
use sha2::{Digest, Sha256};

/// Text safe to put in HTML.
pub fn escape(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            '\'' => "&#39;".into(),
            c => c.to_string(),
        })
        .collect()
}

/// The turtle and wordmark, drawn from the mascot's pixel grid by `cargo xtask gen`.
const MARK: &str = include_str!("../../../../brand/byobot_mark.svg");

/// The app's look: the mascot's ink and white, its pink accent, square edges and monospaced type, light or dark.
const STYLE: &str = ":root{color-scheme:light dark;--bg:#FFFFFF;--fg:#18191E;--accent:#E11273;--wrong:#EA0C00}\
     @media(prefers-color-scheme:dark){:root{--bg:#18191E;--fg:#FFFFFF;--accent:#F25FA4;--wrong:#FF5D53}}\
     body{font:16px/1.5 ui-monospace,SFMono-Regular,Menlo,monospace;max-width:30rem;margin:0 auto;\
     padding:2.5rem 1.25rem;overflow-wrap:anywhere;background:var(--bg);color:var(--fg)}\
     svg{display:block;width:18rem;max-width:100%;height:auto;margin:0 auto 2.5rem}\
     h1{font-size:1.5rem;line-height:1.25;margin:0 0 1.25rem}\
     label{display:block;font-weight:bold}\
     label:has([type=checkbox]){display:flex;gap:.6rem;align-items:center;font-weight:normal}\
     input{font:inherit;color:inherit;background:var(--bg);width:100%;box-sizing:border-box;padding:.6rem;\
     margin:.35rem 0 1.25rem;border:2px solid var(--fg);border-radius:0}\
     input[type=checkbox]{flex:none;width:1.25rem;height:1.25rem;margin:0;accent-color:#E11273}\
     button,.get{font:inherit;font-weight:bold;display:inline-block;padding:.6rem 1.25rem;\
     margin:.25rem 1rem .5rem 0;border:2px solid var(--fg);border-radius:0;background:#E11273;color:#FFFFFF;\
     box-shadow:4px 4px 0 var(--fg);cursor:pointer;text-decoration:none}\
     .get{display:block;text-align:center;margin:0 0 .9rem}\
     .get+p{font-size:.9rem;text-align:center;margin:0 0 2.25rem}\
     .quiet{display:block;text-align:center;font-weight:bold;padding:.8rem 1rem;margin:0 0 .7rem;\
     color:var(--accent);background:color-mix(in srgb,var(--accent) 12%,transparent);text-decoration:none}\
     :focus-visible{outline:3px solid var(--accent);outline-offset:3px}\
     .wrong{color:var(--wrong);font-weight:bold}";

/// What a page may load and run.
const POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'";

/// A page. `body` is HTML; anything in it from a request must already be escaped.
pub fn page(status: StatusCode, title: &str, body: &str) -> Response {
    whole(status, title, "", body, POLICY)
}

/// A page whose link shows as `preview` where it's shared, HTML for its head, and that runs `script` and nothing else.
pub fn shared_page(title: &str, preview: &str, body: &str, script: &str) -> Response {
    let hash = BASE64.encode(&Sha256::digest(script.as_bytes()));
    let policy = format!("{POLICY}; script-src 'sha256-{hash}'");
    whole(StatusCode::OK, title, preview, &format!("{body}<script>{script}</script>"), &policy)
}

fn whole(status: StatusCode, title: &str, head: &str, body: &str, policy: &str) -> Response {
    let html = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{title} · byobot</title>\
         {head}<style>{STYLE}</style></head><body>{MARK}<h1>{title}</h1>{body}</body></html>",
        title = escape(title)
    );
    let mut response = (status, html).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
    if let Ok(policy) = HeaderValue::from_str(policy) {
        headers.insert(header::CONTENT_SECURITY_POLICY, policy);
    }
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    response
}

/// A page that only says something.
pub fn message(status: StatusCode, title: &str, text: &str) -> Response {
    page(status, title, &format!("<p>{}</p>", escape(text)))
}

/// Hidden fields that carry a request's parameters through a form.
pub fn hidden(fields: &[(String, String)]) -> String {
    fields
        .iter()
        .map(|(k, v)| format!("<input type=\"hidden\" name=\"{}\" value=\"{}\">", escape(k), escape(v)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{STYLE, escape};

    #[test]
    fn text_from_a_request_cant_become_html() {
        assert_eq!(escape("<a href='x'>\"&"), "&lt;a href=&#39;x&#39;&gt;&quot;&amp;");
    }

    #[test]
    fn pages_take_the_mascot_s_colors() {
        let m: serde_json::Value = serde_json::from_str(include_str!("../../../../brand/mascot.json")).unwrap();
        let hex = |v: &serde_json::Value| v.as_str().unwrap().to_owned();
        for color in [&m["palette"]["#"]["hex"], &m["palette"]["w"]["hex"], &m["accent"]["light"], &m["accent"]["dark"]]
        {
            assert!(STYLE.contains(&hex(color)), "the page style lacks the mascot's {color}");
        }
    }
}
