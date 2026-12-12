//! `cargo xtask traces`: walks of the sync model (spec/sync.qnt, module `traces`) for the core's tests to replay.

use std::process::{Command, Stdio};

use serde_json::Value;

use crate::{Output, root};

const COUNT: usize = 12;
pub const DIR: &str = "spec/traces";

/// The walks as Quint writes them, without the time they were made, so the same seed gives the same files.
pub fn outputs() -> Result<Vec<Output>, String> {
    let out = std::env::temp_dir().join(format!("xtask-traces-{}", std::process::id()));
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let n = COUNT.to_string();
    let status = Command::new("quint")
        .current_dir(root()?.join("spec"))
        .args(["run", "sync.qnt", "--main=traces", "--invariant=m::rules", "--max-steps=17", "--seed=1"])
        .args(["--max-samples", &n, "--n-traces", &n, "--backend=typescript", "--mbt"])
        .arg(format!("--out-itf={}/{{seq}}.itf.json", out.display()))
        .stdout(Stdio::null())
        .status()
        .map_err(|_| "quint, from `npm install -g @informalsystems/quint`".to_string())?;
    if !status.success() {
        return Err("quint run failed".into());
    }
    let mut outputs = Vec::new();
    for i in 0..COUNT {
        let path = out.join(format!("{i}.itf.json"));
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut trace: Value = serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        let meta = trace["#meta"].as_object_mut().ok_or_else(|| format!("{} has no #meta object", path.display()))?;
        meta.remove("description");
        meta.remove("timestamp");
        outputs.push(Output::text(&format!("{DIR}/{i:02}.itf.json"), trace.to_string() + "\n"));
    }
    std::fs::remove_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(outputs)
}
