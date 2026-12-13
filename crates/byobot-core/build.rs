//! Embeds the activity library that ships with byobot, `library/activities/<id>.json` at the repository root.

use std::error::Error;
use std::{env, fs, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    let dir = Path::new(&env::var("CARGO_MANIFEST_DIR")?).join("../../library/activities");
    println!("cargo::rerun-if-changed={}", dir.display());
    let mut entries = String::new();
    for entry in fs::read_dir(&dir)? {
        let path = entry?.path().canonicalize()?;
        if path.extension().is_some_and(|x| x == "json") {
            let id = path.file_stem().and_then(|s| s.to_str()).ok_or("a library file has no id")?;
            entries += &format!("({id:?}, include_str!({path:?})),\n");
        }
    }
    let out = Path::new(&env::var("OUT_DIR")?).join("library.rs");
    fs::write(out, format!("&[\n{entries}]\n"))?;
    Ok(())
}
