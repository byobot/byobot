//! The command line, built from the core's command table and the program's own commands. Answers are JSON on
//! stdout; a mistake is a JSON error on stderr with exit status 1.

use std::io::{BufRead, IsTerminal, Read, Write};
use std::path::Path;
use std::process::ExitCode;

use byobot_core::error::Error;
use byobot_core::table::{self, Param, Type};
use clap::error::{ContextKind, ErrorKind};
use clap::{Arg, ArgAction, ArgMatches};
use serde_json::{Map, Value, json};
use zeroize::Zeroizing;

use crate::home::{Home, tilde};
use crate::host::links::{AppId, AppLink};
use crate::host::mail::{Asks, Mail};
use crate::host::{self, Host, notice};
use crate::whoop::{self, Whoop};
use crate::{backup, commands, mascot, mcp};

const ABOUT: &str = "byobot: an open source personal health operating system. you own your data. bring any agent. (plus an opinionated workout app)";

/// `byobot --help` lists the commands in the order someone needs them.
const SECTIONS: [(&str, &[&str]); 5] = [
    ("start", &["init", "status", "mcp", "connect", "import"]),
    (
        "training data",
        &[
            "planning",
            "log",
            "list",
            "review",
            "progress",
            "describe",
            "query",
            "effort",
            "equipment",
            "plan",
            "swap",
            "workout",
        ],
    ),
    (
        "fixing",
        &["edit", "remove", "undo", "conflicts", "resolve", "correct", "exclude", "same_as", "versions", "erase"],
    ),
    ("setup", &["export", "restore", "backup", "rebuild", "schema", "validate", "disconnect"]),
    ("server", &["host", "server", "account", "app", "sync"]),
];

const GROUPS: [(&str, &str); 12] = [
    ("account", "A profile as an account on this machine's server"),
    ("app", "Apps an account approved on this machine's server"),
    ("connect", "Sign in to a service to import from, such as WHOOP"),
    ("disconnect", "Sign out of a service and forget its tokens; what was imported stays"),
    ("effort", "What you did of one activity"),
    ("equipment", "The equipment at a gym"),
    ("import", "Bring in data from elsewhere"),
    ("plan", "The plan you follow"),
    ("server", "This machine's server"),
    ("swap", "Activities that can stand in for one another"),
    ("sync", "What this phone's server refused"),
    ("workout", "The workout you're doing now"),
];

