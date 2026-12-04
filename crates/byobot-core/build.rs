//! Embeds the activity library that ships with byobot, `library/activities/<id>.json` at the repository root.

use std::{env, fs, path::Path};

fn main() {
    let dir = Path::new(&env::var("CARGO_MANIFEST_DIR").expect("set by cargo")).join("../../library/activities");
    println!("cargo::rerun-if-changed={}", dir.display());
    let mut entries = String::new();
    for entry in fs::read_dir(&dir).expect("the library at the repository root") {
        let path = entry.expect("a library file").path().canonicalize().expect("a library file");
        if path.extension().is_some_and(|x| x == "json") {
            let id = path.file_stem().and_then(|s| s.to_str()).expect("a file named by its id");
            entries += &format!("({id:?}, include_str!({path:?})),\n");
        }
    }
    let out = Path::new(&env::var("OUT_DIR").expect("set by cargo")).join("library.rs");
    fs::write(out, format!("&[\n{entries}]\n")).expect("OUT_DIR is writable");
}
