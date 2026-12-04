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
