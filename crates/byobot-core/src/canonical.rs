//! Canonical JSON as RFC 8785 writes it: keys sorted by UTF-16 code units, no whitespace, numbers
//! as ECMAScript writes a double.

use std::cmp::Ordering;
use std::fmt;

use serde_json::{Number, Value};

/// A number that isn't a finite double, or one written without a fraction or exponent that its double doesn't write
/// back the same.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadNumber;

impl fmt::Display for BadNumber {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(
            "numbers must be finite, and one without a fraction or exponent must read back the same from a double",
        )
    }
}

impl std::error::Error for BadNumber {}

pub fn jcs(value: &Value) -> Result<String, BadNumber> {
    let mut out = String::new();
    write_value(&mut out, value)?;
    Ok(out)
}

/// Orders keys as RFC 8785 sorts them.
fn key_order(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

fn write_value(out: &mut String, value: &Value) -> Result<(), BadNumber> {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&number(n)?),
        Value::String(s) => write_string(out, s),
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
            keys.sort_by(|a, b| key_order(a, b));
            out.push('{');
            for (i, key) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_string(out, key);
                out.push(':');
                write_value(out, &map[key])?;
            }
            out.push('}');
        }
    }
    Ok(())
}

/// Whether two values are equal as JSON: numbers by value, everything else exactly.
pub(crate) fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same(x, y)),
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, x)| b.get(k).is_some_and(|y| same(x, y)))
        }
        _ => a == b,
    }
}

/// The number as ECMAScript writes its double, refusing what a double can't hold.
fn number(n: &Number) -> Result<String, BadNumber> {
    let text = n.to_string();
    let x: f64 = text.parse().map_err(|_| BadNumber)?;
    let whole = !text.contains(['.', 'e', 'E']);
    if !x.is_finite() || whole && format!("{x:.0}") != text && es(x)? != text {
        return Err(BadNumber);
    }
    es(x)
}

/// A double as ECMAScript's `Number.prototype.toString` writes it.
fn es(x: f64) -> Result<String, BadNumber> {
    if x == 0.0 {
        return Ok("0".into());
    }
    let (digits, n) = shortest(x.abs())?;
    let k = digits.len() as i32;
    let sign = if x < 0.0 { "-" } else { "" };
    Ok(if k <= n && n <= 21 {
        format!("{sign}{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{sign}{}.{}", &digits[..n as usize], &digits[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("{sign}0.{}{digits}", "0".repeat(-n as usize))
    } else {
        let rest = if k > 1 { format!(".{}", &digits[1..]) } else { String::new() };
        format!("{sign}{}{rest}e{}{}", &digits[..1], if n > 0 { "+" } else { "-" }, (n - 1).abs())
    })
}

/// The fewest digits that read back as `x`, the nearest such when several do, and where the
/// decimal point goes: `x` is `0.digits × 10^point`.
fn shortest(x: f64) -> Result<(String, i32), BadNumber> {
    let short = format!("{x:e}");
    let (coeff, _) = short.split_once('e').ok_or(BadNumber)?;
    let precision = coeff.len().saturating_sub(2);
    let nearest = format!("{x:.precision$e}");
    let sci = if nearest.parse::<f64>() == Ok(x) { nearest } else { short };
    let (mantissa, exponent) = sci.split_once('e').ok_or(BadNumber)?;
    let exp = exponent.parse::<i32>().map_err(|_| BadNumber)?;
    Ok((mantissa.replace('.', ""), exp + 1))
}

fn write_string(out: &mut String, s: &str) {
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
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn canon(text: &str) -> Result<String, BadNumber> {
        jcs(&serde_json::from_str(text).unwrap())
    }

    #[test]
    fn values_are_the_same_with_numbers_compared_by_value() {
        assert!(same(&json!([1, {"a": [2.0]}]), &json!([1.0, {"a": [2]}])));
        assert!(!same(&json!([1]), &json!([1, 2])));
        assert!(!same(&json!({"a": 1}), &json!({"a": 1, "b": 2})));
        assert!(!same(&json!({"a": 1}), &json!({"b": 1})));
        assert!(!same(&json!(["1"]), &json!([1])));
    }

    #[test]
    fn sorts_keys_by_utf16_code_units() {
        assert_eq!(canon(r#"{"b": 1, "a": [true, null]}"#).unwrap(), r#"{"a":[true,null],"b":1}"#);
        assert_eq!(jcs(&json!({"\u{ff61}": 1, "\u{1f600}": 2})).unwrap(), "{\"\u{1f600}\":2,\"\u{ff61}\":1}");
    }

    #[test]
    fn writes_numbers_as_ecmascript_does() {
        assert_eq!(
            canon("[225.0, -0.0, 1e20, 1e21, 0.1, 1.5e-7, 0.000001, 0.0000001, 1234.5, 1.5e300, -2.5]").unwrap(),
            "[225,0,100000000000000000000,1e+21,0.1,1.5e-7,0.000001,1e-7,1234.5,1.5e+300,-2.5]"
        );
        assert_eq!(
            canon("[8796093022208.8125, 5.9604644775390625e-08]").unwrap(),
            "[8796093022208.812,5.960464477539063e-8]"
        );
    }

    #[test]
    fn refuses_numbers_a_double_cant_hold() {
        for bad in ["1e400", "9007199254740993", "123456789012345678901234567890"] {
            assert_eq!(canon(bad), Err(BadNumber), "{bad}");
        }
        assert_eq!(
            canon("[9007199254740992, -0, 295147905179352830000]").unwrap(),
            "[9007199254740992,0,295147905179352830000]"
        );
    }

    #[test]
    fn escapes_only_quotes_backslashes_and_controls() {
        assert_eq!(jcs(&json!("a\"b\\c\n\u{1}é\u{7f}\u{2028}")).unwrap(), "\"a\\\"b\\\\c\\n\\u0001é\u{7f}\u{2028}\"");
    }
}
