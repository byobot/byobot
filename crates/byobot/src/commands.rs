//! The core's commands and the program's own data commands, as one table: the CLI and MCP read them from here.

use std::path::Path;
use std::sync::OnceLock;

use byobot_core::error::Error;
use byobot_core::table::{self, Command, Type, command, param};

use crate::backup;
use crate::whoop::Whoop;

pub fn all() -> impl Iterator<Item = &'static Command> {
    table::commands().iter().chain(own())
}

/// The commands agents may call: MCP's tools and the HTTP API. Over a server, only those that don't act on its machine.
pub fn for_agents(remote: bool) -> impl Iterator<Item = &'static Command> {
    all().filter(move |c| c.agents && (c.remote || !remote))
}

pub fn named(name: &str) -> Option<&'static Command> {
    all().find(|c| c.name == name)
}

fn own() -> &'static [Command] {
    static OWN: OnceLock<Vec<Command>> = OnceLock::new();
    OWN.get_or_init(|| {
        vec![
            command(
                "import whoop",
                "Import recovery, sleep, strain and workouts from WHOOP.",
                vec![param("days", Type::Integer, "Import this many days back instead.").bounds(1, 3650)],
                |store, _, args| {
                    let dir = store.path().parent().ok_or_else(|| Error::Store("the store has no folder".into()))?;
                    let days = Some(args.number("days")).filter(|d| *d > 0);
                    Whoop::new(dir).import(store, days)
                },
            )
            .about(
                "The first import reads 90 days; later ones start a week before the latest record, so rescores are \
                 picked up, and importing again changes nothing. Every record is kept as WHOOP sent it. Needs \
                 `byobot connect whoop` once, in a terminal.",
            )
            .writes()
            .this_machine_only(),
            command(
                "import logbook",
                "Import another logbook's events from its export file.",
                vec![param("path", Type::Text, "The export file.").required().positional()],
                |store, _, args| backup::import(store, Path::new(args.text("path").unwrap_or_default())),
            )
            .about(
                "For a logbook kept apart from this one, such as on another server. Importing the same file again \
                 changes nothing. To make a store with nothing in it the one an export came from, use `byobot \
                 restore`.",
            )
            .writes()
            .this_machine_only(),
        ]
    })
}
