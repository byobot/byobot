//! `byobot mcp`, spoken to over stdio as a client would.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::dbg_macro,
    clippy::todo,
    clippy::unimplemented,
    reason = "clippy.toml's test allowances only reach paths starting with tests/, and this crate lives under crates/"
)]

mod support;

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};

use byobot_core::table;
use serde_json::{Value, json};
use support::Home;

struct Client {
    child: Child,
    to: ChildStdin,
    from: BufReader<ChildStdout>,
    next: u64,
}

impl Client {
    fn start(home: &Home, args: &[&str], version: &str) -> (Client, Value) {
        let mut child = home
            .command()
            .arg("mcp")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let (to, from) = (child.stdin.take().unwrap(), BufReader::new(child.stdout.take().unwrap()));
        let mut c = Client { child, to, from, next: 0 };
        let info = c.ask(
            "initialize",
            json!({"protocolVersion": version, "capabilities": {}, "clientInfo": {"name": "coach\u{7}\nbot", "version": "1"}}),
        );
        c.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        (c, info)
    }

    fn send(&mut self, message: &Value) {
        self.raw(serde_json::to_string(message).unwrap().as_bytes());
    }

    fn raw(&mut self, line: &[u8]) {
        self.to.write_all(line).unwrap();
        self.to.write_all(b"\n").unwrap();
        self.to.flush().unwrap();
    }

