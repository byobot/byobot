//! byobot: the command line and MCP over the byobot core.

#![forbid(unsafe_code)]

mod backup;
mod cli;
mod commands;
mod credentials;
mod home;
mod host;
mod mascot;
mod mcp;
mod owner;
mod urlencoded;
mod whoop;

use std::io::IsTerminal;

fn main() -> std::process::ExitCode {
    // stderr only, never what a command was given or answered: rmcp's debug lines hold whole messages
    let mut filter = tracing_subscriber::EnvFilter::try_from_env("BYOBOT_LOG").unwrap_or_else(|_| "warn".into());
    if let Ok(directive) = "rmcp=warn".parse() {
        filter = filter.add_directive(directive);
    }
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal())
        .with_env_filter(filter)
        .init();
    cli::main()
}
