//! JSON as the model compares it: canonical text, RFC 7386 merge patches, and decimals for reads.

use serde_json::{Map, Number, Value};

use crate::time;

/// JSON with sorted keys, where 5 and 5.0 are the same number, as they are in JSON.
pub fn canonical(value: &Value) -> String {
    let mut out = String::new();
    write(value, &mut out);
    out
}

fn write(value: &Value, out: &mut String) {
    match value {
        Value::Number(n) => out.push_str(&number(n)),
        Value::Array(items) => {
            out.push('[');
            for (i, v) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write(v, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            out.push('{');
            for (i, k) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String(k.clone()).to_string());
                out.push(':');
                write(&map[k], out);
            }
            out.push('}');
        }
        other => out.push_str(&other.to_string()),
    }
}

fn number(n: &Number) -> String {
    if let Some(i) = n.as_i64() {
        return i.to_string();
    }
    if let Some(u) = n.as_u64() {
        return u.to_string();
    }
    let f = n.as_f64().unwrap_or(f64::NAN);
    if f.fract() == 0.0 && f.abs() < 9.0e15 { (f as i64).to_string() } else { f.to_string() }
}

/// RFC 7386: objects merge key by key, null removes a key, anything else replaces.
pub fn merge_patch(target: &Value, patch: &Value) -> Value {
    let Value::Object(patch) = patch else { return patch.clone() };
    let mut out = match target {
        Value::Object(t) => t.clone(),
        _ => Map::new(),
    };
    for (k, v) in patch {
        if v.is_null() {
            out.remove(k);
        } else {
            let merged = merge_patch(out.get(k).unwrap_or(&Value::Null), v);
            out.insert(k.clone(), merged);
        }
    }
    Value::Object(out)
}

/// A number as an exact decimal, to the thousandth, so 9000 and 9000.0 read alike.
pub fn num(value: f64) -> String {
    let text = format!("{value:.3}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".into() } else { text.into() }
}

/// A timestamp in UTC with nine fraction digits, so plain string order is time order across offsets.
pub fn instant_key(text: &str) -> Option<String> {
    let t = time::parse(text)?;
    let whole = t.micros.div_euclid(1_000_000) * 1_000_000;
    let fraction: String =
        text[19..].strip_prefix('.').unwrap_or("").chars().take_while(char::is_ascii_digit).collect();
    let stamp = time::format(whole, 0);
    Some(format!("{}.{fraction:0<9}Z", &stamp[..19]))
}

/// A JSON number as a float; booleans and strings are not numbers.
pub fn float(value: &Value) -> Option<f64> {
    value.as_number().and_then(Number::as_f64)
}