/// The program's own commands, which only people at a terminal run.
fn own() -> Vec<clap::Command> {
    let path = |help: &'static str| Arg::new("path").value_name("PATH").required(true).help(help);
    vec![
        clap::Command::new("init").about("Create this profile's store. Safe to run again."),
        clap::Command::new("mcp").about("Serve the commands to an agent over MCP on stdin and stdout.").long_about(
            "Serve the commands to an agent over MCP on stdin and stdout. Point your agent's MCP settings at \
             `byobot mcp`. Writes are attributed to the agent, by the name it gives, or by --actor if that is an \
             agent.",
        ),
        clap::Command::new("export")
            .about("Write the whole logbook to a file, to back it up or move it.")
            .long_about(
                "Write the whole logbook to a file, to back it up or move it. The file holds the store's key; keep \
                 it private. Erasing a record later doesn't reach copies already exported.",
            )
            .arg(path("Where to write it, such as byobot-export.jsonl.")),
        clap::Command::new("restore")
            .about("Restore the logbook from an export into a store with nothing in it.")
            .arg(path("The export file.")),
        clap::Command::new("backup")
            .about("Copy every profile's store, and the server's accounts, into a new folder. Safe while the server runs.")
            .long_about(
                "Copy every profile's store in this home, and the server's accounts, into a new folder that is a byobot \
                 home of its own, safe while the server runs. Restore by stopping the server and using the folder as \
                 the home. Sign-ins to services such as WHOOP aren't copied.",
            )
            .arg(path("A folder that doesn't exist yet.")),
        clap::Command::new("rebuild").about("Rebuild every derived table from the logbook."),
        clap::Command::new("connect").about(group_about("connect")).subcommand(
            clap::Command::new("whoop")
                .about("Sign in to WHOOP with your own WHOOP developer app. Run it once, in a terminal.")
                .long_about(format!(
                    "Sign in to WHOOP with your own WHOOP developer app. Run it once, in a terminal. Add {} as a \
                     redirect URL in your WHOOP app first. The client secret is asked for and never shown; it and \
                     the tokens are kept in your Keychain on a Mac, else in a file only you can read.",
                    whoop::redirect()
                ))
                .arg(
                    Arg::new("client_id")
                        .long("client-id")
                        .value_name("ID")
                        .help("Your WHOOP app's client id. Asked for if left out."),
                ),
        ),
        clap::Command::new("disconnect")
            .about(group_about("disconnect"))
            .subcommand(clap::Command::new("whoop").about("Revoke byobot's access at WHOOP and forget the tokens.")),
        clap::Command::new("host")
            .about("Serve each named profile as an account: sync for phones, MCP and the HTTP API for agents.")
            .long_about(
                "Serve each named profile in this home as an account: sync for phones, MCP and the HTTP API for \
                 agents, each app signed in to one account with OAuth. It speaks plain HTTP on --listen; put HTTPS in \
                 front of it, such as Caddy or Tailscale, at --url. With BYOBOT_WHOOP_CLIENT_ID and \
                 BYOBOT_WHOOP_CLIENT_SECRET set to a WHOOP developer app whose redirect URL is --url followed by \
                 /whoop/callback, people connect their own WHOOP from a link, and the server imports it when \
                 they or an app of theirs connects, at most hourly. With BYOBOT_MAIL_SERVER, BYOBOT_MAIL_USERNAME, \
                 BYOBOT_MAIL_PASSWORD, BYOBOT_MAIL_FROM and BYOBOT_NOTICE_LOCK set, people give an email address \
                 when they join. With BYOBOT_APP_LINK set to the app's page on TestFlight or the App Store, an invite's \
                 page offers the app first, and with BYOBOT_APP_ID set to your Apple team and the app's id, the app opens \
                 invites and saves sign-in keys by itself.",
            )
            .arg(
                Arg::new("url")
                    .long("url")
                    .value_name("URL")
                    .required(true)
                    .help("Where people reach the server, such as https://byobot.example.com."),
            )
            .arg(
                Arg::new("listen")
                    .long("listen")
                    .value_name("ADDR")
                    .default_value(host::LISTEN)
                    .help("The address to listen on, behind HTTPS."),
            ),
        clap::Command::new("server")
            .about(group_about("server"))
            .subcommand(
                clap::Command::new("name")
                    .about("Name the server. The byobot app uses the name where it says your server.")
                    .arg(Arg::new("name").value_name("NAME").required(true).help("Such as Home. \"\" removes the name.")),
            )
            .subcommand(clap::Command::new("notice_key").about(
                "Make the key that reads people's email addresses, to keep away from the server, and the lock the \
                 server seals them with.",
            ))
            .subcommand(
                clap::Command::new("notice")
                    .about("Email everyone on the server, such as about a break-in. Asks for the notice key.")
                    .long_about(
                        "Email everyone on the server who gave an address, each in a message of their own, or only \
                         --profile. It asks for the notice key, shows the message and how many people it goes to, and \
                         sends nothing until you say so. It sends through the mail service that BYOBOT_MAIL_SERVER, \
                         BYOBOT_MAIL_USERNAME, BYOBOT_MAIL_PASSWORD and BYOBOT_MAIL_FROM set, and works on any \
                         computer that has the byobot home or a backup of it.",
                    )
                    .arg(Arg::new("file").value_name("FILE").required(true).help(
                        "A text file with the subject on its first line and the message under it.",
                    )),
            ),
        clap::Command::new("account")
            .about(group_about("account"))
            .subcommand(
                clap::Command::new("invite")
                    .about("A link that lets someone new join, once, within a week. They pick a username.")
                    .long_about(
                        "A link that lets someone new join, once, within a week. They pick a username and get their \
                         sign-in key. With --profile, it's for whoever keeps that profile's logbook: they join with its \
                         name, and the logbook is locked with their key.",
                    ),
            )
            .subcommand(
                clap::Command::new("cancel_invite")
                    .about("End an invite nobody used.")
                    .arg(Arg::new("id").value_name("ID").required(true).help("As `byobot account list` shows it.")),
            )
            .subcommand(
                clap::Command::new("admin")
                    .about("Make --profile the server's admin, who can invite people from the byobot app."),
            )
            .subcommand(
                clap::Command::new("list")
                    .about("Every account on this machine's server, and the invites that wait to be used."),
            )
            .subcommand(clap::Command::new("remove").about(
                "Remove --profile's account and its logbook for good, with the server stopped. Asks you to type its \
                 username.",
            )),
        clap::Command::new("app")
            .about(group_about("app"))
            .subcommand(clap::Command::new("list").about("The apps --profile approved."))
            .subcommand(
                clap::Command::new("remove")
                    .about("Take back an app's approval.")
                    .arg(Arg::new("id").value_name("ID").required(true).help("Its id, as `app list` shows it.")),
            ),
    ]
}

