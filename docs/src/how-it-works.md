# How byobot works

## The logbook

Your logbook is a list of changes. byobot only ever adds to the end of it. Logging a set, editing a plan, importing a night's sleep and undoing a mistake each add one event. An event says who wrote it (you, an agent or a source such as WHOOP). It also says which device it came from and when.

Each event changes one record: the thing it's about. Records come in these kinds:

| Kind | What it is |
|---|---|
| `activity` | An exercise with the muscles it works and how it's loaded. byobot ships a library of them. |
| `location` | A place you train (such as a gym) and the equipment it has. |
| `setting` | One of your preferences, such as your home time zone. |
| `plan` | A training plan: the workouts of a week and the days they fall on. |
| `planned_session` | One day's planned workout: its blocks of exercises and their targets. A day of your plan gets one when you start, move, skip or change it. |
| `session` | A workout you did. |
| `effort` | One set or one stretch of cardio, within a session or on its own. |
| `observation` | A measurement, such as a weigh-in or a night's resting heart rate. |
| `source_record` | Something a source imported, kept exactly as the source sent it. |
| `overlay` | Your fix on top of something a source imported: a correction, an exclusion or a note that two workouts are the same. |

Everything you read comes from the logbook: the tables your agent queries, `byobot review` and the app's screens. Every record keeps its full history because nothing is overwritten. `byobot rebuild` can recompute everything from the start.

## The order of changes

Phone clocks drift and people log on planes. byobot can't order changes by the clock alone. Each event carries a hybrid logical clock. It's the writer's clock in milliseconds but never earlier than the newest event that writer has seen. It never follows another clock more than a week ahead of its own. That way every device puts changes in the same order even when their clocks disagree. A workout still shows the time you gave it in its own time zone.

## Conflicts

Each change names the version it started from. Two changes can start from the same version. Say your phone is offline while you rename a gym and your agent renames it too. byobot then keeps both and marks a conflict. Reads show the newer change with a flag on it until you choose one. Neither change is thrown away.

A planned workout has many parts. When two changes touch different parts your server combines them. You can write a note on your squats while your agent lowers their weight and both stay. You choose only when both changed the same part. A gym's equipment combines the same way.

## Your plan

A plan is what you do in a week. It holds the workouts, the days they fall on and the sets and reps. You follow it week after week until you follow another one or stop. You can keep as many plans as you like and follow one at a time.

You can move, skip or change one day without changing the plan. The next week goes back to it. When you change the plan itself every day you haven't started changes with it. What you've done stays as you did it.

A plan holds no weights. byobot works out each weight from the last time you did the exercise at that gym:

- If every set felt easier than planned, or you got all the reps and none felt harder than planned, the weight goes up a step. That's 5 lb or 2.5 kg.
- If only some sets felt easier, those get one more rep at the same weight.
- If you fell short of the reps on the first set two times running, the weight drops by a tenth.
- Otherwise it stays the same.

At a new gym free weights start from what you last lifted anywhere. Machines and cables start blank because the same number can feel different on another machine. You or your agent can set a weight for a day and byobot leaves it alone. A plan can also be set to repeat your weights instead of raising them.

## Sources

byobot keeps what a source sends exactly as sent. It stores your changes to it as overlays on top. Your changes stay when the source sends the same data again. Nothing is imported twice. byobot shows a workout once even when several sources have it. Each value comes from your own change if you made one. Otherwise it comes from the sources in the order you prefer.

## Sync

A server keeps one logbook per account. Your phone keeps a full copy of yours and syncs with the server over HTTPS. It sends what you logged and receives what your agents and other devices added. You can log offline. The phone catches up when it's back online.

The server checks every event it receives the same way it checks one logged on the server. It tells the phone about any it refuses. If the server is restored from an older backup, the phone notices and sends everything again. Nothing logged since then is lost.

## Command line, MCP and API

Every command is defined once in byobot's core. The command line, MCP and the HTTP API all call those same commands. They behave the same everywhere. Command line flags use hyphens as in `--weeks`. MCP and the API use underscores as in `effort_history`.

## Homes, profiles and accounts

A byobot home is a folder. It's `~/.byobot` unless `BYOBOT_HOME` or `--home` points somewhere else. It holds a default profile and any number of named profiles. Each has its own logbook. You choose one with `--profile`. On a server each named profile is one person's account.

## The data format

The format of every event, record and sync message is written as JSON Schema in [`schema/`](https://github.com/byobot/byobot/tree/main/schema). It comes with test cases that every implementation must pass. The program, the server and the app all follow it. Any other tool can too.
