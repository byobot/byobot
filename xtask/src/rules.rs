//! `cargo xtask rules [<base>]`: the repo's own rules, checked. A correction made once becomes a rule here, with a
//! test that plants the mistake.
//!
//! It checks every tracked file; with a base, each commit since it; and the pull request's title, branch and, for a
//! person's, body from `PR_TITLE`, `PR_BRANCH`, `PR_AUTHOR` and `PR_BODY`.

use std::collections::BTreeSet;
use std::net::Ipv4Addr;
use std::path::Path;
use std::process::{Command, ExitCode};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::root;

/// Services' public addresses, such as in a commit's trailers.
const PUBLIC: [&str; 2] = ["support@github.com", "noreply@anthropic.com"];

/// This file, whose tests plant the mistakes it catches.
const PLANTED: &str = "xtask/src/rules.rs";

/// Example data, as `AGENTS.md` lists it, starts with this.
const EXAMPLE: &str = "example";

static EMAIL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[A-Za-z0-9._%+\[\]-]+@([A-Za-z0-9-]+\.)+[A-Za-z]{2,}").unwrap());
static NUMBERS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[0-9][0-9.]*").unwrap());
static HOST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(^|[^\w.])([a-z0-9][a-z0-9-]*(\.[a-z0-9-]+)*\.(local|lan|home\.arpa|ts\.net|internal))([^\w(\[.]|$)",
    )
    .unwrap()
});
static DEVICE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\b([A-Z][a-z]+)['’]s (iPhone|iPad|iMac|MacBook( Air| Pro)?|Mac( mini| Studio)?|Apple Watch|Watch|Pixel)\b",
    )
    .unwrap()
});
static HOME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"/(Users|home)/([A-Za-z0-9._-]+)").unwrap());
static CONVENTIONAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(build|chore|ci|docs|feat|fix|perf|refactor|revert|style|test)(\([a-z0-9_-]+\))?!?: \S").unwrap()
});

/// Personal information in `text`: emails, addresses, hostnames, device names and home folders that aren't example
/// data.
pub fn personal(text: &str) -> Vec<String> {
    let mut found = vec![];
    for m in EMAIL.find_iter(text) {
        let email = m.as_str().to_lowercase();
        let domain = email.rsplit('@').next().unwrap();
        let example = domain.ends_with(".example")
            || ["example.com", "example.org", "example.net"]
                .iter()
                .any(|d| domain == *d || domain.ends_with(&format!(".{d}")));
        if !example && !noreply(&email) && !PUBLIC.contains(&email.as_str()) {
            found.push(format!("the email {}", m.as_str()));
        }
    }
    for m in NUMBERS.find_iter(text) {
        let Ok(ip) = m.as_str().trim_end_matches('.').parse::<Ipv4Addr>() else { continue };
        let doc = matches!(ip.octets(), [192, 0, 2, _] | [198, 51, 100, _] | [203, 0, 113, _]);
        if !(doc || ip.is_loopback() || ip.is_unspecified()) {
            found.push(format!("the address {ip}; use 192.0.2.0/24"));
        }
    }
    for c in HOST.captures_iter(text) {
        if !c[2].to_lowercase().starts_with(EXAMPLE) {
            found.push(format!("the hostname {}; use {EXAMPLE}-laptop", &c[2]));
        }
    }
    for c in DEVICE.captures_iter(text) {
        found.push(format!("the device name {}; use Example iPhone", &c[0]));
    }
    for c in HOME.captures_iter(text) {
        if !["example", "runner", "user", "Shared"].contains(&&c[2]) {
            found.push(format!("the home folder {}", &c[0]));
        }
    }
    found
}

/// GitHub's private addresses, which keep a commit's real email out of the public history.
pub fn noreply(email: &str) -> bool {
    let email = email.to_lowercase();
    email.ends_with("@users.noreply.github.com") || email == "noreply@github.com"
}

/// Why `subject` isn't a Conventional Commit, such as `fix(core): refuse a missing location`.
pub fn conventional(subject: &str) -> Option<String> {
    (!CONVENTIONAL.is_match(subject))
        .then(|| format!("{subject:?} isn't a Conventional Commit, such as `fix(core): refuse a missing location`"))
}

