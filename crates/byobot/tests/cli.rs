//! The command line, run as a program.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::dbg_macro,
    clippy::todo,
    clippy::unimplemented,
    reason = "clippy.toml's test allowances only reach paths starting with tests/, and this crate lives under crates/"
)]

mod support;

use std::io::Read;
use std::process::Stdio;

use byobot_core::table;
use serde_json::{Value, json};
use support::{Home, answer, refusal};

fn text(out: &std::process::Output) -> String {
    assert!(out.status.success(), "failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn log_gym(home: &Home) -> Value {
    home.ok(&["log", "location", r#"{"name": "Example gym"}"#, "--id", "example_gym"])
}

#[test]
fn help_lists_every_command_once() {
    let home = Home::new();
    let help = text(&home.run(&["--help"]));
    let listed: Vec<&str> = help
        .lines()
        .filter(|l| l.starts_with("  ") && !l.trim_start().starts_with('-'))
        .map(|l| l.split_whitespace().next().unwrap())
        .collect();
    let mut wanted: Vec<String> =
        table::commands().iter().map(|c| c.name.split(' ').next().unwrap().to_string()).collect();
    wanted.extend(
        [
            "init",
            "mcp",
            "export",
            "restore",
            "backup",
            "rebuild",
            "connect",
            "disconnect",
            "host",
            "server",
            "account",
            "app",
        ]
        .map(String::from),
    );
    wanted.sort();
    wanted.dedup();
    let mut got: Vec<String> = listed.iter().map(|s| s.to_string()).collect();
    got.sort();
    assert_eq!(got, wanted);
    assert_eq!(text(&home.run(&[])), help, "a bare byobot prints its help");
    assert!(text(&home.run(&["swap"])).contains("list"), "a group alone prints its help");
    assert_eq!(text(&home.run(&["--version"])).trim(), format!("byobot {}", env!("CARGO_PKG_VERSION")));
    let whoop = text(&home.run(&["connect", "whoop", "--help"]));
    assert!(whoop.contains("http://localhost:8766/whoop/callback"), "the address the README gives: {whoop}");
    assert!(!home.0.exists(), "help makes no store");
}

#[test]
fn a_commands_help_lists_its_own_options_before_the_shared_ones() {
    let help = text(&Home::new().run(&["effort", "history", "--help"]));
    let at = |flag: &str| help.find(flag).unwrap_or_else(|| panic!("{flag}: {help}"));
    assert!(at("--location") < at("--limit") && at("--limit") < at("--home"), "{help}");
    assert!(at("--home") < at("--profile") && at("--profile") < at("--actor"), "{help}");
}

#[test]
fn init_is_idempotent_and_profiles_keep_their_own_stores() {
    let home = Home::new();
    let first = home.ok(&["init"]);
    assert_eq!(first["created"], true);
    assert_eq!(first["profile"], Value::Null);
    let again = home.ok(&["init"]);
    assert_eq!(again["created"], false);
    assert_eq!(again["device_id"], first["device_id"]);

    log_gym(&home);
    let guest = home.ok(&["--profile", "guest", "init"]);
    assert_eq!(guest["profile"], "guest");
    assert_ne!(guest["device_id"], first["device_id"]);
    let theirs = home.ok(&["--profile", "guest", "list", "location"]);
    assert_eq!(theirs["count"], 0);
    let by_env = answer(&home.command().env("BYOBOT_PROFILE", "guest").args(["list", "location"]).output().unwrap());
    assert_eq!(by_env, theirs);

    let other = Home::new();
    let by_flag = home.ok(&["--home", other.0.to_str().unwrap(), "init"]);
    assert_eq!(by_flag["created"], true);
    assert!(other.0.join("byobot.db").exists());
}

#[test]
fn bad_or_missing_profiles_are_refused_never_made() {
    let home = Home::new();
    home.ok(&["init"]);
    assert_eq!(home.err(&["--profile", "Guest!", "status"])["error"], "invalid");
    let missing = home.err(&["--profile", "gest", "status"]);
    assert_eq!(missing["error"], "not_found");
    assert!(missing["message"].as_str().unwrap().contains("--profile gest init"));
    assert!(!home.0.join("profiles").join("gest").exists());
}

#[test]
fn the_actor_comes_from_the_flag_or_the_environment() {
    let home = Home::new();
    log_gym(&home);
    home.ok(&["--actor", "agent:coach:some-model", "log", "location", r#"{"name": "Home"}"#, "--id", "home"]);
    answer(
        &home
            .command()
            .env("BYOBOT_ACTOR", "human:guest")
            .args(["edit", "location", "home", r#"{"name": "Flat"}"#])
            .output()
            .unwrap(),
    );
    let events = home.ok(&["list", "event"]);
    let who: Vec<(&str, &str, &Value)> = events["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| (e["actor_kind"].as_str().unwrap(), e["actor_id"].as_str().unwrap(), &e["actor_model"]))
        .collect();
    assert_eq!(
        who,
        [("human", "guest", &Value::Null), ("agent", "coach", &json!("some-model")), ("human", "me", &Value::Null)]
    );
    for bad in ["robot:x", "human:", "human:me:model", "agent"] {
        assert_eq!(home.err(&["--actor", bad, "status"])["error"], "invalid", "{bad}");
    }
}

#[test]
fn json_arguments_come_from_text_files_stdin_and_json_lines() {
    let home = Home::new();
    let dir = Home::new();
    std::fs::create_dir_all(&dir.0).unwrap();
    let file = dir.0.join("gym.json");
    std::fs::write(&file, r#"{"name": "Example gym"}"#).unwrap();
    home.ok(&["log", "location", &format!("@{}", file.display()), "--id", "example_gym"]);
    answer(&home.run_with(&["log", "location", "-", "--id", "home"], r#"{"name": "Home"}"#));
    let lines = [
        r#"{"kind": "activity", "id": "x.sled_push", "payload": {"name": "Sled push"}}"#,
        r#"{"kind": "location", "id": "park", "payload": {"name": "Park"}}"#,
    ]
    .join("\n");
    let batch = answer(&home.run_with(&["log", "batch", "-"], &lines));
    assert_eq!(batch["events"].as_array().unwrap().len(), 2);
    assert_eq!(home.ok(&["list", "location"])["count"], 3);
    assert_eq!(home.err(&["log", "location", "{nope", "--id", "x"])["error"], "invalid");
    assert_eq!(home.err(&["log", "location", "@/no/such/file.json", "--id", "x"])["error"], "not_found");
}

#[test]
fn writes_can_be_edited_undone_removed_and_erased() {
    let home = Home::new();
    let put = log_gym(&home);
    let edit = home.ok(&["edit", "location", "example_gym", r#"{"name": "Gym"}"#]);
    assert_eq!(home.ok(&["list", "location", "--id", "example_gym"])["items"][0]["name"], "Gym");
    home.ok(&["undo", edit["events"][0]["id"].as_str().unwrap()]);
    assert_eq!(home.ok(&["list", "location", "--id", "example_gym"])["items"][0]["name"], "Example gym");
    home.ok(&["remove", "location", "example_gym", "--reason", "moved"]);
    assert_eq!(home.ok(&["list", "location"])["count"], 0);
    let versions = home.ok(&["versions", "location", "example_gym"]);
    assert!(versions["versions"].as_array().unwrap().iter().any(|v| v["id"] == put["events"][0]["id"]));
    home.ok(&["erase", "location", "example_gym"]);
    assert_eq!(home.ok(&["versions", "location", "example_gym"])["record"]["erased"], true);
    let agent = home.err(&["--actor", "agent:coach", "erase", "location", "example_gym"]);
    assert_eq!(agent["error"], "forbidden");
}

#[test]
fn reads_and_setup_commands_answer() {
    let home = Home::new();
    log_gym(&home);
    let ok = home.ok(&["validate", "location", r#"{"name": "Park"}"#, "--id", "park"]);
    assert_eq!(ok["valid"], true, "{ok}");
    assert!(home.ok(&["schema"]).is_object());
    assert!(home.ok(&["schema", "vocabulary"]).is_object());
    let rows = home.ok(&["query", "select count(*) as n from locations"]);
    assert_eq!(rows["rows"][0]["n"], 1);
    assert!(home.ok(&["describe"]).is_object());
    assert!(home.ok(&["review"]).is_object());
    let rebuilt = home.ok(&["rebuild"]);
    assert_eq!(rebuilt["counts"], home.ok(&["status"])["counts"]);
}

#[test]
fn switches_take_yes_and_no() {
    let home = Home::new();
    home.ok(&["log", "activity", r#"{"name": "Sled push"}"#, "--id", "x.sled_push"]);
    let mine = home.ok(&["list", "activity", "--no-library"]);
    assert_eq!(mine["count"], 1);
    let shipped = home.ok(&["list", "activity", "--library", "--limit", "1"]);
    assert_ne!(shipped["items"][0]["id"], "x.sled_push");
    assert_eq!(home.err(&["list", "activity", "--library=yes"])["error"], "invalid");
}

#[test]
fn import_activities_keeps_yours_unless_told() {
    let home = Home::new();
    home.ok(&["log", "activity", r#"{"name": "Sled push"}"#, "--id", "x.sled_push"]);
    let list = r#"[{"id": "x.sled_push", "name": "Prowler"}]"#;
    home.ok(&["import", "activities", list]);
    assert_eq!(home.ok(&["list", "activity", "--id", "x.sled_push"])["items"][0]["name"], "Sled push");
    home.ok(&["import", "activities", list, "--existing", "replace"]);
    assert_eq!(home.ok(&["list", "activity", "--id", "x.sled_push"])["items"][0]["name"], "Prowler");
}

#[test]
fn export_writes_a_private_file_once_and_restore_needs_an_empty_store() {
    let home = Home::new();
    log_gym(&home);
    let dir = Home::new();
    std::fs::create_dir_all(&dir.0).unwrap();
    let path = dir.0.join("logbook.jsonl");
    let path = path.to_str().unwrap();
    let out = home.ok(&["export", path]);
    assert_eq!(out["events"], 1);
    assert!(out["note"].as_str().unwrap().contains("key"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(path).unwrap().permissions().mode() & 0o777, 0o600);
    }
    assert!(!std::path::Path::new(&format!("{path}.partial")).exists());
    assert_eq!(home.err(&["export", path])["error"], "conflict");
    assert_eq!(home.err(&["export", "/no/such/folder/x.jsonl"])["error"], "not_found");

    assert_eq!(home.err(&["restore", path])["error"], "conflict");
    home.ok(&["--profile", "copy", "restore", path]);
    assert_eq!(home.ok(&["--profile", "copy", "list", "location"])["items"][0]["name"], "Example gym");
}

#[test]
fn a_phones_export_imports_once() {
    let dir = Home::new();
    std::fs::create_dir_all(&dir.0).unwrap();
    let phone = byobot_ffi::Store::open(dir.0.join("phone.db").to_string_lossy().into()).unwrap();
    phone.run("log".into(), r#"{"kind": "location", "id": "home", "payload": {"name": "Home"}}"#.into()).unwrap();
    let weight = json!([{"source": "apple_health", "source_id": "a1", "type": "HKQuantityTypeIdentifierBodyMass",
        "start": "2026-03-01T07:00:00Z", "end": "2026-03-01T07:00:00Z", "value": 80.5, "unit": "kg"}]);
    phone.ingest(weight.to_string(), "[]".into()).unwrap();
    let path = dir.0.join("phone.jsonl");
    std::fs::write(&path, phone.export().unwrap()).unwrap();

    let home = Home::new();
    log_gym(&home);
    let import = ["import", "logbook", path.to_str().unwrap()];
    assert_eq!(home.ok(&import)["events"], json!({"accepted": 2}));
    assert_eq!(home.ok(&import)["events"], json!({"duplicate": 2}));
    assert_eq!(home.ok(&["list", "location"])["items"].as_array().unwrap().len(), 2);
}

#[test]
fn importing_another_logbook_twice_brings_it_in_once() {
    let home = Home::new();
    log_gym(&home);
    let dir = Home::new();
    std::fs::create_dir_all(&dir.0).unwrap();
    let path = dir.0.join("logbook.jsonl");
    let path = path.to_str().unwrap();
    home.ok(&["export", path]);

    let other = ["--profile", "other"];
    home.ok(&[&other[..], &["init"]].concat());
    home.ok(&[&other[..], &["log", "location", r#"{"name": "Home"}"#, "--id", "home"]].concat());
    let import = [&other[..], &["import", "logbook", path]].concat();
    assert_eq!(home.ok(&import)["events"], json!({"accepted": 1}));
    assert_eq!(home.ok(&import)["events"], json!({"duplicate": 1}));
    let listed = home.ok(&[&other[..], &["list", "location"]].concat());
    let mut names: Vec<&str> =
        listed["items"].as_array().unwrap().iter().map(|l| l["name"].as_str().unwrap()).collect();
    names.sort();
    assert_eq!(names, ["Example gym", "Home"]);
    assert_eq!(
        home.err(&[&other[..], &["import", "logbook", "/no/such/logbook.jsonl"]].concat())["error"],
        "not_found"
    );
}

#[test]
fn mistakes_are_json_errors() {
    let home = Home::new();
    home.ok(&["init"]);
    for args in [
        &["log"][..],
        &["log", "nope", "{}"],
        &["list", "location", "--limit", "many"],
        &["list", "location", "--limit", "99999999999999999999"],
        &["list", "location", "--bogus"],
        &["list", "effort", "--since", "yesterday"],
        &["nope"],
    ] {
        let e = home.err(args);
        assert_eq!(e["error"], "invalid", "{args:?}: {e}");
    }
}

#[test]
fn a_closed_pipe_ends_quietly() {
    let home = Home::new();
    home.ok(&["init"]);
    let mut child = home
        .command()
        .args(["list", "activity", "--limit", "500"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    drop(child.stdout.take());
    let mut stderr = String::new();
    child.stderr.take().unwrap().read_to_string(&mut stderr).unwrap();
    assert!(child.wait().unwrap().success(), "{stderr}");
    assert!(stderr.is_empty(), "{stderr}");
}

#[test]
fn errors_on_stderr_are_parseable_even_for_usage() {
    let home = Home::new();
    let e = refusal(&home.run(&["list", "a", "b"]));
    assert_eq!(e["error"], "invalid");
    assert!(e["details"]["usage"].as_str().unwrap().starts_with("byobot list"));
    let missing = home.err(&["app", "remove"]);
    assert!(missing["message"].as_str().unwrap().ends_with("not provided: <ID>"), "{missing}");
    let no_value = home.err(&["list", "location", "--id"]);
    assert_eq!(no_value["details"], Value::Null, "{no_value}");
}

#[test]
fn an_unknown_flag_gets_the_cores_answer_for_every_command() {
    let home = Home::new();
    home.ok(&["init"]);
    let e = home.err(&["same_as", "a", "b", "--bogus"]);
    assert!(e["message"].as_str().unwrap().starts_with("same_as doesn't take bogus"), "{e}");
    let sql = "-- the newest\nselect 1 as one";
    let e = home.err(&["query", sql]);
    assert!(e["message"].as_str().unwrap().contains("tip: to pass"), "{e}");
    assert_eq!(home.ok(&["query", "--", sql])["rows"][0]["one"], 1);
}

#[test]
fn removing_an_account_asks_in_a_terminal_and_keeps_it_otherwise() {
    let home = Home::new();
    home.ok(&["--profile", "guest", "init"]);
    let e = home.err(&["--profile", "guest", "account", "remove"]);
    assert!(e["message"].as_str().unwrap().contains("in a terminal"), "{e}");
    assert!(home.0.join("profiles/guest/byobot.db").is_file());
    assert_eq!(home.ok(&["account", "list"])["accounts"][0]["account"], "guest");
}

#[test]
fn connect_needs_a_terminal_and_disconnect_without_a_sign_in_changes_nothing() {
    let home = Home::new();
    home.ok(&["init"]);
    let e = home.err(&["connect", "whoop", "--client-id", "app"]);
    assert!(e["message"].as_str().unwrap().contains("in a terminal"), "{e}");
    assert_eq!(home.ok(&["disconnect", "whoop"]), json!({"disconnected": false}));
}