/// The whole command line.
fn parser() -> clap::Command {
    let mut root =
        clap::Command::new("byobot")
            .version(env!("CARGO_PKG_VERSION"))
            .about(ABOUT)
            .disable_help_subcommand(true)
            .subcommand_value_name("command")
            .next_display_order(100)
            .arg(
                Arg::new("home")
                    .long("home")
                    .global(true)
                    .value_name("DIR")
                    .help("Use this byobot home instead of $BYOBOT_HOME or ~/.byobot."),
            )
            .arg(Arg::new("profile").long("profile").global(true).value_name("NAME").help(
                "Use this person's profile, with its own store. Default: $BYOBOT_PROFILE, else the default profile.",
            ))
            .arg(
                Arg::new("actor")
                    .long("actor")
                    .global(true)
                    .value_name("KIND:ID[:MODEL]")
                    .help("Who is acting: human:ID or agent:ID[:MODEL]. Default: $BYOBOT_ACTOR, else human:me."),
            );
    let mut groups: Vec<(&str, clap::Command)> = vec![];
    for c in commands::all() {
        match c.name.split_once(' ') {
            Some((group, leaf)) => {
                let at = match groups.iter().position(|(g, _)| *g == group) {
                    Some(at) => at,
                    None => {
                        groups.push((group, clap::Command::new(group).about(group_about(group))));
                        groups.len() - 1
                    }
                };
                let g = std::mem::replace(&mut groups[at].1, clap::Command::new(group));
                groups[at].1 = g.subcommand(leaf_command(c, leaf));
            }
            None => root = root.subcommand(leaf_command(c, c.name)),
        }
    }
    for (_, g) in groups {
        root = root.subcommand(g);
    }
    root = root.subcommands(own());
    let overview = overview(&root);
    root.help_template(format!("{{about}}\n\nusage: {{usage}}\n\n{overview}\n\noptions:\n{{options}}"))
}

fn group_about(group: &str) -> &'static str {
    GROUPS.iter().find(|(g, _)| *g == group).map_or("", |(_, about)| about)
}

fn leaf_command(c: &'static table::Command, leaf: &'static str) -> clap::Command {
    let mut cmd = clap::Command::new(leaf).about(c.summary).long_about(c.help());
    for p in &c.params {
        cmd = cmd.args(args(p));
    }
    cmd
}

