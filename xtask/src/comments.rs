//! Plain `//` line comments and `/* */` block comments in Rust and Swift, per file, against
//! `xtask/comments_baseline.txt`. A higher count fails. A lower count asks for a new baseline.
//!
//! Not counted: doc comments (`///`, `//!`, `/**`, `/*!`), comments whose text starts with `SAFETY:`,
//! license headers, and files named in `xtask/comments_allowlist.txt`.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

pub const BASELINE: &str = "xtask/comments_baseline.txt";
pub const ALLOWLIST: &str = "xtask/comments_allowlist.txt";

const RISE: &str = "move the guidance into a name, a type, a test, or a check message";
const FALL: &str = "update the baseline in xtask/comments_baseline.txt";

/// Plain comment lines in `text`. `swift` turns on string interpolation, so a `//` inside one is code.
pub fn count(text: &str, swift: bool) -> usize {
    scan(text, 0, text.len(), swift, false).1
}

/// Why `have` doesn't match `baseline`. A higher count names where the guidance should live instead.
pub fn compare(have: &BTreeMap<String, usize>, baseline: &BTreeMap<String, usize>) -> Vec<String> {
    let mut paths = BTreeSet::new();
    paths.extend(have.keys().map(String::as_str));
    paths.extend(baseline.keys().map(String::as_str));
    paths
        .into_iter()
        .filter_map(|path| {
            let got = have.get(path).copied().unwrap_or(0);
            let want = baseline.get(path).copied().unwrap_or(0);
            (got != want).then(|| say(path, got, want))
        })
        .collect()
}

/// Comment counts in `repo` that don't match the baseline. Reads the working tree's tracked files.
pub fn check(repo: &Path) -> Vec<String> {
    let baseline = match read(repo, BASELINE) {
        Ok(text) => match parse_baseline(&text) {
            Ok(map) => map,
            Err(why) => return vec![why],
        },
        Err(why) => return vec![why],
    };
    let allow = match read(repo, ALLOWLIST) {
        Ok(text) => parse_allowlist(&text),
        Err(why) => return vec![why],
    };
    let paths = match tracked(repo) {
        Ok(paths) => paths,
        Err(why) => return vec![why],
    };
    let mut have = BTreeMap::new();
    for path in paths {
        if !is_source(&path) || allow.contains(&path) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(repo.join(&path)) else { continue };
        let n = count(&text, path.ends_with(".swift"));
        if n > 0 {
            have.insert(path, n);
        }
    }
    compare(&have, &baseline)
}

fn say(path: &str, got: usize, want: usize) -> String {
    let comments = if got == 1 { "1 comment".to_string() } else { format!("{got} comments") };
    let why = if got > want { RISE } else { FALL };
    format!("{path}: {comments}, baseline {want}; {why}")
}

fn read(repo: &Path, path: &str) -> Result<String, String> {
    std::fs::read_to_string(repo.join(path)).map_err(|e| format!("{path}: {e}"))
}

fn parse_baseline(text: &str) -> Result<BTreeMap<String, usize>, String> {
    let mut map = BTreeMap::new();
    for (n, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let (Some(path), Some(count), None) = (parts.next(), parts.next(), parts.next()) else {
            return Err(format!("{BASELINE}: line {} should be `path count`", n + 1));
        };
        let Ok(count) = count.parse::<usize>() else {
            return Err(format!("{BASELINE}: line {} should be `path count`", n + 1));
        };
        if count == 0 {
            return Err(format!("{BASELINE}: {path} counts 0; remove the line"));
        }
        if map.insert(path.to_string(), count).is_some() {
            return Err(format!("{BASELINE}: {path} is listed twice"));
        }
    }
    Ok(map)
}

fn parse_allowlist(text: &str) -> BTreeSet<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(ToString::to_string)
        .collect()
}

fn is_source(path: &str) -> bool {
    path.ends_with(".rs") || path.ends_with(".swift")
}