/// Why `body` lacks a `## Proof` section with something in it besides comments.
pub fn proof(body: &str) -> Option<String> {
    let Some((_, after)) = body.split_once("## Proof") else {
        return Some("it has no ## Proof section; see .github/PULL_REQUEST_TEMPLATE.md".into());
    };
    let section = after.split("\n## ").next().unwrap().split("\n---").next().unwrap();
    let mut text = section.to_string();
    while let Some((before, rest)) = text.split_once("<!--") {
        text = format!("{before}{}", rest.split_once("-->").map_or("", |(_, r)| r));
    }
    text.trim().is_empty().then(|| "its ## Proof section is empty".into())
}

/// Words the docs don't use, and why.
const BANNED: [(&str, &str); 6] = [
    (r"local[ -](only|first)", "byobot isn't pitched as local; it's an independent place for your data"),
    (r"never leaves? your", "byobot isn't pitched as local; it's an independent place for your data"),
    (r"integrations?", "say what connects, such as a connector or an import"),
    (r"ready to train", "say what it does"),
    (r"you control", "say what you can do with your data: access, export, move or delete it"),
    (r"ready for any (ai|agent)", "agents use your data only when you bring them"),
];

static BANNED_RE: LazyLock<Vec<(Regex, &str)>> =
    LazyLock::new(|| BANNED.iter().map(|(p, why)| (Regex::new(&format!(r"(?i)\b{p}\b")).unwrap(), *why)).collect());

/// Banned words in a doc.
pub fn wording(text: &str) -> Vec<String> {
    BANNED_RE.iter().flat_map(|(re, why)| re.find_iter(text).map(move |m| format!("{:?}: {why}", m.as_str()))).collect()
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
                        for (name, schema) in child.as_object().unwrap() {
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

static CORE_PATH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"byobot_core\s*::\s*([a-z_][a-z0-9_]*)").unwrap());
static CORE_GROUP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"byobot_core\s*::\s*\{([^}]*)\}").unwrap());

/// Why `text` at `path` imports a module of `byobot_core` it may not, each saying to call the table instead.
pub fn layer(path: &str, text: &str) -> Vec<String> {
    if path == PLANTED || !path.ends_with(".rs") {
        return vec![];
    }
    let modules = core_modules(text);
    if modules.is_empty() {
        return vec![];
    }
    let Some(allowed) = CONSUMERS.iter().find(|(prefix, _)| path.starts_with(prefix)).map(|(_, a)| *a) else {
        if path.starts_with("crates/byobot-core/") {
            return vec![];
        }
        return vec![
            "imports byobot_core, and this crate isn't a listed consumer; the program and the FFI call \
             byobot_core::table"
                .into(),
        ];
    };
    modules
        .into_iter()
        .filter(|module| !allowed.contains(&module.as_str()))
        .map(|module| format!("imports byobot_core::{module}; call byobot_core::table instead"))
        .collect()
}