/// A parameter's arguments. Only the core checks values, so every surface refuses a bad one the same way.
fn args(p: &Param) -> Vec<Arg> {
    let mut help = p.help.to_string();
    if !p.choices.is_empty() {
        help += &format!(" One of: {}.", p.choices.join(", "));
    }
    if p.kind == Type::Json {
        help += " JSON, @path to read a file, or - to read stdin.";
    }
    if let Some(d) = &p.default {
        help += &format!(" Default: {d}.");
    }
    let flag = p.name.replace('_', "-");
    let arg = Arg::new(p.name).help(help);
    match (p.positional, p.kind) {
        (true, _) => vec![arg.value_name(p.name.to_uppercase())],
        (false, Type::Boolean) => {
            let no = format!("no_{}", p.name);
            vec![
                arg.long(flag.clone()).action(ArgAction::SetTrue).overrides_with(no.clone()),
                Arg::new(no).long(format!("no-{flag}")).action(ArgAction::SetTrue).hide(true).overrides_with(p.name),
            ]
        }
        (false, kind) => {
            vec![arg.long(flag).value_name(p.name.to_uppercase()).allow_negative_numbers(kind == Type::Integer)]
        }
    }
}

/// The commands by section, each with the first clause of its summary.
fn overview(root: &clap::Command) -> String {
    let mut out = String::from("commands:");
    for (section, names) in SECTIONS {
        out += &format!("\n\n{section}:");
        for name in names {
            let about =
                root.find_subcommand(name).and_then(|c| c.get_about()).map(|a| a.to_string()).unwrap_or_default();
            let first = about.split(['.', ':', ',', ';']).next().unwrap_or_default();
            out += &format!("\n  {name:<12}{first}");
        }
    }
    out
}

/// `KIND:ID[:MODEL]`, such as `human:me` or `agent:claude_code:some-model`.
pub fn parse_actor(text: &str) -> Result<Value, Error> {
    let bad = || Error::Invalid(format!("actor must look like human:ID or agent:ID[:MODEL], not {text:?}"));
    let mut parts = text.splitn(3, ':');
    let (kind, id, model) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default(), parts.next());
    if !["human", "agent"].contains(&kind) || id.is_empty() || (kind == "human" && model.is_some()) {
        return Err(bad());
    }
    let mut actor = json!({"kind": kind, "id": id});
    if let Some(m) = model.filter(|m| !m.is_empty()) {
        actor["model"] = m.into();
    }
    Ok(actor)
}

/// A JSON argument: literal JSON, `@path` for a file or `-` for stdin. A file may be JSON lines. With `text_ok`, an
/// argument that isn't JSON is taken as text.
fn read_json(text: &str, text_ok: bool) -> Result<Value, Error> {
    let (raw, from) = match text.strip_prefix('@') {
        _ if text == "-" => {
            let mut raw = String::new();
            std::io::stdin()
                .read_to_string(&mut raw)
                .map_err(|e| Error::Invalid(format!("could not read stdin: {e}")))?;
            (raw, "stdin".to_string())
        }
        Some(path) => {
            let raw = std::fs::read_to_string(path).map_err(|e| match e.kind() {
                std::io::ErrorKind::NotFound => Error::NotFound(format!("no file {path}")),
                _ => Error::Invalid(format!("could not read {path}: {e}")),
            })?;
            (raw, path.to_string())
        }
        None => (text.to_string(), String::new()),
    };
    match serde_json::from_str(&raw) {
        Ok(v) => Ok(v),
        Err(_) if from.is_empty() && text_ok => Ok(Value::String(raw)),
        Err(first) => {
            if !from.is_empty()
                && let Ok(lines) = raw
                    .lines()
                    .filter(|l| !l.trim().is_empty())
                    .map(serde_json::from_str)
                    .collect::<Result<Vec<_>, _>>()
            {
                return Ok(Value::Array(lines));
            }
            let from = if from.is_empty() { "the argument".to_string() } else { from };
            Err(Error::Invalid(format!("could not read JSON from {from}: {first}")))
        }
    }
}