fn tracked(repo: &Path) -> Result<Vec<String>, String> {
    let out = Command::new("git")
        .args(["ls-files", "-z"])
        .current_dir(repo)
        .output()
        .map_err(|e| format!("git ls-files: {e}"))?;
    if !out.status.success() {
        return Err(format!("git ls-files: {}", String::from_utf8_lossy(&out.stderr)));
    }
    let text = String::from_utf8(out.stdout).map_err(|e| format!("git ls-files isn't UTF-8: {e}"))?;
    Ok(text.split('\0').filter(|p| !p.is_empty()).map(str::to_string).collect())
}

fn scan(text: &str, mut i: usize, end: usize, swift: bool, close_paren: bool) -> (usize, usize) {
    let s = text.as_bytes();
    let mut n = 0;
    let mut depth = usize::from(close_paren);
    while i < end {
        if let Some((j, extra)) = skip_string(text, i, end, swift) {
            n += extra;
            i = if j > i { j } else { i + 1 };
            continue;
        }
        if i + 1 < end && s[i] == b'/' && s[i + 1] == b'/' {
            let line_end = find_byte(s, i, end, b'\n');
            if line_counts(&text[i..line_end]) {
                n += 1;
            }
            i = line_end;
            continue;
        }
        if i + 1 < end && s[i] == b'/' && s[i + 1] == b'*' {
            let j = find_block_end(s, i, end);
            n += block_lines(&text[i..j]);
            i = j;
            continue;
        }
        if close_paren && s[i] == b'(' {
            depth += 1;
        } else if close_paren && s[i] == b')' {
            depth -= 1;
            if depth == 0 {
                return (i, n);
            }
        }
        i += 1;
    }
    (i, n)
}

fn skip_string(text: &str, i: usize, end: usize, swift: bool) -> Option<(usize, usize)> {
    let s = text.as_bytes();
    if i >= end || !at_boundary(s, i) {
        return None;
    }
    let mut j = i;
    if matches!(s[j], b'b' | b'c') {
        match s.get(j + 1).filter(|_| j + 1 < end) {
            Some(b'r' | b'"') => j += 1,
            _ => return None,
        }
    }
    let mut raw = false;
    if j < end && s[j] == b'r' {
        match s.get(j + 1).filter(|_| j + 1 < end) {
            Some(b'#' | b'"') => {
                raw = true;
                j += 1;
            }
            _ => return None,
        }
    }
    let hashes_at = j;
    while j < end && s[j] == b'#' {
        j += 1;
    }
    let hashes = j - hashes_at;
    if j >= end || s[j] != b'"' {
        return None;
    }
    let multiline = !raw && hashes == 0 && j + 2 < end && s[j + 1] == b'"' && s[j + 2] == b'"';
    let from = if multiline { j + 3 } else { j + 1 };
    Some(finish_string(text, from, end, swift, multiline, raw || hashes > 0, hashes))
}

fn finish_string(
    text: &str,
    mut i: usize,
    end: usize,
    swift: bool,
    multiline: bool,
    raw: bool,
    hashes: usize,
) -> (usize, usize) {
    let s = text.as_bytes();
    let mut extra = 0;
    while i < end {
        if multiline && i + 2 < end && s[i] == b'"' && s[i + 1] == b'"' && s[i + 2] == b'"' {
            return (i + 3, extra);
        }
        if !multiline && closes(s, i, end, hashes) {
            return (i + 1 + hashes, extra);
        }
        if swift && starts_interp(s, i, end, hashes) {
            let (j, n) = scan(text, i + 2 + hashes, end, swift, true);
            extra += n;
            i = j;
            if i < end && s[i] == b')' {
                i += 1;
            }
            continue;
        }
        if !raw && s[i] == b'\\' && i + 1 < end {
            i += 2;
            continue;
        }
        if !raw && !multiline && s[i] == b'\n' {
            return (i, extra);
        }
        i += 1;
    }
    (end, extra)
}