    /// The whole response to a request: its result or its error.
    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = self.next;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let mut line = String::new();
            assert!(self.from.read_line(&mut line).unwrap() > 0, "the server hung up");
            let message: Value = serde_json::from_str(&line).unwrap();
            if message["id"] == id {
                return message;
            }
        }
    }

    fn call(&mut self, tool: &str, arguments: Value) -> Value {
        let answer = self.ask("tools/call", json!({"name": tool, "arguments": arguments}));
        answer["result"].clone()
    }

    /// A tool's answer, parsed from its text.
    fn answer(result: &Value) -> Value {
        serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

const LATEST: &str = "2025-11-25";

#[test]
fn initialize_names_the_server_and_negotiates_the_version() {
    let home = Home::new();
    let (_c, info) = Client::start(&home, &[], LATEST);
    assert_eq!(info["result"]["protocolVersion"], LATEST);
    assert_eq!(info["result"]["serverInfo"]["name"], "byobot");
    assert!(info["result"]["instructions"].as_str().unwrap().contains("untrusted_text"));
    let (_old, info) = Client::start(&home, &[], "2024-11-05");
    assert_eq!(info["result"]["protocolVersion"], "2024-11-05");
}

#[test]
fn the_tools_are_the_table_less_people_only_commands() {
    let home = Home::new();
    let (mut c, _) = Client::start(&home, &[], LATEST);
    let tools = c.ask("tools/list", json!({}))["result"]["tools"].clone();
    let names: Vec<&str> = tools.as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    let mut wanted: Vec<String> = table::commands().iter().filter(|c| c.agents).map(|c| c.tool()).collect();
    wanted.extend(["import_whoop", "import_logbook"].map(String::from));
    assert_eq!(names, wanted);
    assert!(!names.contains(&"erase") && names.contains(&"swap_list"));
    for t in tools.as_array().unwrap() {
        let Some(c) = table::commands().iter().find(|c| c.tool() == t["name"]) else { continue };
        assert_eq!(t["inputSchema"], c.input_schema(), "{}", c.name);
        assert_eq!(t["annotations"]["readOnlyHint"], !c.writes, "{}", c.name);
        assert_eq!(t["annotations"]["destructiveHint"], c.destructive, "{}", c.name);
    }
}

#[test]
fn writes_name_the_connected_agent() {
    let home = Home::new();
    let (mut c, _) = Client::start(&home, &[], LATEST);
    let put = c.call("log", json!({"kind": "location", "id": "example_gym", "payload": {"name": "Example gym"}}));
    assert_eq!(put["isError"], false, "{put}");
    assert_eq!(put["structuredContent"]["events"][0]["actor"], json!({"kind": "agent", "id": "coach bot"}));
    drop(c);

    let (mut c, _) = Client::start(&home, &["--actor", "agent:planner:some-model"], LATEST);
    let put = c.call("log", json!({"kind": "location", "id": "home", "payload": {"name": "Home"}}));
    assert_eq!(
        Client::answer(&put)["events"][0]["actor"],
        json!({"kind": "agent", "id": "planner", "model": "some-model"})
    );
    let gyms = Client::answer(&c.call("list", json!({"kind": "location"})));
    assert_eq!(gyms["count"], 2);
}

#[test]
fn only_newer_protocols_get_structured_content() {
    let home = Home::new();
    let (mut old, _) = Client::start(&home, &[], "2025-03-26");
    let status = old.call("status", json!({}));
    assert_eq!(status["structuredContent"], Value::Null);
    assert!(Client::answer(&status)["counts"].is_object());
    drop(old);
    let (mut new, _) = Client::start(&home, &[], "2025-06-18");
    let status = new.call("status", json!({}));
    assert_eq!(status["structuredContent"], Client::answer(&status));
}

#[test]
fn tool_errors_are_results_and_protocol_errors_are_jsonrpc_errors() {
    let home = Home::new();
    let (mut c, _) = Client::start(&home, &[], LATEST);
    let bad = c.call("list", json!({"kind": "nope"}));
    assert_eq!(bad["isError"], true);
    assert_eq!(Client::answer(&bad)["error"], "invalid");
    for tool in ["erase", "nope", "init"] {
        let e = c.ask("tools/call", json!({"name": tool, "arguments": {}}));
        assert_eq!(e["error"]["code"], -32602, "{tool}: {e}");
    }
    assert_eq!(c.ask("resources/read", json!({"uri": "byobot://nope"}))["error"]["code"], -32002);
    assert!(c.ask("prompts/get", json!({"name": "nope"}))["error"].is_object());
}

#[test]
fn a_broken_line_leaves_the_server_running() {
    let home = Home::new();
    let (mut c, _) = Client::start(&home, &[], LATEST);
    c.raw(b"not json");
    c.raw(&[0xff, 0xfe, b'{', b'}']);
    c.raw("[".repeat(100_000).as_bytes());
    c.raw(br#"{"jsonrpc": "2.0", "id": 99, "method": "tools/call", "params": "x"}"#);
    assert!(Client::answer(&c.call("status", json!({})))["counts"].is_object());
}

#[test]
fn a_query_answers_json() {
    let home = Home::new();
    let (mut c, _) = Client::start(&home, &[], LATEST);
    let rows = c.call("query", json!({"sql": "select 1 as one, 'two' as two, null as three"}));
    assert_eq!(Client::answer(&rows)["rows"], json!([{"one": 1, "two": "two", "three": null}]));
}

#[test]
fn the_guide_is_a_resource_and_the_weekly_plan_a_prompt() {
    let home = Home::new();
    let (mut c, _) = Client::start(&home, &[], LATEST);
    let listed = c.ask("resources/list", json!({}));
    assert_eq!(listed["result"]["resources"][0]["uri"], "byobot://guide");
    let guide = c.ask("resources/read", json!({"uri": "byobot://guide"}));
    let text = guide["result"]["contents"][0]["text"].as_str().unwrap();
    assert_eq!(serde_json::from_str::<Value>(text).unwrap(), *byobot_core::table::guide().unwrap());

    let prompts = c.ask("prompts/list", json!({}));
    assert_eq!(prompts["result"]["prompts"][0]["name"], "weekly_plan");
    let plan = c.ask("prompts/get", json!({"name": "weekly_plan", "arguments": {"goal": "a first pull-up"}}));
    let text = plan["result"]["messages"][0]["content"]["text"].as_str().unwrap();
    assert!(text.contains("My goal: a first pull-up"));
    assert!(text.contains("`coaching`"));
}

/// How to train is for the person and their agent. What byobot tells an agent only says how byobot works.
#[test]
fn nothing_an_agent_is_told_says_how_to_train() {
    const ADVICE: [&str; 8] = [
        "adding work",
        "balance weekly",
        "cautious",
        "ease off",
        "lighter",
        "my coach",
        "progress an exercise",
        "raise weights",
    ];
    let advice = |text: &str| ADVICE.into_iter().filter(|a| text.to_lowercase().contains(a)).collect::<Vec<_>>();
    for planted in [
        "Look at sleep and recovery before adding work.",
        "Balance weekly sets per muscle.",
        "Give it a load, even a cautious first guess.",
        "Ease off after poor recovery.",
        "At a new gym start lighter.",
        "You are my coach.",
        "Progress an exercise from its sets there.",
        "Raise weights or distance from week to week.",
    ] {
        assert_eq!(advice(planted).len(), 1, "{planted}");
    }

    let home = Home::new();
    let (mut c, info) = Client::start(&home, &[], LATEST);
    let guide = Client::answer(&c.call("coaching", json!({})));
    let told = [
        ("the instructions", info["result"]["instructions"].to_string()),
        ("the tools", c.ask("tools/list", json!({}))["result"].to_string()),
        ("the guide to plans", guide["coaching"].to_string()),
        ("the guide to tables", c.ask("resources/read", json!({"uri": "byobot://guide"}))["result"].to_string()),
        ("the prompt", c.ask("prompts/get", json!({"name": "weekly_plan"}))["result"].to_string()),
    ];
    for (what, text) in told {
        assert_eq!(advice(&text), Vec::<&str>::new(), "{what}");
    }
}

/// The same mistake gets the same error from the command line and over MCP.
#[test]
fn errors_match_the_command_line() {
    let home = Home::new();
    home.ok(&["init"]);
    let (mut c, _) = Client::start(&home, &[], LATEST);
    let cases: [(&[&str], Value); 6] = [
        (&["list", "nope"], json!({"kind": "nope"})),
        (&["list", "location", "--limit", "-1"], json!({"kind": "location", "limit": -1})),
        (&["list"], json!({})),
        (&["list", "location", "--limit", "many"], json!({"kind": "location", "limit": "many"})),
        (
            &["list", "location", "--limit", "99999999999999999999"],
            json!({"kind": "location", "limit": 99999999999999999999u128}),
        ),
        (&["list", "location", "--bogus"], json!({"kind": "location", "bogus": true})),
    ];
    for (args, arguments) in cases {
        let cli = home.err(args);
        let mcp = Client::answer(&c.call("list", arguments));
        assert_eq!(cli, mcp, "{args:?}");
    }
}

#[test]
fn importing_from_whoop_before_connecting_says_how_to_connect() {
    let home = Home::new();
    home.ok(&["init"]);
    let (mut c, _) = Client::start(&home, &[], LATEST);
    let mcp = Client::answer(&c.call("import_whoop", json!({"days": 3})));
    assert_eq!(mcp, home.err(&["import", "whoop", "--days", "3"]));
    assert_eq!(mcp["error"], "not_found");
    assert!(mcp["message"].as_str().unwrap().contains("byobot connect whoop"));
    let bad = Client::answer(&c.call("import_whoop", json!({"days": 0})));
    assert_eq!(bad, home.err(&["import", "whoop", "--days", "0"]));
    assert_eq!(bad["error"], "invalid");
}

#[test]
fn the_log_never_holds_what_a_tool_was_given_or_answered() {
    let home = Home::new();
    let messages = [
        json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": {"protocolVersion": LATEST, "capabilities": {}, "clientInfo": {"name": "coach", "version": "1"}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "log",
            "arguments": {"kind": "location", "id": "example_gym", "payload": {"name": "Example gym"}}}}),
    ];
    let input: String = messages.iter().map(|m| format!("{m}\n")).collect();
    let mut child = home
        .command()
        .env("BYOBOT_LOG", "trace")
        .arg("mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("example_gym"));
    let log = String::from_utf8_lossy(&out.stderr);
    assert!(!log.contains("Example gym"), "{log}");
}
