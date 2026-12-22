# AGENTS.md

## Commands

```bash
cargo xtask gen                          # after any change to schema/v1, library/ or brand/mascot.json; --check verifies
cargo xtask traces                       # after any change to spec/sync.qnt: walks the core's tests replay; --check verifies
cargo xtask ios                          # macOS: builds the core for the app; before swift test or Xcode
cd apps/ios/ByobotKit && swift test      # macOS only
cargo test                               # from the repo root
cargo xtask rules origin/main            # personal information, commits, wording and names since main; plain comments against the baseline
cd spec && quint run sync.qnt --main=protocol --invariant=rules --backend=rust   # the sync model; bun add -g @informalsystems/quint@0.35.0
cd spec && quint run access.qnt --main=server --invariant=rules --backend=rust   # the access model
cd spec && quint verify sync.qnt --main=small --backend=tlc --invariant=rules   # every state of the sync model, about 17 min
```

CI runs all of these, the macOS ones on main after a merge. A change is done when they pass and its pull request shows the proof.

## Rules

- The core is the Rust crate `crates/byobot-core`; `crates/byobot-model` is the plain model its tests check it against.
- `crates/byobot` is the program: the CLI (flags hyphenated) and MCP (names with underscores) over the core's command table.
- Every data command is one entry in the core's command table (`crates/byobot-core/src/table.rs`), with every check and write rule in the core. The program and the FFI import the core only as `cargo xtask rules` allows.
- A command reaches `byobot host` only when marked `on_server`, and only if it touches nothing outside its own account's store. Anything the host serves, a route or a served command, ships with an attacker-side test in `crates/byobot/tests/host.rs`: another account, a read-only app, hostile arguments, size and time limits, and many requests at once. `SERVED` and `hostile` there list every served command.
- A change to how the app is used updates `apps/ios/ByobotUITests`, which the iPhone workflow runs on a simulator against a real `byobot host` after the change merges. Whoever merges it watches that run and fixes what it catches. To chase a flaky simulator test, start one iPhone run by hand with 3 or 5 copies, not several runs.
- `schema/v1` is the source of truth. A schema change ships with fixtures in `schema/fixtures/v1`, regenerated Swift, and Rust and Swift tests.
- Never edit generated files by hand: the paths `.gitattributes` marks `linguist-generated`.
- The `events` table, the byobot logbook, is append-only; erase only blanks payloads.
- Never bump `STORE_VERSION` for a derivation change; raise `RULES`.
- Library activities follow `library/README.md`.
- A change people or agents would notice updates the docs in `docs/src`, an mdBook. `docs/src/commands.md` has one row per CLI command, and a test fails when it doesn't.
- `spec/sync.qnt` models sync, where the phone and the server are replicas of one store, and `spec/access.qnt` who reaches which store on a server. Code follows its model: change the model first, and its rules must hold and still catch every bug planted in `spec/bugs.qnt`.
- Stores are kept now, so versions are frozen. A change to the event envelope, a kind's payload, the sync messages or the store's kept tables raises the version that guards it, and `cargo xtask rules` fails one that doesn't. Ask first before raising any of them. A raise ships with the code that still reads what came before.
- One logical change per commit, messages as Conventional Commits (see `CONTRIBUTING.md`). Minimal comments: `cargo xtask rules` fails when a Rust or Swift file gains a plain `//` or `/* */` comment. Move the guidance into a name, a type, a test, or a check message.
- A pull request body follows its template, short: **Before**, **After**, **How** and **Proof**. Proof shows the change doing what After says, as a person or agent would see it: a CLI or MCP transcript, or simulator screenshots for the app. Passing tests aren't proof.
- Every correction becomes a check that fails on the mistake, not a line here: a rule in `xtask/src/rules.rs` or a test beside the code it's about, with a test that plants the mistake.
- Every pull request from a branch here gets a fresh review from a Claude that didn't write it, following `.github/review.md` as it is on main. Open it as a draft until its Proof is in: the review waits until it's marked ready. A pull request from a fork or Dependabot gets none, so a maintainer reviews it by hand.
- Before merging a change to what agents see (the command table, MCP, views, the guide), run the Agent workflow by hand, where a real agent answers the eval questions through `byobot mcp`, and read its misses.
- Merging, force-pushing and releases are for maintainers.

## Versions

Each marker guards one boundary. Most changes move none of them.

| Marker | Where | Guards | Moves when |
|---|---|---|---|
| `SCHEMA_VERSION` | `contract.rs`, each event's `schema_version` | the event envelope | the envelope changes; events of a later one are kept and relayed, never applied |
| kind versions | `schema/v1/registry.json`, each event's `kind_version` | one kind's payload | that kind's payload changes; an app can't change a record written at a version it doesn't know |
| `RULES` | `reducers.rs` | how records are derived | derivation changes; derived tables rebuild on open |
| `STORE_VERSION` | `store.rs` | the SQLite file | its tables change in a way a rebuild cannot fix; a store from a newer byobot is refused |
| `EXPORT_VERSION` | `store.rs` | the export file | the export file changes |
| `sync::VERSION` | `sync/mod.rs`, each request's and answer's `sync` | the sync messages | a request or answer changes; a message of another version is refused |

## Privacy

This repo is public and handles health data. Use only example data: device `Example iPhone`, hostname `example-laptop`, addresses in `192.0.2.0/24`, location id `example_gym`. No real names, emails, devices, hostnames, IPs, places or health data in code, tests, commits, commit metadata, branch names or PRs. Commit with a noreply email. `cargo xtask rules` catches the patterns it can; the rest is on you.