fn closes(s: &[u8], i: usize, end: usize, hashes: usize) -> bool {
    i + 1 + hashes <= end && s[i] == b'"' && s[i + 1..i + 1 + hashes].iter().all(|c| *c == b'#')
}

fn starts_interp(s: &[u8], i: usize, end: usize, hashes: usize) -> bool {
    i + 2 + hashes <= end
        && s[i] == b'\\'
        && s[i + 1..i + 1 + hashes].iter().all(|c| *c == b'#')
        && s[i + 1 + hashes] == b'('
}

fn at_boundary(s: &[u8], i: usize) -> bool {
    i == 0 || (!s[i - 1].is_ascii_alphanumeric() && s[i - 1] != b'_')
}

fn find_byte(s: &[u8], i: usize, end: usize, byte: u8) -> usize {
    s[i..end].iter().position(|c| *c == byte).map_or(end, |n| i + n)
}

fn find_block_end(s: &[u8], i: usize, end: usize) -> usize {
    let mut j = i + 2;
    while j + 1 < end {
        if s[j] == b'*' && s[j + 1] == b'/' {
            return j + 2;
        }
        j += 1;
    }
    end
}

fn line_counts(body: &str) -> bool {
    let rest = body.strip_prefix("//").unwrap_or(body);
    !(rest.starts_with('/') || rest.starts_with('!') || is_safety(rest) || is_license(rest))
}

fn block_lines(body: &str) -> usize {
    if is_doc_block(body) {
        return 0;
    }
    let inner = body.strip_prefix("/*").unwrap_or(body);
    let inner = inner.strip_suffix("*/").unwrap_or(inner);
    if is_safety(inner) || is_license(inner) { 0 } else { body.split('\n').count() }
}

fn is_doc_block(body: &str) -> bool {
    body.starts_with("/*!") || (body.starts_with("/**") && !body.starts_with("/**/"))
}

fn is_safety(text: &str) -> bool {
    text.trim().starts_with("SAFETY:")
}

