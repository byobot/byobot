//! `cargo xtask ios`: the core for the app, in `apps/ios/ByobotKit/Core`: an XCFramework for iPhone, its simulator
//! and the Mac, and the Swift that calls it. A build output, so git ignores it.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use uniffi::SwiftBindingsOptions;

use crate::root;

pub const OUT: &str = "apps/ios/ByobotKit/Core";
const TARGETS: [&str; 3] = ["aarch64-apple-ios", "aarch64-apple-ios-sim", "aarch64-apple-darwin"];
/// The C module the Swift imports, and the XCFramework's name.
const FFI: &str = "ByobotCoreFFI";

fn run(command: &mut Command) -> bool {
    let ok = command.status().is_ok_and(|s| s.success());
    if !ok {
        eprintln!("failed: {command:?}");
    }
    ok
}

/// Where cargo builds: `CARGO_TARGET_DIR`, relative to the root, else `target`.
fn target_dir() -> PathBuf {
    root().join(std::env::var_os("CARGO_TARGET_DIR").unwrap_or_else(|| "target".into()))
}

fn library(target: &str) -> String {
    target_dir().join(format!("{target}/release/libbyobot_ffi.a")).to_string_lossy().into_owned()
}

pub fn build() -> ExitCode {
    let root = root();
    for target in TARGETS {
        let cargo = Command::new(env!("CARGO"))
            .args(["build", "-p", "byobot-ffi", "--release", "--target", target])
            .env("IPHONEOS_DEPLOYMENT_TARGET", "17.0")
            .env("MACOSX_DEPLOYMENT_TARGET", "14.0")
            .current_dir(&root)
            .status();
        if !cargo.is_ok_and(|s| s.success()) {
            return ExitCode::FAILURE;
        }
    }
    let out = root.join(OUT);
    let _ = std::fs::remove_dir_all(&out);
    let headers = out.join("Headers");
    bindings(Path::new(&library(TARGETS[2])), &out.join("Swift"), &headers);
    let mut xcodebuild = Command::new("xcodebuild");
    xcodebuild.arg("-create-xcframework");
    for target in TARGETS {
        xcodebuild.args(["-library", &library(target), "-headers"]).arg(&headers);
    }
    xcodebuild.arg("-output").arg(out.join(format!("{FFI}.xcframework")));
    if !run(&mut xcodebuild) {
        return ExitCode::FAILURE;
    }
    std::fs::remove_dir_all(&headers).unwrap();
    println!("wrote {OUT}");
    ExitCode::SUCCESS
}

/// The Swift module `ByobotCore` in `swift`, and the C header and module map it imports in `headers`.
pub fn bindings(library: &Path, swift: &Path, headers: &Path) {
    let options = |out: &Path, sources: bool| SwiftBindingsOptions {
        generate_swift_sources: sources,
        generate_headers: !sources,
        generate_modulemap: !sources,
        source: library.to_str().unwrap().into(),
        out_dir: out.to_str().unwrap().into(),
        xcframework: false,
        module_name: Some(FFI.into()),
        modulemap_filename: Some("module.modulemap".into()),
        metadata_no_deps: true,
        link_frameworks: vec![],
        config: None,
    };
    uniffi::generate_swift_bindings(options(swift, true)).unwrap();
    uniffi::generate_swift_bindings(options(headers, false)).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bindings_name_the_module_the_package_imports() {
        let built = Command::new(env!("CARGO"))
            .args(["build", "-p", "byobot-ffi", "--release"])
            .current_dir(root())
            .status()
            .unwrap();
        assert!(built.success());
        let out = std::env::temp_dir().join(format!("xtask-ios-{}", std::process::id()));
        let (swift, headers) = (out.join("Swift"), out.join("Headers"));
        bindings(&target_dir().join("release/libbyobot_ffi.a"), &swift, &headers);
        let source = std::fs::read_to_string(swift.join("ByobotCore.swift")).unwrap();
        assert!(source.contains(&format!("import {FFI}")) && source.contains("class Store"));
        let map = std::fs::read_to_string(headers.join("module.modulemap")).unwrap();
        assert!(map.starts_with(&format!("module {FFI} {{")) && headers.join(format!("{FFI}.h")).exists(), "{map}");
        std::fs::remove_dir_all(&out).unwrap();
    }
}