fn core_modules(text: &str) -> Vec<String> {
    let text = code_only(text);
    let mut modules = BTreeSet::new();
    for group in CORE_GROUP.captures_iter(&text) {
        for part in group[1].split(',') {
            if let Some(name) = module_name(part) {
                modules.insert(name.to_string());
            }
        }
    }
    for path in CORE_PATH.captures_iter(&text) {
        modules.insert(path[1].to_string());
    }
    modules.into_iter().collect()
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

fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git").args(args).current_dir(repo).output().unwrap();
    assert!(out.status.success(), "git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

/// Whether `path` is a doc a person reads: Markdown, or the app's screens.
fn is_doc(path: &str) -> bool {
    path.ends_with(".md") || (path.starts_with("apps/ios/Byobot/") && path.ends_with(".swift"))
}

fn tree(repo: &Path, found: &mut Vec<String>) {
    for path in git(repo, &["ls-files", "-z"]).split('\0').filter(|p| !p.is_empty()) {
        let Ok(text) = std::fs::read_to_string(repo.join(path)) else { continue };
        if path == PLANTED {
            continue;
        }
        let mut say = |what: String| found.push(format!("{path}: {what}"));
        personal(&text).into_iter().for_each(&mut say);
        if is_doc(path) {
            wording(&text).into_iter().for_each(&mut say);
        }
        if path.starts_with("schema/") && path.ends_with(".json") {
            names(&serde_json::from_str(&text).unwrap()).into_iter().for_each(&mut say);
        }
        layer(path, &text).into_iter().chain(markdown(path)).for_each(&mut say);
    }
}

fn commits(repo: &Path, base: &str, found: &mut Vec<String>) {
    for sha in git(repo, &["rev-list", &format!("{base}..HEAD")]).lines() {
        let meta = git(repo, &["show", "-s", "--format=%ae%n%ce%n%P%n%B", sha]);
        let mut lines = meta.lines();
        let (author, committer, parents) = (lines.next().unwrap(), lines.next().unwrap(), lines.next().unwrap());
        let message: Vec<&str> = lines.collect();
        let mut say = |what: String| found.push(format!("commit {}: {what}", &sha[..12]));
        for email in if author == committer { vec![author] } else { vec![author, committer] } {
            if !noreply(email) {
                say(format!("{email} isn't a noreply email; see CONTRIBUTING.md"));
            }
        }
        if parents.split(' ').count() == 1 {
            conventional(message.first().unwrap_or(&"")).into_iter().for_each(&mut say);
        }
        personal(&message.join("\n")).into_iter().for_each(&mut say);
        let diff = git(repo, &["show", "--format=", "--unified=0", "--no-renames", sha]);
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
        personal(&added.join("\n")).into_iter().for_each(&mut say);
    }
}

fn pull_request(found: &mut Vec<String>) {
    let var = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    if let Some(title) = var("PR_TITLE") {
        conventional(&title).into_iter().chain(personal(&title)).for_each(|w| found.push(format!("the title: {w}")));
    }
    if let Some(author) = var("PR_AUTHOR") {
        let body = var("PR_BODY").unwrap_or_default();
        let proof = if author.ends_with("[bot]") { None } else { proof(&body) };
        proof.into_iter().chain(personal(&body)).for_each(|w| found.push(format!("the body: {w}")));
    }
    if let Some(branch) = var("PR_BRANCH") {
        personal(&branch).into_iter().for_each(|w| found.push(format!("the branch: {w}")));
    }
}

pub fn check(base: Option<&str>) -> ExitCode {
    let mut found = vec![];
    tree(&root(), &mut found);
    if let Some(base) = base {
        commits(&root(), base, &mut found);
    }
    pull_request(&mut found);
    for f in &found {
        eprintln!("{f}");
    }
    if found.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn example_data_passes() {
        let text = "Example iPhone at 192.0.2.10, example-laptop.local, you@example.com, ops@mail.example.org, \
            127.0.0.1:8080, 0.0.0.0, 1+octo@users.noreply.github.com, noreply@github.com, /home/runner/work, \
            /Users/example/code, version 1.2.3, self.local[r], https://user:pw@assistant.example.com/cb";
        assert_eq!(personal(text), Vec::<String>::new());
    }

    #[test]
    fn personal_information_is_caught() {
        for (planted, want) in [
            ("write to sam.lee@gmail.com", "the email sam.lee@gmail.com"),
            ("the server at 10.0.0.12", "the address 10.0.0.12"),
            ("it listens on 192.168.1.40:443", "the address 192.168.1.40"),
            ("ssh sams-mac-mini.local", "the hostname sams-mac-mini.local"),
            ("over tailnet box.tail1234.ts.net", "the hostname box.tail1234.ts.net"),
            ("logged from Sam's iPhone", "the device name Sam's iPhone"),
            ("synced with Sam’s Apple Watch", "the device name Sam’s Apple Watch"),
            ("cd /Users/sam/code/byobot", "the home folder /Users/sam"),
        ] {
            let found = personal(planted);
            assert!(found.len() == 1 && found[0].starts_with(want), "{planted}: {found:?}");
        }
    }

    #[test]
    fn commits_need_a_noreply_email() {
        assert!(noreply("12345+octo@users.noreply.github.com") && noreply("noreply@github.com"));
        assert!(!noreply("sam@gmail.com") && !noreply("octo@github.com"));
    }

    #[test]
    fn subjects_are_conventional_commits() {
        for ok in ["fix(core): refuse a missing location", "feat(sync)!: require sign-in", "ci: run the rules"] {
            assert_eq!(conventional(ok), None, "{ok}");
        }
        for bad in ["Fix the store", "fix: ", "feature: add", "fix(Core): x", "fix:x", "Merge branch 'main'"] {
            assert!(conventional(bad).is_some(), "{bad}");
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
    }

    #[test]
    fn docs_avoid_the_banned_words() {
        assert!(wording("Your data, wherever you take it. Export, move or delete it any time.").is_empty());
        for planted in [
            "byobot is local-only",
            "A local first health app",
            "Your data never leaves your phone",
            "WHOOP integration",
            "Integrations",
            "ready to train",
            "data you control",
            "Ready for any AI",
        ] {
            assert_eq!(wording(planted).len(), 1, "{planted}");
        }
    }

    #[test]
    fn a_branch_s_commits_and_files_are_checked() {
        let repo = std::env::temp_dir().join(format!("xtask-rules-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&repo);
        std::fs::create_dir_all(&repo).unwrap();
        let run = |args: &[&str]| git(&repo, args);
        run(&["init", "-q", "-b", "main"]);
        let commit = |email: &str, subject: &str| {
            let who = format!("user.email={email}");
            run(&["-c", "user.name=Example", "-c", &who, "commit", "-q", "--allow-empty", "-m", subject]);
        };
        commit("1+octo@users.noreply.github.com", "chore: start");
        std::fs::write(repo.join("README.md"), "A local-only app at 10.1.2.3.\n").unwrap();
        run(&["add", "README.md"]);
        commit("sam@gmail.com", "Update stuff");
        std::fs::write(repo.join("README.md"), "An app.\n").unwrap();
        run(&["add", "README.md"]);
        commit("1+octo@users.noreply.github.com", "fix: drop it");

        let mut found = vec![];
        tree(&repo, &mut found);
        assert!(found.is_empty(), "{found:?}");
        commits(&repo, "main~2", &mut found);
        let what: Vec<&str> = found.iter().map(|f| f.split_once(": ").unwrap().1).collect();
        assert_eq!(what.len(), 3, "{found:?}");
        assert!(what[0].starts_with("sam@gmail.com isn't a noreply email"), "{found:?}");
        assert!(what[1].starts_with("\"Update stuff\" isn't a Conventional Commit"), "{found:?}");
        assert!(what[2].starts_with("the address 10.1.2.3"), "a line since removed still counts: {found:?}");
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
        assert!(layer("crates/byobot/src/home.rs", ok).is_empty(), "{ok}");
        assert!(layer("crates/byobot-ffi/src/lib.rs", ok).is_empty());
        let planted = "use byobot_core::store::Store;\nbyobot_core::writes::log();\n";
        let found = layer("crates/byobot/src/home.rs", planted);
        assert_eq!(
            found,
            vec![
                "imports byobot_core::store; call byobot_core::table instead",
                "imports byobot_core::writes; call byobot_core::table instead",
            ]
        );
        let grouped = layer("crates/byobot/src/lib.rs", "use byobot_core::{sources, store::Store, sync as s, table};");
        assert_eq!(grouped.len(), 3, "{grouped:?}");
        assert!(grouped.iter().all(|f| f.contains("call byobot_core::table")), "{grouped:?}");
        let noted = "/// see `byobot_core::store`\n// use byobot_core::writes::log\n\
                     let s = \"byobot_core::query::query\";\nlet raw = r#\"byobot_core::sync::serve\"#;\n\
                     use byobot_core::table::Store;\n";
        assert!(layer("crates/byobot/src/lib.rs", noted).is_empty(), "{noted}");
        assert!(layer("crates/byobot-core/tests/referee/writes.rs", planted).is_empty());
        let other = layer("crates/byobot-model/src/lib.rs", "use byobot_core::table::Store;\n");
        assert_eq!(other.len(), 1, "{other:?}");
        assert!(other[0].contains("isn't a listed consumer"), "{other:?}");
        assert!(layer(PLANTED, planted).is_empty(), "the planted text in this file is not a violation");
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
    fn the_working_tree_keeps_the_layers_and_its_docs() {
        let repo = root();
        let mut found = vec![];
        for path in git(&repo, &["ls-files", "-z"]).split('\0').filter(|p| !p.is_empty()) {
            let Ok(text) = std::fs::read_to_string(repo.join(path)) else { continue };
            for what in layer(path, &text).into_iter().chain(markdown(path)) {
                found.push(format!("{path}: {what}"));
            }
        }
        assert!(found.is_empty(), "{found:?}");
    }
}
