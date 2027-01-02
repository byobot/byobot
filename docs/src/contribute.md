# Contribute

Issues and pull requests are welcome. [`CONTRIBUTING.md`](https://github.com/byobot/byobot/blob/main/CONTRIBUTING.md) says how to send one. [`AGENTS.md`](https://github.com/byobot/byobot/blob/main/AGENTS.md) has the commands to run and the rules every change follows for people and coding agents. Report security problems privately as [`SECURITY.md`](https://github.com/byobot/byobot/blob/main/SECURITY.md) describes.

## Add to the library

byobot ships a library of exercises and gym equipment. If something you train with is missing, you can add it for everyone. You don't need to write any code. [The library's README](https://github.com/byobot/byobot/tree/main/library) has the steps.

## Code layout

byobot is written in Rust. The iPhone app is in Swift.

| Folder | What's in it |
|---|---|
| `crates/byobot-core` | The core: the logbook, its rules, every command and sync. Everything else calls into it. |
| `crates/byobot` | The `byobot` program: the command line, MCP, the server and the WHOOP import. |
| `crates/byobot-ffi` | The core for the iPhone app. |
| `crates/byobot-model` | A plain reference logbook the core's tests check it against. |
| `apps/ios` | The iPhone app. It's a thin layer over the core. |
| `schema` | The data format as JSON Schema with test cases. |
| `library` | The exercises and gym equipment byobot ships. |
| `spec` | Models of sync and of who reaches what on a server. [Quint](https://quint-lang.org) checks them. |
| `deploy` | The files for running a server. |
| `docs` | This site. |
| `xtask` | Developer commands that run as `cargo xtask`. |

## Build and test

```bash
cargo test
```

To work on these docs, install [mdBook](https://rust-lang.github.io/mdBook/) and run `mdbook serve docs`. To build the app, see [`apps/ios`](https://github.com/byobot/byobot/tree/main/apps/ios).