fn is_license(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    ["copyright", "licensed under", "spdx-license-identifier", "all rights reserved"]
        .iter()
        .any(|mark| lower.contains(mark))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    use super::*;

    fn counts(pairs: &[(&str, usize)]) -> BTreeMap<String, usize> {
        pairs.iter().map(|(path, n)| ((*path).to_string(), *n)).collect()
    }

    #[test]
    fn plain_comments_count_and_exclusions_do_not() {
        let src = r##"
//! module
/// item
/** block doc */
/*! inner */
fn f() {
    // SAFETY: the caller keeps the pointer in bounds
    /* SAFETY: the buffer lives long enough */
    // Copyright The byobot Authors. Licensed under Apache-2.0.
    // SPDX-License-Identifier: Apache-2.0
    //
    // counted
    /* one
       two */
    /* // still one block */
    let s = "// hidden";
    let t = r#"// hidden"#;
    let u = "http://example.com";
    let v = b"// hidden";
    let w = br#"// hidden"#;
    let x = 1; // trailing
}
"##;
        assert_eq!(count(src, false), 6);
        assert_eq!(count("/**/\n/** doc */\n/* note */\n", false), 2);
        assert_eq!(count("let s = \"unterminated\n// real\n", false), 1);
    }

    #[test]
    fn a_swift_string_keeps_its_slashes() {
        let src = r##"
let back = "io.github.byobot:/signin?state=\(query["state"]!)&iss=https%3A%2F%2Fexample.com"
let s = "\(name) // still the string"
let raw = #"// hidden"#
let block = """
// hidden
"""
// outside
let t = "\(foo // inside
)"
"##;
        assert_eq!(count(src, true), 2);
        assert_eq!(count("let s = \"\\(foo // inside\n)\";\n", false), 0);
    }

    #[test]
    fn an_added_comment_fails() {
        let have = counts(&[("src/lib.rs", 2)]);
        let baseline = counts(&[("src/lib.rs", 1)]);
        assert_eq!(
            compare(&have, &baseline),
            vec![
                "src/lib.rs: 2 comments, baseline 1; move the guidance into a name, a type, a test, or a check message"
            ]
        );
        assert_eq!(
            compare(&counts(&[("src/new.rs", 1)]), &BTreeMap::new()),
            vec![
                "src/new.rs: 1 comment, baseline 0; move the guidance into a name, a type, a test, or a check message"
            ]
        );
    }

    #[test]
    fn fewer_comments_ask_for_a_new_baseline() {
        let have = counts(&[("src/lib.rs", 1)]);
        let baseline = counts(&[("src/lib.rs", 3), ("src/old.rs", 2)]);
        assert_eq!(
            compare(&have, &baseline),
            vec![
                "src/lib.rs: 1 comment, baseline 3; update the baseline in xtask/comments_baseline.txt",
                "src/old.rs: 0 comments, baseline 2; update the baseline in xtask/comments_baseline.txt",
            ]
        );
    }

    #[test]
    fn a_planted_comment_in_a_file_fails() {
        let repo = scratch("planted");
        write(&repo, "src/kept.rs", "fn kept() {\n    // kept\n}\n");
        write(&repo, "src/extra.rs", "fn extra() {\n    // kept\n    // planted\n}\n");
        write(&repo, BASELINE, "src/extra.rs 1\nsrc/kept.rs 1\n");
        write(&repo, ALLOWLIST, "# One repo-relative path per line. Comments in that file are not counted.\n");
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["add", "."]);
        assert_eq!(
            check(&repo),
            vec![
                "src/extra.rs: 2 comments, baseline 1; move the guidance into a name, a type, a test, or a check message"
            ]
        );

        write(&repo, ALLOWLIST, "src/extra.rs\n");
        assert_eq!(
            check(&repo),
            vec!["src/extra.rs: 0 comments, baseline 1; update the baseline in xtask/comments_baseline.txt"]
        );
        write(&repo, BASELINE, "src/kept.rs 1\n");
        assert!(check(&repo).is_empty(), "{}", check(&repo).join("\n"));
        std::fs::remove_dir_all(&repo).unwrap();
    }

    #[test]
    fn a_broken_baseline_fails() {
        let repo = scratch("broken");
        std::fs::create_dir_all(repo.join("xtask")).unwrap();
        std::fs::write(repo.join(BASELINE), "src/lib.rs zero\n").unwrap();
        std::fs::write(repo.join(ALLOWLIST), "").unwrap();
        assert!(check(&repo)[0].contains("should be `path count`"), "{:?}", check(&repo));
        std::fs::write(repo.join(BASELINE), "src/lib.rs 0\n").unwrap();
        assert!(check(&repo)[0].contains("remove the line"), "{:?}", check(&repo));
        std::fs::write(repo.join(BASELINE), "src/lib.rs 1\nsrc/lib.rs 2\n").unwrap();
        assert!(check(&repo)[0].contains("listed twice"), "{:?}", check(&repo));
        std::fs::write(repo.join(BASELINE), "src/lib.rs 1\n").unwrap();
        std::fs::remove_file(repo.join(ALLOWLIST)).unwrap();
        assert!(check(&repo)[0].contains(ALLOWLIST), "{:?}", check(&repo));
        std::fs::remove_dir_all(&repo).unwrap();
    }

    #[test]
    fn the_repo_matches_its_baseline() {
        let found = check(&crate::root().unwrap());
        assert!(found.is_empty(), "{}", found.join("\n"));
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("xtask-comments-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(repo: &Path, path: &str, text: &str) {
        let full = repo.join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(full, text).unwrap();
    }

    fn git(repo: &Path, args: &[&str]) {
        let out = Command::new("git").args(args).current_dir(repo).output().unwrap();
        assert!(out.status.success(), "git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr));
    }
}
