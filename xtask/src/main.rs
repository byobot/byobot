//! Developer commands: `cargo xtask gen [--check]` and `cargo xtask whoop-snapshot <openapi.json>`.

#[cfg(test)]
mod contrast;
mod mascot;
#[cfg(test)]
mod release;
mod swift;
mod whoop;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::Value;

/// A file `gen` writes: its path from the repository root and its content.
pub struct Output {
    pub path: String,
    pub bytes: Vec<u8>,
}

impl Output {
    pub fn text(path: &str, text: String) -> Self {
        Output { path: path.into(), bytes: text.into_bytes() }
    }
}

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf()
}

pub fn read_json(path: &str) -> Value {
    let full = root().join(path);
    let text = std::fs::read_to_string(&full).unwrap_or_else(|e| panic!("{}: {e}", full.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", full.display()))
}

/// A number as Python's `repr` writes a float, as the generated files have it.
pub fn float(x: f64) -> String {
    let sci = format!("{x:e}");
    let (mantissa, exp) = sci.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let (sign, mantissa) = mantissa.strip_prefix('-').map_or(("", mantissa), |m| ("-", m));
    let digits = mantissa.replace('.', "");
    if !(-4..16).contains(&exp) {
        let rest = if digits.len() > 1 { format!("{}.{}", &digits[..1], &digits[1..]) } else { digits };
        return format!("{sign}{rest}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs());
    }
    if exp < 0 {
        return format!("{sign}0.{}{digits}", "0".repeat((-exp - 1) as usize));
    }
    let point = exp as usize + 1;
    if digits.len() <= point {
        format!("{sign}{digits}{}.0", "0".repeat(point - digits.len()))
    } else {
        format!("{sign}{}.{}", &digits[..point], &digits[point..])
    }
}

fn generate(check: bool) -> ExitCode {
    let mut stale = false;
    for out in swift::outputs().into_iter().chain(mascot::outputs()) {
        let path = root().join(&out.path);
        if std::fs::read(&path).is_ok_and(|have| have == out.bytes) {
            continue;
        }
        if check {
            eprintln!("{} is out of date; run `cargo xtask gen`", out.path);
            stale = true;
        } else {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &out.bytes).unwrap();
            println!("wrote {}", out.path);
        }
    }
    if stale { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["gen"] => generate(false),
        ["gen", "--check"] => generate(true),
        ["whoop-snapshot", openapi] => {
            let doc: Value = serde_json::from_str(&std::fs::read_to_string(openapi).unwrap()).unwrap();
            let out = whoop::snapshot(&doc);
            std::fs::write(root().join(&out.path), &out.bytes).unwrap();
            println!("wrote {}", out.path);
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("usage: cargo xtask gen [--check] | cargo xtask whoop-snapshot <openapi.json>");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn floats_read_as_python_writes_them() {
        for (x, want) in [
            (1.0, "1.0"),
            (0.35, "0.35"),
            (1609.344, "1609.344"),
            (1e6, "1000000.0"),
            (0.0001, "0.0001"),
            (0.00001, "1e-05"),
            (1e16, "1e+16"),
            (0.621371192237334, "0.621371192237334"),
            (-2.5, "-2.5"),
        ] {
            assert_eq!(super::float(x), want);
        }
    }
}
