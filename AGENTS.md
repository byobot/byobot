# AGENTS.md

## Commands

```bash
cd python && uv sync --extra test        # builds the Rust core too; CI installs from uv.lock; run `uv lock` after changing dependencies
uv run python -m pytest                  # from python/
uv run python -m pytest tests/test_core_store.py -k NAME
cargo xtask gen                          # after any change to schema/v1, library/ or brand/mascot.json; --check verifies
cd apps/ios/ByobotKit && swift test      # macOS only
cargo test                               # from the repo root: the Rust core in crates/
cd spec && quint run sync.qnt --main=protocol --invariant=rules --backend=rust   # the sync model; npm i -g @informalsystems/quint
```

CI runs all of these. A change is done when they pass.

## Rules

- The core is the Rust crate `crates/byobot-core`. `python/tests/oracle` is the Python core it replaced, kept so `tests/rust` checks one against the other: a change to how the core behaves lands in both.
- `schema/v1` is the source of truth. A schema change ships with fixtures in `schema/fixtures/v1`, regenerated Swift, and Python and Swift tests.
- Never edit generated files by hand: `apps/ios/ByobotKit/Sources/ByobotKit/Generated/`, `apps/ios/Byobot/Generated/` and `apps/ios/Byobot/Assets.xcassets`.
- The `events` table, the byobot logbook, is append-only; erase only blanks payloads.
- Never bump `STORE_VERSION` for a derivation change; raise `RULES`.
- Library activities follow `library/README.md`.
- `spec/sync.qnt` models protocol 2, where the phone and hub sync as replicas. Its code follows the model: change the model first, and its rules must hold and still catch every bug planted in `spec/bugs.qnt`.
- Every version is 1 and no store has been kept yet, so a change edits version 1 in place, with no migration code. Ask first before raising `SCHEMA_VERSION`, `STORE_VERSION` or the sync protocol's version.
- One logical change per commit, messages as Conventional Commits (see `CONTRIBUTING.md`). Minimal comments.
- A pull request body stays short, in three parts. **Before:** what was wrong or missing. **After:** what changes. **How:** the approach, and how you tested.
- Merging, force-pushing and releases are for maintainers.

## Versions

Each marker guards one boundary. Most changes move none of them.

| Marker | Where | Guards | Moves when |
|---|---|---|---|
| `SCHEMA_VERSION` | `contract.rs`, each event's `schema_version` | the event envelope | the envelope changes; events of a later one are kept and relayed, never applied |
| kind versions | `schema/v1/registry.json`, each event's `kind_version` | one kind's payload | that kind's payload changes; an app can't change a record written at a version it doesn't know |
| `RULES` | `reducers.rs` | how records are derived | derivation changes; derived tables rebuild on open |
| `STORE_VERSION` | `store.rs` | the SQLite file | its tables change in a way a rebuild cannot fix; a store from a newer byobot is refused |
| `PROTOCOL` | `serve.py` | the hub's HTTP API | an endpoint changes incompatibly |
| `EXPORT_VERSION` | `store.rs` | the export file | the export file changes |
| `v` | `link.py` | the `byobot://pair` link | the link changes |
| `capabilities` | hub hello and pair | optional features | a feature is added without a version bump |

## Privacy

This repo is public and handles health data. Use only example data: device `Example iPhone`, hostname `example-laptop`, addresses in `192.0.2.0/24`, location id `example_gym`. No real names, emails, devices, hostnames, IPs, places or health data in code, tests, commits, commit metadata, branch names or PRs. Commit with a noreply email.
