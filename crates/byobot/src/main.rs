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

fn main() -> std::process::ExitCode {
    // stderr only, never what a command was given or answered
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_env("BYOBOT_LOG").unwrap_or_else(|_| "warn".into()))
        .init();
    cli::main()
}
