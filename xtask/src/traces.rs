//! `cargo xtask traces`: walks of the sync model (spec/sync.qnt, module `traces`) for the core's tests to replay.

use std::process::{Command, Stdio};

use serde_json::Value;

use crate::{Output, root};

const COUNT: usize = 12;
pub const DIR: &str = "spec/traces";

/// The walks as Quint writes them, without the time they were made, so the same seed gives the same files.
pub fn outputs() -> Vec<Output> {
    let out = std::env::temp_dir().join(format!("xtask-traces-{}", std::process::id()));
    std::fs::create_dir_all(&out).unwrap();
    let n = COUNT.to_string();
    let status = Command::new("quint")
        .current_dir(root().join("spec"))
        .args(["run", "sync.qnt", "--main=traces", "--invariant=m::rules", "--max-steps=17", "--seed=1"])
        .args(["--max-samples", &n, "--n-traces", &n, "--backend=typescript", "--mbt"])
        .arg(format!("--out-itf={}/{{seq}}.itf.json", out.display()))
        .stdout(Stdio::null())
        .status()
        .expect("quint, from `npm install -g @informalsystems/quint`");
    assert!(status.success(), "quint run failed");
    let outputs = (0..COUNT)
        .map(|i| {
            let mut trace: Value =
                serde_json::from_slice(&std::fs::read(out.join(format!("{i}.itf.json"))).unwrap()).unwrap();
            let meta = trace["#meta"].as_object_mut().unwrap();
            meta.remove("description");
            meta.remove("timestamp");
            Output::text(&format!("{DIR}/{i:02}.itf.json"), trace.to_string() + "\n")
        })
        .collect();
    std::fs::remove_dir_all(&out).unwrap();
    outputs
}
