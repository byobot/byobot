# How byobot works

## The logbook

Your logbook is a list of changes. byobot only ever adds to the end of it. Logging a set, editing a plan, importing a night's sleep and undoing a mistake each add one event. An event says who wrote it (you, an agent, or a source such as WHOOP), which device it came from, and when.

Each event changes one record, the thing it's about. Records come in these kinds:

| Kind | What it is |
|---|---|
| `activity` | An exercise, with the muscles it works and how it's loaded. byobot ships a library of them. |
| `location` | A place you train, such as a gym, and the equipment it has. |
| `setting` | One of your preferences, such as your home time zone. |
| `plan` | A training plan over a span of dates. |
| `planned_session` | One day's planned workout: its blocks of exercises and their targets. |
| `session` | A workout you did. |
| `effort` | One set, or one stretch of cardio, within a session or on its own. |
| `observation` | A measurement, such as a weigh-in or a night's resting heart rate. |
| `source_record` | Something a source imported, kept exactly as the source sent it. |
| `overlay` | Your fix on top of something a source imported: a correction, an exclusion, or a note that two workouts are the same. |

Everything you read comes from the logbook: the tables your agent queries, `byobot review`, and the app's screens. Because nothing is overwritten, every record keeps its full history, and `byobot rebuild` can recompute everything from the start.

## The order of changes

Phone clocks drift, and people log on planes, so byobot can't order changes by the clock alone. Each event carries a hybrid logical clock: the writer's clock in milliseconds, but never earlier than the newest event that writer has seen. That way every device puts changes in the same order even when their clocks disagree. A workout still shows the time you gave it, in its own time zone.

## Conflicts

Each change names the version it started from. If two changes start from the same version, say your phone is offline while your agent edits the same plan, byobot keeps both and marks a conflict. Until you choose one, reads show the newer change with a flag on it. Neither change is thrown away.

## Sources

byobot keeps what a source sends exactly as sent, and stores your changes to it as overlays on top. If the source sends the same data again, your changes stay and nothing is imported twice. If several sources have the same workout, byobot shows it once. Each value comes from your own change if you made one, and otherwise from the sources in the order you prefer.

## Sync

A server keeps one logbook per account. Your phone keeps a full copy of yours and syncs with the server over HTTPS. It sends what you logged and receives what your agents and other devices added. You can log offline, and the phone catches up when it's back online.

The server checks every event it receives the same way it checks one logged on the server, and tells the phone about any it refuses. If the server is restored from an older backup, the phone notices and sends everything again, so nothing logged since then is lost.

## Command line, MCP and API

Every command is defined once, in byobot's core. The command line, MCP and the HTTP API all call those same commands, so they behave the same. Command line flags use hyphens, as in `--weeks`, and MCP and the API use underscores, as in `effort_history`.

## Homes, profiles and accounts

A byobot home is a folder: `~/.byobot`, or wherever `BYOBOT_HOME` or `--home` points. It holds a default profile and any number of named profiles, each with its own logbook, chosen with `--profile`. On a server, each named profile is one person's account.

## The data format

The format of every event, record and sync message is written as JSON Schema in [`schema/`](https://github.com/byobot/byobot/tree/main/schema), with test cases that every implementation must pass. The program, the server and the app all follow it, and any other tool can too.
