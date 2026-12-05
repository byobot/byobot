//! URL query text, written and read.

/// `fields` as a URL query.
pub fn form(fields: &[(&str, &str)]) -> String {
    let encode = |s: &str| -> String {
        s.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
                b => format!("%{b:02X}"),
            })
            .collect()
    };
    fields.iter().map(|(k, v)| format!("{}={}", encode(k), encode(v))).collect::<Vec<_>>().join("&")
}

/// A query value with its %-escapes and + read.
pub fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        let escaped = b
            .get(i + 1..i + 3)
            .filter(|h| h.iter().all(u8::is_ascii_hexdigit))
            .and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        match (b[i], escaped) {
            (b'+', _) => out.push(b' '),
            (b'%', Some(v)) => {
                out.push(v);
                i += 2;
            }
            (c, _) => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A form or query's fields, in order.
pub fn parse(text: &str) -> Vec<(String, String)> {
    text.split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            (decode(k), decode(v))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fields_survive_a_round_trip() {
        let fields = [("redirect_uri", "com.example.app:/cb?x=1&y=2"), ("state", "a b+c~%")];
        let text = form(&fields);
        assert_eq!(text, "redirect_uri=com.example.app%3A%2Fcb%3Fx%3D1%26y%3D2&state=a%20b%2Bc~%25");
        let back: Vec<(String, String)> = fields.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        assert_eq!(parse(&text), back);
    }

    #[test]
    fn only_two_hex_digits_make_an_escape() {
        assert_eq!(decode("a+b%41%7e"), "a bA~");
        assert_eq!(decode("%4"), "%4");
        assert_eq!(decode("%zz%"), "%zz%");
        assert_eq!(decode("%+4"), "% 4");
        assert_eq!(
            parse("a=1&&b&c=%3D"),
            [("a".into(), "1".into()), ("b".into(), "".into()), ("c".into(), "=".into())]
        );
    }
}
