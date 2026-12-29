//! `cargo xtask rules [<base>]`: the repo's own rules, checked. A correction made once becomes a rule here, with a
//! test that plants the mistake.
//!
//! It checks every tracked file; with a base, each commit since it and the frozen versions (`frozen`); and the pull
//! request's title, branch and body from `PR_TITLE`, `PR_BRANCH`, `PR_AUTHOR`, `PR_DRAFT` and `PR_BODY`, where only a
//! person's pull request that is ready owes its proof. Plain comments are counted in `comments`.

use std::collections::BTreeSet;
use std::net::Ipv4Addr;
use std::path::Path;
use std::process::{Command, ExitCode};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

/// Services' public addresses, such as in a commit's trailers, and a kind of SSH key that reads like one.
const PUBLIC: [&str; 3] = ["support@github.com", "noreply@anthropic.com", "sk-ecdsa-sha2-nistp256@openssh.com"];

/// This file, whose tests plant the mistakes it catches; the rest of it is checked.
const PLANTED: &str = "xtask/src/rules.rs";

/// Example data, as `AGENTS.md` lists it, starts with this.
const EXAMPLE: &str = "example";

fn pattern(source: &'static std::result::Result<Regex, regex::Error>, what: &str) -> Result<&'static Regex, String> {
    source.as_ref().map_err(|e| format!("the {what} pattern: {e}"))
}

fn email_re() -> Result<&'static Regex, String> {
    static EMAIL: LazyLock<std::result::Result<Regex, regex::Error>> =
        LazyLock::new(|| Regex::new(r"[A-Za-z0-9._%+\[\]-]+@([A-Za-z0-9-]+\.)+[A-Za-z]{2,}"));
    pattern(&EMAIL, "email")
}

fn numbers_re() -> Result<&'static Regex, String> {
    static NUMBERS: LazyLock<std::result::Result<Regex, regex::Error>> = LazyLock::new(|| Regex::new(r"[0-9][0-9.]*"));
    pattern(&NUMBERS, "address")
}

fn host_re() -> Result<&'static Regex, String> {
    static HOST: LazyLock<std::result::Result<Regex, regex::Error>> = LazyLock::new(|| {
        Regex::new(
            r"(?i)(^|[^\w.])([a-z0-9][a-z0-9-]*(\.[a-z0-9-]+)*\.(local|lan|home\.arpa|ts\.net|internal))([^\w(\[.]|$)",
        )
    });
    pattern(&HOST, "hostname")
}

fn device_re() -> Result<&'static Regex, String> {
    static DEVICE: LazyLock<std::result::Result<Regex, regex::Error>> = LazyLock::new(|| {
        Regex::new(
            r"\b([A-Z][a-z]+)['’]s (iPhone|iPad|iMac|MacBook( Air| Pro)?|Mac( mini| Studio)?|Apple Watch|Watch|Pixel)\b",
        )
    });
    pattern(&DEVICE, "device")
}

fn home_re() -> Result<&'static Regex, String> {
    static HOME: LazyLock<std::result::Result<Regex, regex::Error>> =
        LazyLock::new(|| Regex::new(r"/(Users|home)/([A-Za-z0-9._-]+)"));
    pattern(&HOME, "home folder")
}

fn phone_re() -> Result<&'static Regex, String> {
    static PHONE: LazyLock<std::result::Result<Regex, regex::Error>> =
        LazyLock::new(|| Regex::new(r"(?:^|[^\w.-])(\(?[2-9][0-9]{2}\)?[ .-][2-9][0-9]{2}[ .-][0-9]{4})(?:$|[^\w-])"));
    pattern(&PHONE, "phone")
}

fn link_re() -> Result<&'static Regex, String> {
    static LINK: LazyLock<std::result::Result<Regex, regex::Error>> = LazyLock::new(|| {
        Regex::new(r"claude\.ai/(chat|share|artifact|public/artifacts|code/session)[/_]\S+|/mnt/project[-]files\S*")
    });
    pattern(&LINK, "private link")
}

fn key_re() -> Result<&'static Regex, String> {
    static KEY: LazyLock<std::result::Result<Regex, regex::Error>> = LazyLock::new(|| {
        Regex::new(
            r"-----BEGIN [A-Z ]*PRIVATE KEY|\b(gh[pousr]_|github_pat_|sk-ant-|sk-proj-|xox[abp]-|AIza)[\w-]{20,}|\bAKIA[0-9A-Z]{16}\b",
        )
    });
    pattern(&KEY, "key")
}

fn conventional_re() -> Result<&'static Regex, String> {
    static CONVENTIONAL: LazyLock<std::result::Result<Regex, regex::Error>> = LazyLock::new(|| {
        Regex::new(r"^(build|chore|ci|docs|feat|fix|perf|refactor|revert|style|test)(\([a-z0-9_-]+\))?!?: \S")
    });
    pattern(&CONVENTIONAL, "commit")
}