/// The arguments given for `c`, as the table takes them.
fn values(c: &table::Command, m: &ArgMatches) -> Result<Map<String, Value>, Error> {
    let mut out = Map::new();
    for p in &c.params {
        let v = match p.kind {
            Type::Boolean if !p.positional => {
                if m.get_flag(p.name) {
                    Some(Value::Bool(true))
                } else if m.get_flag(&format!("no_{}", p.name)) {
                    Some(Value::Bool(false))
                } else {
                    None
                }
            }
            kind => match m.get_one::<String>(p.name) {
                None => None,
                Some(s) => Some(match kind {
                    Type::Json => read_json(s, p.types.contains(&"string"))?,
                    Type::Integer | Type::Boolean => serde_json::from_str(s).unwrap_or_else(|_| s.clone().into()),
                    Type::Text => s.clone().into(),
                }),
            },
        };
        if let Some(v) = v {
            out.insert(p.name.into(), v);
        }
    }
    Ok(out)
}

pub fn main() -> ExitCode {
    let mut root = parser();
    let matches = match root.try_get_matches_from_mut(std::env::args_os()) {
        Ok(m) => m,
        Err(e) if matches!(e.kind(), ErrorKind::DisplayHelp | ErrorKind::DisplayVersion) => {
            let _ = e.print();
            return ExitCode::SUCCESS;
        }
        Err(e) => return fail(&usage_error(&e)),
    };
    let Some((name, sub)) = matches.subcommand() else {
        if std::io::stderr().is_terminal() {
            eprintln!(
                "{}\n",
                mascot::banner(
                    std::env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty()),
                    mascot::columns(std::io::stderr())
                )
            );
        }
        return help(&mut root);
    };
    let (name, sub) = match sub.subcommand() {
        Some((leaf, m)) => (format!("{name} {leaf}"), m),
        None if GROUPS.iter().any(|(g, _)| *g == name) => {
            let Some(group) = root.find_subcommand_mut(name) else {
                return fail(&Error::Store(format!("no command group {name}")).to_json());
            };
            return help(group);
        }
        None => (name.to_string(), sub),
    };
    match run(&name, sub) {
        Ok(Some(out)) => print(&out),
        Ok(None) => ExitCode::SUCCESS,
        Err(e) => fail(&e.to_json()),
    }
}

