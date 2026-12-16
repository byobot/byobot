# How byobot works

## The logbook

At the heart of byobot is your logbook: a list of changes that only ever grows. Logging a set, editing a plan, importing a night's sleep and undoing a mistake are each one event added to the end. Each event names who wrote it (you, an agent or a source such as WHOOP), the device it came from and when.

Each event writes one record, the thing it's about. These are the kinds of record:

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

Everything you read is worked out from the logbook: the tables your agent queries, `byobot review`, and the app's screens. Since nothing is ever overwritten, the history of any record is always there, and `byobot rebuild` can work everything out again from scratch.

## Order and time

Phone clocks drift, and people log on a plane. So byobot doesn't order changes by the clock alone. Each event carries a hybrid logical clock: the writer's clock in milliseconds, but never earlier than the latest event it has already seen. Every device then agrees on the order of changes, whatever their clocks say. The time you see on a workout is still the time you gave it, in its own time zone.

## Conflicts

Each change names the version it was made from. If two changes are made from the same version, as when your phone is offline while your agent edits the same plan, byobot keeps both and calls it a conflict. Reads show the newer one, flagged, until you pick. Nothing is lost silently.

## Sources

What a source sends is kept as it was sent, and your changes to it are overlays on top. When the source sends the same data again, nothing you changed is lost, and nothing is imported twice. When several sources record the same workout, byobot shows it once, taking each value from you first and then from the sources in the order you prefer.

## Phones and servers

A server keeps one logbook per account. Your phone keeps a full copy of yours and syncs it with the server over HTTPS: it sends what you logged and takes in what your agents and other devices added. You can log offline, and the phone catches up when it's back online.

The server checks every event it takes in, just as it would one you logged directly, and tells the phone about any it refuses. If the server is ever restored from an older backup, the phone notices and sends everything again, so nothing logged since is lost.

## One set of commands

Every command is defined once, in byobot's core. The command line, MCP and the HTTP API are three ways to reach the same commands, so they always agree. Command line flags use hyphens, as in `--weeks`, and MCP and the API use underscores, as in `effort_history`.

## Homes, profiles and accounts

A byobot home is a folder: `~/.byobot`, or wherever `BYOBOT_HOME` or `--home` points. It holds a default profile and any number of named profiles, each with its own logbook, chosen with `--profile`. On a server, each named profile is one person's account.

## The contract

The format of every event, record and sync message is written down as JSON Schema in [`schema/`](https://github.com/byobot/byobot/tree/main/schema), with test cases every implementation must pass. The program, the server and the app all follow it, and so can anything else that wants to read or write a byobot logbook.