/// The start of `value`, enough to find it by: what the rules print is public.
fn masked(value: &str) -> String {
    format!("{}…", value.chars().take(2).collect::<String>())
}

/// Personal information in `text`: emails, addresses, hostnames, device names, home folders, phone numbers, private
/// links and keys that aren't example data.
pub fn personal(text: &str) -> Result<Vec<String>, String> {
    let mut found = vec![];
    for m in email_re()?.find_iter(text) {
        let email = m.as_str().to_lowercase();
        let Some(domain) = email.rsplit('@').next() else { continue };
        let example = domain.ends_with(".example")
            || ["example.com", "example.org", "example.net"]
                .iter()
                .any(|d| domain == *d || domain.ends_with(&format!(".{d}")));
        if !example && !noreply(&email) && !PUBLIC.contains(&email.as_str()) {
            found.push(format!("the email {}", masked(m.as_str())));
        }
    }
    for m in numbers_re()?.find_iter(text) {
        let Ok(ip) = m.as_str().trim_end_matches('.').parse::<Ipv4Addr>() else { continue };
        let doc = matches!(ip.octets(), [192, 0, 2, _] | [198, 51, 100, _] | [203, 0, 113, _]);
        if !(doc || ip.is_loopback() || ip.is_unspecified()) {
            found.push(format!("the address {}; use 192.0.2.0/24", masked(m.as_str())));
        }
    }
    for c in host_re()?.captures_iter(text) {
        if !c[2].to_lowercase().starts_with(EXAMPLE) {
            found.push(format!("the hostname {}; use {EXAMPLE}-laptop", masked(&c[2])));
        }
    }
    for c in device_re()?.captures_iter(text) {
        found.push(format!("the device name {}; use Example iPhone", masked(&c[0])));
    }
    for c in home_re()?.captures_iter(text) {
        if !["example", "runner", "user", "Shared"].contains(&&c[2]) {
            found.push(format!("the home folder {}", masked(&c[2])));
        }
    }
    for c in phone_re()?.captures_iter(text) {
        found.push(format!("the phone number {}; use 555-0100", masked(&c[1])));
    }
    for m in link_re()?.find_iter(text) {
        found.push(format!("the private link {}", masked(m.as_str())));
    }
    for _ in key_re()?.find_iter(text) {
        found.push("a key; revoke it now, since removing it isn't enough".into());
    }
    Ok(found)
}

/// GitHub's private addresses, which keep a commit's real email out of the public history.
pub fn noreply(email: &str) -> bool {
    let email = email.to_lowercase();
    email.ends_with("@users.noreply.github.com") || email == "noreply@github.com"
}

/// Why `subject` isn't a Conventional Commit, such as `fix(core): refuse a missing location`.
pub fn conventional(subject: &str) -> Result<Option<String>, String> {
    Ok((!conventional_re()?.is_match(subject))
        .then(|| format!("{subject:?} isn't a Conventional Commit, such as `fix(core): refuse a missing location`")))
}

/// Why `body` lacks a `## Proof` section with something in it besides comments.
pub fn proof(body: &str) -> Option<String> {
    let Some((_, after)) = body.split_once("## Proof") else {
        return Some("it has no ## Proof section; see .github/PULL_REQUEST_TEMPLATE.md".into());
    };
    let section = after.split("\n## ").next().unwrap_or("");
    let section = section.split("\n---").next().unwrap_or("");
    let mut text = section.to_string();
    while let Some((before, rest)) = text.split_once("<!--") {
        text = format!("{before}{}", rest.split_once("-->").map_or("", |(_, r)| r));
    }
    text.trim().is_empty().then(|| "its ## Proof section is empty".into())
}

/// Words the docs don't use, and why.
const BANNED: [(&str, &str); 9] = [
    (r"local[ -](only|first)", "byobot isn't pitched as local; it's an independent place for your data"),
    (r"never leaves? your", "byobot isn't pitched as local; it's an independent place for your data"),
    (r"integrations?", "say what connects, such as a connector or an import"),
    (r"ready to train", "say what it does"),
    (r"you control", "say what you can do with your data: access, export, move or delete it"),
    (r"ready for any (ai|agent)", "agents use your data only when you bring them"),
    (r"ai[ -]native", "lead with the tagline: an open source personal health operating system"),
    (r"what it['’]s made of", "name the section plainly, such as Parts of byobot"),
    (r"carr(y|ies) the whole design", "say what the design does, plainly"),
];