fn run(name: &str, m: &ArgMatches) -> Result<Option<Value>, Error> {
    let text = |id: &str| m.get_one::<String>(id).cloned();
    let home = Home::find(text("home"), text("profile"))?;
    let actor = match text("actor").or_else(|| std::env::var("BYOBOT_ACTOR").ok().filter(|a| !a.is_empty())) {
        Some(a) => Some(parse_actor(&a)?),
        None => None,
    };
    let out = match name {
        "init" => {
            let existed = home.store_path().exists();
            let store = home.open(true)?;
            json!({"home": tilde(&home.dir), "profile": home.profile, "device_id": store.device_id(),
                "created": !existed})
        }
        "mcp" => {
            mcp::serve(home, actor.filter(|a| a["kind"] == "agent"))?;
            return Ok(None);
        }
        "export" => backup::export(&mut home.open(false)?, Path::new(&text("path").unwrap_or_default()))?,
        "backup" => backup::backup(&home.root, Path::new(&text("path").unwrap_or_default()))?,
        "restore" => backup::restore(&mut home.open(true)?, Path::new(&text("path").unwrap_or_default()))?,
        "connect whoop" => connect_whoop(&home, text("client_id"))?,
        "disconnect whoop" => {
            home.unlocked()?;
            Whoop::new(&home.dir).disconnect()?
        }
        "host" => {
            let host = Host::new(
                home.root.clone(),
                &text("url").unwrap_or_default(),
                host::Settings {
                    whoop: whoop_app()?,
                    asks: Asks::from_settings(var)?,
                    app: AppLink::from_settings(var)?,
                    app_id: AppId::from_settings(var)?,
                },
            )?;
            host::run(host, &text("listen").unwrap_or_default())?;
            return Ok(None);
        }
        "server name" => host::name_server(&home, &text("name").unwrap_or_default())?,
        "server notice_key" => notice::key()?,
        "server notice" => {
            let file = text("file").unwrap_or_default();
            notice::send(&home, Path::new(&file), &Mail::from_settings(var)?, notice_key, send_notice)?
        }
        "account invite" => host::invite(&home)?,
        "account cancel_invite" => host::cancel_invite(&home, &text("id").unwrap_or_default())?,
        "account admin" => host::make_admin(&home)?,
        "account list" => host::list(&home)?,
        "account remove" => host::remove(&home, typed_name)?,
        "app list" => host::apps(&home)?,
        "app remove" => host::remove_app(&home, &text("id").unwrap_or_default())?,
        "rebuild" => {
            let mut store = home.open(false)?;
            store.rebuild()?;
            let counts: Map<String, Value> = store.counts()?.into_iter().map(|(t, n)| (t.into(), n.into())).collect();
            json!({"counts": counts})
        }
        name => {
            let Some(c) = commands::named(name) else {
                return Err(Error::Invalid(format!("no command {name}")));
            };
            let args = values(c, m)?;
            let actor = actor.unwrap_or_else(|| json!({"kind": "human", "id": "me"}));
            c.run(&mut home.open(false)?, &actor, args)?
        }
    };
    Ok(Some(out))
}

/// A setting from the environment, None if it's empty.
fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// The server's WHOOP app, from BYOBOT_WHOOP_CLIENT_ID and BYOBOT_WHOOP_CLIENT_SECRET.
fn whoop_app() -> Result<Option<whoop::App>, Error> {
    match (var("BYOBOT_WHOOP_CLIENT_ID"), var("BYOBOT_WHOOP_CLIENT_SECRET")) {
        (Some(client_id), Some(client_secret)) => Ok(Some(whoop::App { client_id, client_secret })),
        (None, None) => Ok(None),
        _ => Err(Error::Invalid("set both BYOBOT_WHOOP_CLIENT_ID and BYOBOT_WHOOP_CLIENT_SECRET, or neither".into())),
    }
}

fn connect_whoop(home: &Home, client_id: Option<String>) -> Result<Value, Error> {
    if !terminal() {
        return Err(Error::Invalid(
            "run `byobot connect whoop` in a terminal, so it can ask for your client secret".into(),
        ));
    }
    let client_id = match client_id {
        Some(id) => id,
        None => {
            eprint!("WHOOP client id: ");
            let mut line = String::new();
            std::io::stdin().read_line(&mut line).map_err(|e| Error::Invalid(e.to_string()))?;
            line.trim().to_string()
        }
    };
    let secret = rpassword::prompt_password("WHOOP client secret (not shown): ")
        .map_err(|e| Error::Invalid(format!("can't read the client secret: {e}")))?;
    if client_id.is_empty() || secret.trim().is_empty() {
        return Err(Error::Invalid("connect whoop needs your WHOOP app's client id and secret".into()));
    }
    home.open(false)?;
    let app = whoop::App { client_id, client_secret: secret.trim().into() };
    Whoop::new(&home.dir).connect(&app, |url| {
        eprintln!("Opening WHOOP's sign-in in your browser. If it doesn't open, visit:\n{url}");
        let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        let _ = std::process::Command::new(opener)
            .arg(url)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    })
}

fn notice_key() -> Result<Zeroizing<String>, Error> {
    if !terminal() {
        return Err(Error::Invalid(
            "run `byobot server notice` in a terminal, so it can ask for your notice key".into(),
        ));
    }
    rpassword::prompt_password("Notice key (not shown): ")
        .map(Zeroizing::new)
        .map_err(|e| Error::Invalid(format!("can't read the notice key: {e}")))
}

