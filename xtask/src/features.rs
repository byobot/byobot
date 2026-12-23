//! The feature map stays lined up with the app: every identifier it names is one the views share, and a view
//! doesn't write an identifier of its own.

use std::collections::HashSet;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::root;

static ASSIGNED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"= "([^"]+)""#).unwrap());
static QUOTED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""([a-z][a-z0-9_]*(?:\.[a-z0-9_]+)+)""#).unwrap());
static LITERAL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?:accessibilityIdentifier|\.identifier)\(\s*"([^"]*)""#).unwrap());
static LAUNCH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-byobot-[a-z0-9-]+").unwrap());
static TABS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"enum AppTab: String \{\s*case ([a-z_, ]+)").unwrap());
static OPEN_TAB: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"openTab\("([^"]*)""#).unwrap());

const IDENTIFIERS: &str = "apps/ios/Byobot/AccessibilityId.swift";
const LAUNCH_SWIFT: &str = "apps/ios/Byobot/Launch.swift";
const MAP: &str = "apps/ios/feature_map.json";
const ROOT_VIEW: &str = "apps/ios/Byobot/RootView.swift";
const VIEWS: &str = "apps/ios/Byobot";
const UI_TESTS: &str = "apps/ios/ByobotUITests";

/// Raw values assigned in `swift`, such as `case todayStart = "today.start"`.
fn assigned(swift: &str) -> HashSet<String> {
    ASSIGNED.captures_iter(swift).map(|c| c[1].to_string()).collect()
}

/// Strings under every `identifiers` array, and every pattern `prefix`.
fn map_identifiers(map: &Value) -> Vec<String> {
    let mut out = vec![];
    collect(map, "identifiers", &mut out);
    out.extend(prefixes(map));
    out
}

fn prefixes(map: &Value) -> HashSet<String> {
    let mut out = vec![];
    collect(map, "prefix", &mut out);
    out.into_iter().collect()
}

fn collect(value: &Value, key: &str, out: &mut Vec<String>) {
    match value {
        Value::Object(fields) => {
            for (name, child) in fields {
                if name == key {
                    match child {
                        Value::Array(items) => out.extend(items.iter().filter_map(Value::as_str).map(str::to_string)),
                        Value::String(text) => out.push(text.clone()),
                        _ => {}
                    }
                } else {
                    collect(child, key, out);
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| collect(item, key, out)),
        _ => {}
    }
}

/// `map`'s launch arguments.
fn launch_arguments(map: &Value) -> Vec<String> {
    map.get("launch")
        .and_then(Value::as_object)
        .map(|fields| fields.values().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

/// Arguments written in `swift`.
fn launch_source(swift: &str) -> HashSet<String> {
    LAUNCH.find_iter(swift).map(|m| m.as_str().to_string()).collect()
}

fn app_tabs(swift: &str) -> HashSet<String> {
    TABS.captures(swift).map(|c| c[1].split(',').map(|tab| tab.trim().to_string()).collect()).unwrap_or_default()
}

fn unknown_tabs(map: &Value, tests: &str, tabs: &HashSet<String>) -> Vec<String> {
    let mut named = vec![];
    collect(map, "tab", &mut named);
    named.extend(OPEN_TAB.captures_iter(tests).map(|c| c[1].to_string()));
    let mut out: Vec<String> = named.into_iter().filter(|tab| !tabs.contains(tab)).collect();
    out.sort();
    out.dedup();
    out
}

/// Identifier-shaped quoted strings, other than the id of one of the system's apps.
fn quoted_identifiers(swift: &str) -> Vec<String> {
    QUOTED.captures_iter(swift).map(|c| c[1].to_string()).filter(|id| !id.starts_with("com.apple.")).collect()
}

/// `accessibilityIdentifier("...")` literals.
fn literal_identifiers(swift: &str) -> Vec<String> {
    LITERAL.captures_iter(swift).map(|c| c[1].to_string()).collect()
}

/// `ids` that aren't a known identifier or one of `prefixes` plus a suffix.
fn unknown(ids: &[String], known: &HashSet<String>, prefixes: &HashSet<String>) -> Vec<String> {
    let mut out: Vec<String> = ids
        .iter()
        .filter(|id| !known.contains(*id) && !prefixes.iter().any(|prefix| id.starts_with(&format!("{prefix}."))))
        .cloned()
        .collect();
    out.sort();
    out.dedup();
    out
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn swift_files(dir: &Path, skip: &str) -> Vec<String> {
    let mut found = vec![];
    for entry in walk(dir) {
        let name = entry.strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/");
        if name == skip || !name.ends_with(".swift") {
            continue;
        }
        found.push(read(&entry));
    }
    found
}

fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut found = vec![];
    let mut pending = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().map(Result::unwrap) {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else {
                found.push(path);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_feature_map_names_identifiers_the_app_defines() {
        let root = root().unwrap();
        let known = assigned(&read(&root.join(IDENTIFIERS)));
        let map: Value = serde_json::from_str(&read(&root.join(MAP))).unwrap();
        let prefixes = prefixes(&map);
        let missing = unknown(&map_identifiers(&map), &known, &HashSet::new());
        assert!(missing.is_empty(), "in the feature map, not in AccessibilityId: {missing:?}");

        let launch = launch_source(&read(&root.join(LAUNCH_SWIFT)));
        let missing_launch: Vec<_> = launch_arguments(&map).into_iter().filter(|arg| !launch.contains(arg)).collect();
        assert!(missing_launch.is_empty(), "launch arguments the app doesn't accept: {missing_launch:?}");

        let views = swift_files(&root.join(VIEWS), "AccessibilityId.swift").join("\n");
        let literals = literal_identifiers(&views);
        assert!(literals.is_empty(), "views write their own identifiers: {literals:?}");

        let tests = swift_files(&root.join(UI_TESTS), "").join("\n");
        let unknown_tests = unknown(&quoted_identifiers(&tests), &known, &prefixes);
        assert!(unknown_tests.is_empty(), "UI tests name identifiers the app doesn't define: {unknown_tests:?}");

        let tabs = app_tabs(&read(&root.join(ROOT_VIEW)));
        assert!(!tabs.is_empty(), "no AppTab in {ROOT_VIEW}");
        let missing_tabs = unknown_tabs(&map, &tests, &tabs);
        assert!(missing_tabs.is_empty(), "tabs the app doesn't have: {missing_tabs:?}");
    }

    #[test]
    fn a_map_identifier_the_enum_lacks_is_caught() {
        let known = HashSet::from(["today.start".to_string(), "week.session".to_string()]);
        let prefixes = HashSet::from(["week.session".to_string()]);
        assert_eq!(unknown(&["today.start".into(), "no.such".into()], &known, &prefixes), vec!["no.such".to_string()]);
        assert!(unknown(&["week.session.lower_body".into()], &known, &prefixes).is_empty(), "a pattern takes a suffix");
        assert_eq!(unknown(&["today.start.x".into()], &known, &prefixes), vec!["today.start.x".to_string()]);
    }

    #[test]
    fn a_view_that_writes_its_own_identifier_is_caught() {
        let swift = "Button(\"Start\").accessibilityIdentifier(\"today.start\")\n.identifier(\"today.start\")\n";
        assert_eq!(literal_identifiers(swift), vec!["today.start".to_string(), "today.start".to_string()]);
        assert!(literal_identifiers("Text(\"Start\").identifier(.todayStart)\n").is_empty());
    }

    #[test]
    fn a_tab_the_app_lacks_is_caught() {
        let tabs = app_tabs("private enum AppTab: String {\n    case today, week\n");
        assert_eq!(tabs, HashSet::from(["today".to_string(), "week".to_string()]));
        let map = serde_json::json!({"screens": [{"tab": "today"}, {"tab": "tab.week"}]});
        let tests = "driver.openTab(\"week\")\ndriver.openTab(\"settings\")\n";
        assert_eq!(unknown_tabs(&map, tests, &tabs), vec!["settings".to_string(), "tab.week".to_string()]);
    }

    #[test]
    fn a_launch_argument_the_app_lacks_is_caught() {
        let source = "case fresh = \"-byobot-fresh\"\n";
        let have = launch_source(source);
        assert!(have.contains("-byobot-fresh"));
        assert!(!have.contains("-byobot-missing"));
    }
}