fn banned_re() -> Result<&'static Vec<(Regex, &'static str)>, String> {
    static BANNED_RE: LazyLock<std::result::Result<Vec<(Regex, &'static str)>, regex::Error>> =
        LazyLock::new(|| BANNED.iter().map(|(p, why)| Ok((Regex::new(&format!(r"(?i)\b{p}\b"))?, *why))).collect());
    BANNED_RE.as_ref().map_err(|e| format!("a banned-word pattern: {e}"))
}

/// Banned words in a doc.
pub fn wording(text: &str) -> Result<Vec<String>, String> {
    Ok(banned_re()?
        .iter()
        .flat_map(|(re, why)| re.find_iter(text).map(move |m| format!("{:?}: {why}", m.as_str())))
        .collect())
}

fn warmup_split_re() -> Result<&'static Regex, String> {
    static WARMUP: LazyLock<std::result::Result<Regex, regex::Error>> =
        LazyLock::new(|| Regex::new(&format!(r"(?i:{0}[-_]ups?)|{1}Ups?|{0}Ups?", "warm", "Warm")));
    pattern(&WARMUP, "warmup spelling")
}

/// Split warmup in copy and identifiers: nouns and adjectives are warmup, verbs are warm up.
pub fn hyphenated_warmup(text: &str) -> Result<Vec<String>, String> {
    Ok(warmup_split_re()?
        .find_iter(text)
        .map(|m| format!("{:?}: write warmup, or warm up for the verb", m.as_str()))
        .collect())
}

fn cooldown_split_re() -> Result<&'static Regex, String> {
    static COOLDOWN: LazyLock<std::result::Result<Regex, regex::Error>> =
        LazyLock::new(|| Regex::new(&format!(r"(?i:{0}[-_]downs?)|{1}Downs?|{0}Downs?", "cool", "Cool")));
    pattern(&COOLDOWN, "cooldown spelling")
}

/// Split cooldown in copy and identifiers: nouns and adjectives are cooldown, verbs are cool down.
pub fn hyphenated_cooldown(text: &str) -> Result<Vec<String>, String> {
    Ok(cooldown_split_re()?
        .find_iter(text)
        .map(|m| format!("{:?}: write cooldown, or cool down for the verb", m.as_str()))
        .collect())
}

fn is_name(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_lowercase())
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Names in a schema that aren't lowercase with underscores: properties, definitions, kinds, settings and enum values.
pub fn names(schema: &Value) -> Vec<String> {
    let mut bad = vec![];
    walk(schema, &mut bad);
    bad
}

fn walk(v: &Value, bad: &mut Vec<String>) {
    match v {
        Value::Object(o) => {
            for (key, child) in o {
                match key.as_str() {
                    "properties" | "$defs" | "kinds" | "settings" | "namespaces" if child.is_object() => {
                        for (name, schema) in child.as_object().into_iter().flatten() {
                            if !is_name(name) {
                                bad.push(format!("{key} name {name:?}"));
                            }
                            walk(schema, bad);
                        }
                    }
                    "enum" => {
                        for e in child.as_array().into_iter().flatten().filter_map(Value::as_str) {
                            if !e.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
                                bad.push(format!("enum value {e:?}"));
                            }
                        }
                    }
                    "description" | "title" | "$comment" | "examples" | "pattern" => {}
                    _ => walk(child, bad),
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|x| walk(x, bad)),
        _ => {}
    }
}

/// Modules of `byobot_core` a consumer crate may import. The program (`crates/byobot`) and the FFI call the table;
/// `error` is how a refusal is reported. The store stays a public module because the core's own tests are another
/// crate and a command handler names `Store`, so this check is what keeps the program and the FFI on the table.
const CONSUMERS: &[(&str, &[&str])] =
    &[("crates/byobot/", &["error", "table"]), ("crates/byobot-ffi/", &["error", "table"])];

fn core_path_re() -> Result<&'static Regex, String> {
    static CORE_PATH: LazyLock<std::result::Result<Regex, regex::Error>> =
        LazyLock::new(|| Regex::new(r"byobot_core\s*::\s*([a-z_][a-z0-9_]*)"));
    pattern(&CORE_PATH, "core path")
}

fn core_group_re() -> Result<&'static Regex, String> {
    static CORE_GROUP: LazyLock<std::result::Result<Regex, regex::Error>> =
        LazyLock::new(|| Regex::new(r"byobot_core\s*::\s*\{([^}]*)\}"));
    pattern(&CORE_GROUP, "core group")
}