fn send_notice(shown: &str) -> Result<bool, Error> {
    eprint!("\n{shown}\nType send to send it: ");
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).map_err(|e| Error::Invalid(e.to_string()))?;
    Ok(line.trim() == "send")
}

fn terminal() -> bool {
    std::io::stdin().is_terminal() && std::io::stderr().is_terminal()
}

/// Whether the person typed `account` to confirm removing it.
fn typed_name(account: &str) -> Result<bool, Error> {
    confirm(account, terminal(), &mut std::io::stdin().lock(), &mut std::io::stderr())
}

fn confirm(account: &str, terminal: bool, typed: &mut impl BufRead, asked: &mut impl Write) -> Result<bool, Error> {
    if !terminal {
        return Err(Error::Invalid("run `byobot account remove` in a terminal, so it can ask you to confirm".into()));
    }
    let _ = write!(asked, "This removes the account and its whole logbook for good. Type its username to go on: ");
    let mut line = String::new();
    typed.read_line(&mut line).map_err(|e| Error::Invalid(e.to_string()))?;
    Ok(line.trim() == account)
}

/// A command line clap refused. An unknown `--flag` of a table command gets the core's answer, as over MCP.
fn usage_error(e: &clap::Error) -> Value {
    let text = e.render().to_string();
    let usage = text.lines().find_map(|l| l.strip_prefix("Usage: ")).unwrap_or_default();
    let name: Vec<&str> =
        usage.split(' ').skip(1).take_while(|w| w.chars().all(|c| c.is_ascii_lowercase() || c == '_')).collect();
    let flag = e.get(ContextKind::InvalidArg).map(|a| a.to_string()).unwrap_or_default();
    let arg = flag.strip_prefix("--").and_then(|a| a.split('=').next()).unwrap_or_default();
    let a_flag = !arg.is_empty() && arg.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if e.kind() == ErrorKind::UnknownArgument
        && a_flag
        && let Some(c) = commands::named(&name.join(" "))
        && let Err(core) = c.check(Map::from_iter([(arg.replace('-', "_"), Value::Bool(true))]))
    {
        return core.to_json();
    }
    let message: Vec<String> = text
        .split("\n\n")
        .take_while(|p| !p.starts_with("Usage: ") && !p.starts_with("For more information"))
        .map(|p| p.lines().map(str::trim).collect::<Vec<_>>().join(" "))
        .collect();
    let message = message.join("; ").trim_start_matches("error: ").to_string();
    if usage.is_empty() {
        return json!({"error": "invalid", "message": message});
    }
    json!({"error": "invalid", "message": message, "details": {"usage": usage}})
}

fn help(cmd: &mut clap::Command) -> ExitCode {
    print_text(cmd.render_help().to_string().trim_end())
}

fn print(out: &Value) -> ExitCode {
    match serde_json::to_string_pretty(out) {
        Ok(text) => print_text(&text),
        Err(e) => fail(&Error::Store(format!("can't write JSON: {e}")).to_json()),
    }
}

/// A reader that went away, as with `byobot list effort | head`, ends it quietly.
fn print_text(text: &str) -> ExitCode {
    let mut stdout = std::io::stdout().lock();
    match writeln!(stdout, "{text}").and_then(|()| stdout.flush()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(e) => fail(&Error::Store(e.to_string()).to_json()),
    }
}

