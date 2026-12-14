//! Running the built `byobot` with its own home.

#![allow(dead_code)]

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

pub const BIN: &str = env!("CARGO_BIN_EXE_byobot");

/// A fresh byobot home, removed when dropped.
pub struct Home(pub PathBuf);

impl Home {
    pub fn new() -> Home {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "byobot-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        Home(dir)
    }

    pub fn command(&self) -> Command {
        let mut c = Command::new(BIN);
        c.env("BYOBOT_HOME", &self.0).env("BYOBOT_CREDENTIALS", "file");
        for var in
            ["BYOBOT_PROFILE", "BYOBOT_ACTOR", "BYOBOT_LOG", "BYOBOT_WHOOP_CLIENT_ID", "BYOBOT_WHOOP_CLIENT_SECRET"]
        {
            c.env_remove(var);
        }
        c
    }

    pub fn run(&self, args: &[&str]) -> Output {
        self.run_with(args, "")
    }

    pub fn run_with(&self, args: &[&str], stdin: &str) -> Output {
        let mut child = self
            .command()
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("byobot runs");
        child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
        child.wait_with_output().unwrap()
    }

    /// The answer of a command that should work.
    pub fn ok(&self, args: &[&str]) -> Value {
        answer(&self.run(args))
    }

    /// The JSON error of a command that should fail.
    pub fn err(&self, args: &[&str]) -> Value {
        refusal(&self.run(args))
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn answer(out: &Output) -> Value {
    assert!(out.status.success(), "failed: {}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).expect("stdout is JSON")
}

pub fn refusal(out: &Output) -> Value {
    assert_eq!(out.status.code(), Some(1), "stdout: {}", String::from_utf8_lossy(&out.stdout));
    assert!(out.stdout.is_empty());
    serde_json::from_slice(&out.stderr).expect("stderr is a JSON error")
}