/// Why `text` at `path` imports a module of `byobot_core` it may not, each saying to call the table instead.
pub fn layer(path: &str, text: &str) -> Result<Vec<String>, String> {
    if path == PLANTED || !path.ends_with(".rs") {
        return Ok(vec![]);
    }
    let modules = core_modules(text)?;
    if modules.is_empty() {
        return Ok(vec![]);
    }
    let Some(allowed) = CONSUMERS.iter().find(|(prefix, _)| path.starts_with(prefix)).map(|(_, a)| *a) else {
        if path.starts_with("crates/byobot-core/") {
            return Ok(vec![]);
        }
        return Ok(vec![
            "imports byobot_core, and this crate isn't a listed consumer; the program and the FFI call \
             byobot_core::table"
                .into(),
        ]);
    };
    Ok(modules
        .into_iter()
        .filter(|module| !allowed.contains(&module.as_str()))
        .map(|module| format!("imports byobot_core::{module}; call byobot_core::table instead"))
        .collect())
}

fn core_modules(text: &str) -> Result<Vec<String>, String> {
    let text = code_only(text);
    let mut modules = BTreeSet::new();
    for group in core_group_re()?.captures_iter(&text) {
        for part in group[1].split(',') {
            if let Some(name) = module_name(part) {
                modules.insert(name.to_string());
            }
        }
    }
    for path in core_path_re()?.captures_iter(&text) {
        modules.insert(path[1].to_string());
    }
    Ok(modules.into_iter().collect())
}

fn module_name(part: &str) -> Option<&str> {
    let name = part.split("::").next()?.split(" as ").next()?.trim();
    let ok = name.starts_with(|c: char| c.is_ascii_lowercase())
        && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        && name != "self";
    ok.then_some(name)
}

/// `text` with comments and string literals removed, so a mention there isn't an import.
fn code_only(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '/' && chars.get(i + 1) == Some(&'/') {
            i += 2;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i = (i + 2).min(chars.len());
            out.push(' ');
        } else if let Some(end) = raw_string(&chars, i) {
            i = end;
            out.push(' ');
        } else if c == '"' {
            i = end_string(&chars, i + 1);
            out.push(' ');
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// The index just after a raw string starting at `i`, when `chars[i]` begins one (`r"..."`, `r#"..."#`).
fn raw_string(chars: &[char], i: usize) -> Option<usize> {
    if chars.get(i) != Some(&'r') || i > 0 && ident_char(chars[i - 1]) {
        return None;
    }
    let mut j = i + 1;
    let mut hashes = 0;
    while chars.get(j) == Some(&'#') {
        hashes += 1;
        j += 1;
    }
    if chars.get(j) != Some(&'"') {
        return None;
    }
    j += 1;
    while j < chars.len() {
        if chars[j] == '"' {
            let tail = j + 1;
            if (0..hashes).all(|k| chars.get(tail + k) == Some(&'#')) {
                return Some(tail + hashes);
            }
        }
        j += 1;
    }
    Some(chars.len())
}

fn end_string(chars: &[char], mut i: usize) -> usize {
    while i < chars.len() {
        if chars[i] == '\\' {
            i = (i + 2).min(chars.len());
            continue;
        }
        if chars[i] == '"' {
            return i + 1;
        }
        i += 1;
    }
    chars.len()
}

fn ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Why `path` is markdown outside the places the repo already keeps it.
pub fn markdown(path: &str) -> Option<String> {
    if !path.ends_with(".md") || markdown_ok(path) {
        return None;
    }
    Some(
        "markdown lives in a README, AGENTS.md, CHANGELOG.md, CODE_OF_CONDUCT.md, CONTRIBUTING.md, PRIVACY.md, \
         SECURITY.md, docs/ or .github/"
            .into(),
    )
}

fn markdown_ok(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    name == "README.md"
        || path.starts_with("docs/")
        || path.starts_with(".github/")
        || matches!(
            path,
            "AGENTS.md" | "CHANGELOG.md" | "CODE_OF_CONDUCT.md" | "CONTRIBUTING.md" | "PRIVACY.md" | "SECURITY.md"
        )
}

pub(crate) fn git(repo: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git").args(args).current_dir(repo).output().map_err(|e| format!("git: {e}"))?;
    if !out.status.success() {
        return Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr)));
    }
    String::from_utf8(out.stdout).map_err(|e| format!("git output isn't UTF-8: {e}"))
}

/// Whether `path` is a doc a person reads: Markdown, or the app's screens.
fn is_doc(path: &str) -> bool {
    path.ends_with(".md") || (path.starts_with("apps/ios/Byobot/") && path.ends_with(".swift"))
}

/// A sheet's bar button written by hand, whose pink text is hard to read on the bar's glass.
fn bar_button(path: &str, text: &str) -> Option<String> {
    let app = path.starts_with("apps/ios/Byobot/") && path != "apps/ios/Byobot/Components.swift";
    (app && text.contains("ToolbarItem(")).then(|| "makes a bar button with ToolbarItem; use SheetButton".into())
}