fn fail(error: &Value) -> ExitCode {
    let text = serde_json::to_string_pretty(error)
        .unwrap_or_else(|e| json!({"error": "store", "message": e.to_string()}).to_string());
    let _ = writeln!(std::io::stderr(), "{text}");
    ExitCode::FAILURE
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_and_group_is_in_one_section() {
        let root = parser();
        let listed: Vec<&str> = SECTIONS.iter().flat_map(|(_, names)| names.iter().copied()).collect();
        let mut names: Vec<&str> = root.get_subcommands().map(|c| c.get_name()).collect();
        names.sort_unstable();
        let mut sorted = listed.clone();
        sorted.sort_unstable();
        assert_eq!(names, sorted);
        for (group, about) in GROUPS {
            assert_eq!(root.find_subcommand(group).unwrap().get_about().unwrap().to_string(), about, "{group}");
        }
    }

    #[test]
    fn an_argument_lists_its_choices_and_says_how_to_give_json() {
        let root = parser();
        let help = |command: &str, arg: &str| {
            let c = root.find_subcommand(command).unwrap();
            c.get_arguments().find(|a| a.get_id() == arg).unwrap().get_help().unwrap().to_string()
        };
        assert!(help("list", "kind").contains(" One of: "), "{}", help("list", "kind"));
        assert!(!help("undo", "event_id").contains("One of"), "{}", help("undo", "event_id"));
        assert!(help("validate", "document").ends_with(" JSON, @path to read a file, or - to read stdin."));
    }

    #[test]
    fn a_json_argument_may_be_text_only_where_text_is_allowed() {
        assert_eq!(read_json("remove", true).unwrap(), json!("remove"));
        assert_eq!(read_json(r#"{"a": 1}"#, true).unwrap(), json!({"a": 1}));
        let e = read_json("remove", false).unwrap_err().to_string();
        assert!(e.starts_with("could not read JSON from the argument"), "{e}");
    }

    #[test]
    fn the_readme_and_docs_carry_the_help_tagline() {
        let tagline = ABOUT.strip_prefix("byobot: ").unwrap();
        for page in [include_str!("../../../README.md"), include_str!("../../../docs/src/introduction.md")] {
            assert!(page.lines().any(|line| line == tagline));
        }
        let description = format!("description = \"{tagline}\"");
        assert!(include_str!("../../../docs/book.toml").lines().any(|line| line == description));
    }

    #[test]
    fn the_docs_list_every_command_and_only_those() {
        fn leaves(command: &clap::Command, path: String, out: &mut Vec<String>) {
            if command.has_subcommands() {
                for sub in command.get_subcommands() {
                    leaves(sub, format!("{path} {}", sub.get_name()), out);
                }
            } else {
                out.push(path);
            }
        }
        let mut commands = Vec::new();
        leaves(&parser(), "byobot".into(), &mut commands);
        let docs = include_str!("../../../docs/src/commands.md");
        let mut listed: Vec<String> =
            docs.lines().filter_map(|line| line.strip_prefix("| `")?.split('`').next().map(String::from)).collect();
        commands.sort_unstable();
        listed.sort_unstable();
        assert_eq!(listed, commands, "docs/src/commands.md has one row per command");
    }

    #[test]
    fn the_parser_is_well_formed() {
        parser().debug_assert();
    }

    #[test]
    fn actors() {
        assert_eq!(
            parse_actor("agent:coach:some-model").unwrap(),
            json!({"kind": "agent", "id": "coach", "model": "some-model"})
        );
        assert_eq!(parse_actor("human:me").unwrap(), json!({"kind": "human", "id": "me"}));
        for bad in ["me", "human:", "robot:x", "human:me:model", ""] {
            assert!(parse_actor(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn removing_an_account_needs_its_name_typed_in_a_terminal() {
        let mut asked = vec![];
        assert!(confirm("alex", true, &mut "alex\n".as_bytes(), &mut asked).unwrap());
        assert!(String::from_utf8(asked).unwrap().contains("Type its username"));
        assert!(!confirm("alex", true, &mut "yes\n".as_bytes(), &mut vec![]).unwrap());
        let e = confirm("alex", false, &mut "alex\n".as_bytes(), &mut vec![]).unwrap_err();
        assert!(e.to_string().contains("terminal"), "{e}");
    }
}
