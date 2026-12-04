//! Canonical JSON: sorted keys, no whitespace, whole numbers written as integers.
//!
//! Byte for byte what the Python core writes (`json.dumps` with `sort_keys`), since ids, MACs and
//! fingerprints hash it.

use std::fmt::{self, Write};

use serde_json::{Number, Value};

use crate::num::Num;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotFinite;

impl fmt::Display for NotFinite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("numbers must be finite, not Infinity or NaN")
    }
}

impl std::error::Error for NotFinite {}

pub fn jcs(value: &Value) -> Result<String, NotFinite> {
    let mut out = String::new();
    write_value(&mut out, value)?;
    Ok(out)
}

fn write_value(out: &mut String, value: &Value) -> Result<(), NotFinite> {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => write_number(out, n)?,
        Value::String(s) => write_string(out, s, false),
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_value(out, item)?;
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (i, key) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_string(out, key, false);
                out.push(':');
                write_value(out, &map[key])?;
            }
            out.push('}');
        }
    }
    Ok(())
}

fn write_number(out: &mut String, n: &Number) -> Result<(), NotFinite> {
    let text = n.to_string();
    if !text.contains(['.', 'e', 'E']) {
        out.push_str(if text == "-0" { "0" } else { &text });
        return Ok(());
    }
    let x: f64 = text.parse().map_err(|_| NotFinite)?;
    if !x.is_finite() {
        return Err(NotFinite);
    }
    if x == 0.0 {
        out.push('0');
    } else if x.fract() == 0.0 && x.abs() < 1e21 {
        write!(out, "{x:.0}").unwrap();
    } else {
        out.push_str(&float_repr(x));
    }
    Ok(())
}

/// A float as Python's `repr` writes it: the shortest digits that read back the same, in
/// scientific notation below 1e-4 and from 1e16.
pub fn float_repr(x: f64) -> String {
    let shortest = format!("{:e}", x.abs());
    let precision = shortest.split_once('e').unwrap().0.len().saturating_sub(2);
    let nearest = format!("{:.precision$e}", x.abs());
    let sci = if nearest.parse::<f64>() == Ok(x.abs()) { nearest } else { shortest };
    let (mantissa, exponent) = sci.split_once('e').unwrap();
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let point = exponent.parse::<i32>().unwrap() + 1;
    let mut out = String::from(if x.is_sign_negative() { "-" } else { "" });
    if point <= -4 || point > 16 {
        out.push_str(&digits[..1]);
        if digits.len() > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        let e = point - 1;
        write!(out, "e{}{:02}", if e < 0 { '-' } else { '+' }, e.abs()).unwrap();
    } else if point <= 0 {
        out.push_str("0.");
        out.push_str(&"0".repeat(point.unsigned_abs() as usize));
        out.push_str(&digits);
    } else {
        let point = point as usize;
        if point >= digits.len() {
            out.push_str(&digits);
            out.push_str(&"0".repeat(point - digits.len()));
            out.push_str(".0");
        } else {
            out.push_str(&digits[..point]);
            out.push('.');
            out.push_str(&digits[point..]);
        }
    }
    out
}

/// What Python's `json.dumps(value, sort_keys=True)` writes, with `compact` its `separators=(",", ":")` and
/// `ensure_ascii=False`.
pub fn dumps(value: &Value, compact: bool) -> String {
    let mut out = String::new();
    write_python(&mut out, value, compact);
    out
}

fn write_python(out: &mut String, value: &Value, compact: bool) {
    let (item, key) = if compact { (",", ":") } else { (", ", ": ") };
    match value {
        Value::Number(n) => match Num::of(n) {
            Num::Int(i) => write!(out, "{i}").unwrap(),
            Num::Float(x) if x.is_infinite() => out.push_str(if x > 0.0 { "Infinity" } else { "-Infinity" }),
            Num::Float(x) => out.push_str(&float_repr(x)),
        },
        Value::String(s) => write_string(out, s, !compact),
        Value::Array(items) => {
            out.push('[');
            for (i, v) in items.iter().enumerate() {
                out.push_str(if i > 0 { item } else { "" });
                write_python(out, v, compact);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (i, k) in keys.into_iter().enumerate() {
                out.push_str(if i > 0 { item } else { "" });
                write_string(out, k, !compact);
                out.push_str(key);
                write_python(out, &map[k], compact);
            }
            out.push('}');
        }
        _ => write_value(out, value).expect("null and booleans are finite"),
    }
}

/// With `ascii`, every character past ASCII escaped too, as `ensure_ascii` does.
fn write_string(out: &mut String, s: &str, ascii: bool) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => write!(out, "\\u{:04x}", c as u32).unwrap(),
            c if ascii && !c.is_ascii() => {
                for unit in c.encode_utf16(&mut [0; 2]) {
                    write!(out, "\\u{unit:04x}").unwrap();
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn canon(text: &str) -> String {
        jcs(&serde_json::from_str(text).unwrap()).unwrap()
    }

    #[test]
    fn sorts_keys_and_drops_whitespace() {
        assert_eq!(canon(r#"{"b": 1, "a": [true, null]}"#), r#"{"a":[true,null],"b":1}"#);
    }

    #[test]
    fn writes_whole_floats_as_integers() {
        assert_eq!(
            canon("[225.0, -0.0, 1e20, 1e21, 123456789012345678901234567890]"),
            "[225,0,100000000000000000000,1e+21,123456789012345678901234567890]"
        );
    }

    #[test]
    fn writes_other_floats_as_python_does() {
        assert_eq!(
            canon("[0.1, 1.5e-7, 0.0001, 0.00001, 1234.5, 1.5e300, -2.5]"),
            "[0.1,1.5e-07,0.0001,1e-05,1234.5,1.5e+300,-2.5]"
        );
        assert_eq!(canon("[8796093022208.8125, 5.9604644775390625e-08]"), "[8796093022208.812,5.960464477539063e-08]");
    }

    #[test]
    fn writes_a_float_as_python_reprs_it() {
        assert_eq!(
            (float_repr(0.0), float_repr(-0.0), float_repr(1e16)),
            ("0.0".into(), "-0.0".into(), "1e+16".into())
        );
    }

    #[test]
    fn escapes_only_what_python_escapes() {
        assert_eq!(jcs(&json!("a\"b\\c\n\u{1}é\u{7f}\u{2028}")).unwrap(), "\"a\\\"b\\\\c\\n\\u0001é\u{7f}\u{2028}\"");
    }

    #[test]
    fn refuses_numbers_too_large_for_a_float() {
        assert_eq!(jcs(&serde_json::from_str("1e400").unwrap()), Err(NotFinite));
    }
}