/// Whether an image or other binary carries details of who made it or where: a camera's or an editor's notes.
fn has_metadata(bytes: &[u8]) -> bool {
    let png = b"\x89PNG\r\n\x1a\n";
    if let Some(mut rest) = bytes.strip_prefix(png) {
        while let Some((head, after)) = rest.split_at_checked(8) {
            if [&b"tEXt"[..], b"iTXt", b"zTXt", b"eXIf", b"tIME"].contains(&&head[4..]) {
                return true;
            }
            let length = head[..4].iter().fold(0usize, |n, b| (n << 8) | usize::from(*b));
            rest = after.get(length + 4..).unwrap_or(&[]);
        }
        return false;
    }
    [&b"Exif\0\0"[..], b"ns.adobe.com/xap"].iter().any(|mark| bytes.windows(mark.len()).any(|w| w == *mark))
}

/// `text` without the mistakes this file's tests plant.
fn unplanted<'a>(path: &str, text: &'a str) -> &'a str {
    match text.split_once("\n#[cfg(test)]\n") {
        Some((code, _)) if path == PLANTED => code,
        _ => text,
    }
}

fn tree(repo: &Path, found: &mut Vec<String>) -> Result<(), String> {
    for path in git(repo, &["ls-files", "-z"])?.split('\0').filter(|p| !p.is_empty()) {
        let Ok(bytes) = std::fs::read(repo.join(path)) else { continue };
        let text = match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(binary) => {
                if has_metadata(binary.as_bytes()) {
                    found.push(format!("{path}: it carries metadata, such as a camera's; strip it"));
                }
                continue;
            }
        };
        let text = unplanted(path, &text);
        let mut say = |what: String| found.push(format!("{path}: {what}"));
        personal(text)?.into_iter().for_each(&mut say);
        hyphenated_warmup(text)?.into_iter().for_each(&mut say);
        hyphenated_cooldown(text)?.into_iter().for_each(&mut say);
        if is_doc(path) {
            wording(text)?.into_iter().for_each(&mut say);
        }
        if path.starts_with("schema/") && path.ends_with(".json") {
            let schema = serde_json::from_str(text).map_err(|e| format!("{path}: {e}"))?;
            names(&schema).into_iter().for_each(&mut say);
        }
        layer(path, text)?.into_iter().chain(markdown(path)).chain(bar_button(path, text)).for_each(&mut say);
    }
    Ok(())
}

fn commits(repo: &Path, base: &str, found: &mut Vec<String>) -> Result<(), String> {
    for sha in git(repo, &["rev-list", &format!("{base}..HEAD")])?.lines() {
        let meta = git(repo, &["show", "-s", "--format=%ae%n%ce%n%P%n%B", sha])?;
        let mut lines = meta.lines();
        let author = lines.next().ok_or("a commit has no author email")?;
        let committer = lines.next().ok_or("a commit has no committer email")?;
        let parents = lines.next().ok_or("a commit has no parents")?;
        let message: Vec<&str> = lines.collect();
        let mut say = |what: String| found.push(format!("commit {}: {what}", &sha[..12]));
        for email in if author == committer { vec![author] } else { vec![author, committer] } {
            if !noreply(email) {
                say(format!("{} isn't a noreply email; see CONTRIBUTING.md", masked(email)));
            }
        }
        if parents.split(' ').count() == 1 {
            conventional(message.first().unwrap_or(&""))?.into_iter().for_each(&mut say);
        }
        personal(&message.join("\n"))?.into_iter().for_each(&mut say);
        let diff = git(repo, &["show", "--format=", "--unified=0", "--no-renames", sha])?;
        let mut path = "";
        let mut added = vec![];
        for line in diff.lines() {
            if let Some(p) = line.strip_prefix("+++ ") {
                path = p.strip_prefix("b/").unwrap_or(p);
            } else if let Some(l) = line.strip_prefix('+')
                && path != PLANTED
            {
                added.push(l);
            }
        }
        personal(&added.join("\n"))?.into_iter().for_each(&mut say);
    }
    Ok(())
}

fn pull_request(found: &mut Vec<String>) -> Result<(), String> {
    let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    if let Some(title) = var("PR_TITLE") {
        conventional(&title)?.into_iter().chain(personal(&title)?).for_each(|w| found.push(format!("the title: {w}")));
    }
    if let Some(author) = var("PR_AUTHOR") {
        let body = var("PR_BODY").unwrap_or_default();
        let proof = if owes_proof(&author, var("PR_DRAFT").as_deref()) { proof(&body) } else { None };
        proof.into_iter().chain(personal(&body)?).for_each(|w| found.push(format!("the body: {w}")));
    }
    if let Some(branch) = var("PR_BRANCH") {
        personal(&branch)?.into_iter().for_each(|w| found.push(format!("the branch: {w}")));
    }
    Ok(())
}

fn owes_proof(author: &str, draft: Option<&str>) -> bool {
    !author.ends_with("[bot]") && draft != Some("true")
}

pub fn check(base: Option<&str>) -> ExitCode {
    match crate::root().and_then(|root| gather(&root, base)) {
        Ok(found) => {
            for f in &found {
                eprintln!("{f}");
            }
            if found.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn gather(repo: &Path, base: Option<&str>) -> Result<Vec<String>, String> {
    let mut found = vec![];
    tree(repo, &mut found)?;
    found.extend(crate::comments::check(repo));
    if let Some(base) = base {
        commits(repo, base, &mut found)?;
        found.extend(crate::frozen::check(repo, base)?);
    }
    pull_request(&mut found)?;
    Ok(found)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn example_data_passes() {
        let text = "Example iPhone at 192.0.2.10, example-laptop.local, you@example.com, ops@mail.example.org, \
            127.0.0.1:8080, 0.0.0.0, 1+octo@users.noreply.github.com, noreply@github.com, /home/runner/work, \
            /Users/example/code, 555-0100, claude.ai/code, version 1.2.3, self.local[r], https://user:pw@assistant.example.com/cb, \
            sk-ecdsa-sha2-nistp256@openssh.com AAAA";
        assert_eq!(personal(text).unwrap(), Vec::<String>::new());
    }

    #[test]
    fn personal_information_is_caught() {
        for (planted, want) in [
            ("write to sam.lee@mail.test", "the email sa…"),
            ("the server at 10.0.0.12", "the address 10…"),
            ("it listens on 192.168.1.40:443", "the address 19…"),
            ("ssh sams-mac-mini.local", "the hostname sa…"),
            ("over tailnet box.tail1234.ts.net", "the hostname bo…"),
            ("logged from Sam's iPhone", "the device name Sa…"),
            ("synced with Sam’s Apple Watch", "the device name Sa…"),
            ("cd /Users/sam/code/byobot", "the home folder sa…"),
            ("call (415) 555-0100", "the phone number (4…"),
            ("see https://claude.ai/chat/0193a0b0", "the private link cl…"),
            ("notes in /mnt/project-files/plan.md", "the private link /m…"),
            ("ghp_exampleexampleexample", "a key; revoke it now"),
            ("-----BEGIN OPENSSH PRIVATE KEY-----", "a key; revoke it now"),
        ] {
            let found = personal(planted).unwrap();
            assert!(found.len() == 1 && found[0].starts_with(want), "{planted}: {found:?}");
        }
    }

    #[test]
    fn this_file_is_checked_up_to_its_tests() {
        let this = include_str!("rules.rs");
        let checked = unplanted(PLANTED, this);
        assert!(checked.contains("\nfn gather(") && !checked.contains("fn example_data_passes"));
        assert!(!personal(this).unwrap().is_empty() && personal(checked).unwrap().is_empty());
        assert_eq!(unplanted("xtask/src/main.rs", this), this);
    }

    #[test]
    fn images_carry_no_metadata() {
        let png = |kind: &[u8]| [b"\x89PNG\r\n\x1a\n", &[0, 0, 0, 2][..], kind, b"xy", b"crc!"].concat();
        assert!(!has_metadata(&png(b"IDAT")) && has_metadata(&png(b"tEXt")) && has_metadata(&png(b"eXIf")));
        assert!(has_metadata(b"\xff\xd8\xff\xe1\0\x10Exif\0\0") && !has_metadata(b"\xff\xd8\xff\xdb"));
        assert!(!has_metadata(b"\x89PNG\r\n\x1a\n\0\0"), "cut short");
    }

    #[test]
    fn commits_need_a_noreply_email() {
        assert!(noreply("12345+octo@users.noreply.github.com") && noreply("noreply@github.com"));
        assert!(!noreply("sam@mail.test") && !noreply("octo@github.com"));
    }

    #[test]
    fn subjects_are_conventional_commits() {
        for ok in ["fix(core): refuse a missing location", "feat(sync)!: require sign-in", "ci: run the rules"] {
            assert_eq!(conventional(ok).unwrap(), None, "{ok}");
        }
        for bad in ["Fix the store", "fix: ", "feature: add", "fix(Core): x", "fix:x", "Merge branch 'main'"] {
            assert!(conventional(bad).unwrap().is_some(), "{bad}");
        }
    }

    #[test]
    fn a_pull_request_shows_its_proof() {
        let body = |proof: &str| format!("## Before\n\nx\n\n## Proof\n{proof}\n## Next\n\nz\n\n---\n_footer_");
        assert_eq!(proof(&body("\n```\n$ byobot status\nok\n```\n")), None);
        assert!(proof(&body("\n<!-- A transcript or screenshots. -->\n")).is_some());
        assert!(proof(&body("")).is_some());
        assert!(proof("## Before\n\nx\n\n## After\n\ny").is_some());
        assert!(proof("## Proof\n\n---\n_footer_").is_some());
        assert!(owes_proof("someone", Some("false")) && owes_proof("someone", None));
        assert!(!owes_proof("someone", Some("true")), "a draft");
        assert!(!owes_proof("dependabot[bot]", Some("false")), "a bot");
    }

    #[test]
    fn docs_avoid_the_banned_words() {
        assert!(wording("Your data, wherever you take it. Export, move or delete it any time.").unwrap().is_empty());
        for planted in [
            "byobot is local-only",
            "A local first health app",
            "Your data never leaves your phone",
            "WHOOP integration",
            "Integrations",
            "ready to train",
            "data you control",
            "Ready for any AI",
            "The AI-native operating system for your health",
            "## What it's made of",
            "Three ideas carry the whole design",
        ] {
            assert_eq!(wording(planted).unwrap().len(), 1, "{planted}");
        }
    }

    #[test]
    fn hyphenated_warmup_is_caught() {
        for ok in ["Warmup set", "1 warmup", "2 warmups", "warm up before lifting", "workout.warmup", "warmup"] {
            assert!(hyphenated_warmup(ok).unwrap().is_empty(), "{ok}");
        }
        for planted in [
            "a warm-up set",
            "Warm-up",
            "WARM-UP",
            "Warm-Up",
            "warm-ups",
            "Warm-ups",
            "workout.warm_up",
            "workout.skip_warm_up",
            "isWarmUp",
            "warmUpSkipped",
            "WarmUpPage",
        ] {
            assert_eq!(hyphenated_warmup(planted).unwrap().len(), 1, "{planted}");
        }
    }

    #[test]
    fn hyphenated_cooldown_is_caught() {
        for ok in
            ["Cooldown set", "1 cooldown", "2 cooldowns", "cool down after lifting", "workout.cooldown", "cooldown"]
        {
            assert!(hyphenated_cooldown(ok).unwrap().is_empty(), "{ok}");
        }
        for planted in [
            "a cool-down set",
            "Cool-down",
            "COOL-DOWN",
            "Cool-Down",
            "cool-downs",
            "Cool-downs",
            "workout.cool_down",
            "workout.skip_cool_down",
            "isCoolDown",
            "coolDownSkipped",
            "CoolDownPage",
        ] {
            assert_eq!(hyphenated_cooldown(planted).unwrap().len(), 1, "{planted}");
        }
    }

    #[test]
    fn a_branch_s_commits_and_files_are_checked() {
        let repo = std::env::temp_dir().join(format!("xtask-rules-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&repo);
        std::fs::create_dir_all(&repo).unwrap();
        let run = |args: &[&str]| git(&repo, args).unwrap();
        run(&["init", "-q", "-b", "main"]);
        let commit = |email: &str, subject: &str| {
            let who = format!("user.email={email}");
            run(&["-c", "user.name=Example", "-c", &who, "commit", "-q", "--allow-empty", "-m", subject]);
        };
        commit("1+octo@users.noreply.github.com", "chore: start");
        std::fs::write(repo.join("README.md"), "A local-only app at 10.1.2.3.\n").unwrap();
        run(&["add", "README.md"]);
        commit("sam@mail.test", "Update stuff");
        std::fs::write(repo.join("README.md"), "An app.\n").unwrap();
        run(&["add", "README.md"]);
        commit("1+octo@users.noreply.github.com", "fix: drop it");

        let mut found = vec![];
        tree(&repo, &mut found).unwrap();
        assert!(found.is_empty(), "{found:?}");
        commits(&repo, "main~2", &mut found).unwrap();
        let what: Vec<&str> = found.iter().map(|f| f.split_once(": ").unwrap().1).collect();
        assert_eq!(what.len(), 3, "{found:?}");
        assert!(what[0].starts_with("sa… isn't a noreply email"), "{found:?}");
        assert!(what[1].starts_with("\"Update stuff\" isn't a Conventional Commit"), "{found:?}");
        assert!(what[2].starts_with("the address 10…"), "a line since removed still counts: {found:?}");
        std::fs::remove_dir_all(&repo).unwrap();
    }

    #[test]
    fn schema_names_are_lowercase_with_underscores() {
        let good = json!({"$defs": {"set_kind": {"enum": ["pct_of_1rm", "kg"]}},
            "properties": {"load_type": {"type": "object", "additionalProperties": false,
                "properties": {"properties": {"type": "string"}}}},
            "kinds": {"planned_session": {"description": "Any Words."}}});
        assert_eq!(names(&good), Vec::<String>::new());
        let bad = json!({"properties": {"loadType": {"enum": ["Barbell", "plate-loaded"]}},
            "$defs": {"Set": {}}, "settings": {"home zone": "x"}});
        assert_eq!(names(&bad).len(), 5, "{:?}", names(&bad));
    }

    #[test]
    fn a_consumer_imports_only_the_table_and_errors() {
        let ok = "use byobot_core::table::{Store, open};\nuse byobot_core::error::Error;\n\
                  use byobot_core::{error, table};\nlet u = \"http://example.com\";\n";
        assert!(layer("crates/byobot/src/home.rs", ok).unwrap().is_empty(), "{ok}");
        assert!(layer("crates/byobot-ffi/src/lib.rs", ok).unwrap().is_empty());
        let planted = "use byobot_core::store::Store;\nbyobot_core::writes::log();\n";
        let found = layer("crates/byobot/src/home.rs", planted).unwrap();
        assert_eq!(
            found,
            vec![
                "imports byobot_core::store; call byobot_core::table instead",
                "imports byobot_core::writes; call byobot_core::table instead",
            ]
        );
        let grouped =
            layer("crates/byobot/src/lib.rs", "use byobot_core::{sources, store::Store, sync as s, table};").unwrap();
        assert_eq!(grouped.len(), 3, "{grouped:?}");
        assert!(grouped.iter().all(|f| f.contains("call byobot_core::table")), "{grouped:?}");
        let noted = "/// see `byobot_core::store`\n// use byobot_core::writes::log\n\
                     let s = \"byobot_core::query::query\";\nlet raw = r#\"byobot_core::sync::serve\"#;\n\
                     use byobot_core::table::Store;\n";
        assert!(layer("crates/byobot/src/lib.rs", noted).unwrap().is_empty(), "{noted}");
        assert!(layer("crates/byobot-core/tests/referee/writes.rs", planted).unwrap().is_empty());
        let other = layer("crates/byobot-model/src/lib.rs", "use byobot_core::table::Store;\n").unwrap();
        assert_eq!(other.len(), 1, "{other:?}");
        assert!(other[0].contains("isn't a listed consumer"), "{other:?}");
        assert!(layer(PLANTED, planted).unwrap().is_empty(), "the planted text in this file is not a violation");
    }

    #[test]
    fn markdown_stays_with_the_docs() {
        for ok in [
            "README.md",
            "AGENTS.md",
            "CHANGELOG.md",
            "CODE_OF_CONDUCT.md",
            "CONTRIBUTING.md",
            "PRIVACY.md",
            "SECURITY.md",
            "docs/guide.md",
            ".github/review.md",
            "library/README.md",
            "schema/v1/README.md",
            "apps/ios/README.md",
            "crates/byobot/src/lib.rs",
        ] {
            assert_eq!(markdown(ok), None, "{ok}");
        }
        let planted = markdown("crates/byobot/NOTES.md").unwrap();
        assert!(planted.contains("docs/") && planted.contains("AGENTS.md"), "{planted}");
        assert!(markdown("notes.md").is_some());
    }

    #[test]
    fn a_sheet_s_bar_button_is_a_sheet_button() {
        let planted = "ToolbarItem(placement: .cancellationAction) { Button(\"Cancel\") { dismiss() } }";
        assert!(bar_button("apps/ios/Byobot/Workout/SwapSheet.swift", planted).is_some());
        assert!(bar_button("apps/ios/Byobot/Components.swift", planted).is_none());
        assert!(bar_button("apps/ios/Byobot/Workout/SwapSheet.swift", "SheetButton(\"Cancel\")").is_none());
    }

    #[test]
    fn the_working_tree_keeps_the_layers_and_its_docs() {
        let repo = crate::root().unwrap();
        let mut found = vec![];
        for path in git(&repo, &["ls-files", "-z"]).unwrap().split('\0').filter(|p| !p.is_empty()) {
            let Ok(text) = std::fs::read_to_string(repo.join(path)) else { continue };
            for what in layer(path, &text).unwrap().into_iter().chain(markdown(path)) {
                found.push(format!("{path}: {what}"));
            }
        }
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn an_added_comment_fails_the_rules() {
        let repo = std::env::temp_dir().join(format!("xtask-rules-comments-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&repo);
        std::fs::create_dir_all(repo.join("src")).unwrap();
        std::fs::create_dir_all(repo.join("xtask")).unwrap();
        std::fs::write(repo.join("src/lib.rs"), "fn f() {\n    // planted\n}\n").unwrap();
        std::fs::write(repo.join(crate::comments::BASELINE), "").unwrap();
        std::fs::write(repo.join(crate::comments::ALLOWLIST), "").unwrap();
        git(&repo, &["init", "-q", "-b", "main"]).unwrap();
        git(&repo, &["add", "."]).unwrap();
        assert_eq!(
            gather(&repo, None).unwrap(),
            vec![
                "src/lib.rs: 1 comment, baseline 0; move the guidance into a name, a type, a test, or a check message"
            ]
        );
        std::fs::remove_dir_all(&repo).unwrap();
    }
}
