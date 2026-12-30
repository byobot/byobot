# Commands

Every command works the same from the command line and from your agent. Your agent can call a command over MCP or the HTTP API if it has a name in the last column. Run `byobot <command> --help` to see a command's arguments.

Every command takes `--profile NAME` to use a named profile and `--home DIR` to use another byobot home. `--actor` sets who is writing (such as `agent:coach`) and defaults to you.

## Start

| Command | What it does | For agents |
|---|---|---|
| `byobot init` | Create your logbook. Safe to run again. | — |
| `byobot status` | Show how much your logbook holds. | `status` |
| `byobot mcp` | Give an agent the commands over MCP on standard input and output. | — |
| `byobot connect whoop` | Sign in to WHOOP with your own WHOOP developer app. | — |
| `byobot import whoop` | Import recovery, sleep, strain and workouts from WHOOP. | `import_whoop`, not on a server |
| `byobot import activities` | Add your own exercises, with the muscles they work and how they're loaded. | `import_activities` |
| `byobot import logbook` | Import another logbook's export file. | `import_logbook`, not on a server |

## Your training

| Command | What it does | For agents |
|---|---|---|
| `byobot planning` | Show how byobot stores a plan and what the app shows of it. Your agent reads this before it writes one. | `planning` |
| `byobot log` | Add something: a plan, a session, a set, a measurement and more. | `log` |
| `byobot list` | List one kind of thing, newest first. | `list` |
| `byobot review` | Sum up your recent weeks of training, recovery and sleep. | `review` |
| `byobot progress` | Show how your lifts or your cardio moved over the last weeks or months. The app's Progress page shows the same. | `progress` |
| `byobot describe` | Show what tables there are and what each one holds. | `describe` |
| `byobot query` | Run one read-only SQL query. | `query` |
| `byobot plan now` | Show the plan you follow with this week and the next laid out: each day's sets, reps and weights. | `plan_now` |
| `byobot plan follow` | Follow a plan from a date on. | `plan_follow` |
| `byobot plan stop` | Follow no plan from a date on. The plan stays. | `plan_stop` |
| `byobot effort history` | Show the sets you did of an exercise the last few times and where. | `effort_history` |
| `byobot equipment list` | Show what a gym has and what it's missing. A gym with nothing listed has everything. | `equipment_list` |
| `byobot equipment change` | Say what a gym has or lacks. | `equipment_change` |
| `byobot swap list` | Show exercises that can stand in for one in the order the app ranks them. | `swap_list` |
| `byobot workout now` | Show the workout you're doing now and what changed in it since you started. | `workout_now` |
| `byobot workout swap` | Do another exercise in place of one in the workout you're doing now, a day to come or a plan. | `workout_swap` |
| `byobot workout change` | Change the targets, rounds, warmup or note of an exercise in the workout you're doing now, a day to come or a plan. | `workout_change` |
| `byobot workout move` | Move an exercise or a superset to another place in the workout you're doing now, a day to come or a plan. | `workout_move` |
| `byobot workout add` | Add an exercise, a set or a warmup drill to the workout you're doing now, a day to come or a plan. | `workout_add` |
| `byobot workout remove` | Take an exercise or a set you haven't done out of the workout you're doing now, a day to come or a plan. | `workout_remove` |
| `byobot workout keep` | Change your plan to do the workout you're doing now or a day to come the way it now stands. Weights stay out of the plan. | `workout_keep` |

## Fixing

| Command | What it does | For agents |
|---|---|---|
| `byobot edit` | Change something you or your agent wrote. | `edit` |
| `byobot remove` | Remove something you or your agent wrote. | `remove` |
| `byobot undo` | Undo a change. | `undo` |
| `byobot conflicts` | List things two devices or authors changed at once. | `conflicts` |
| `byobot resolve` | Settle a conflict. | `resolve` |
| `byobot correct` | Use your values over what a source imported. | `correct` |
| `byobot exclude` | Leave something a source imported out of everything you read. | `exclude` |
| `byobot same_as` | Say an imported workout is the same as another one. | `same_as` |
| `byobot versions` | Show every version of something with who wrote it. | `versions` |
| `byobot erase` | Destroy something's content for good. | — |

## Setup

| Command | What it does | For agents |
|---|---|---|
| `byobot export` | Write your whole logbook to a file. | — |
| `byobot restore` | Restore an export into a logbook with nothing in it. | — |
| `byobot backup` | Copy every profile's logbook. Safe while a server runs. | — |
| `byobot rebuild` | Recompute every table from the logbook. | — |
| `byobot schema` | Show byobot's data format, its SQL tables and the guide to them. | `schema` |
| `byobot validate` | Check something you would write without writing it. | `validate` |
| `byobot disconnect whoop` | End byobot's access at WHOOP. What was imported stays. | — |

## Server

| Command | What it does | For agents |
|---|---|---|
| `byobot host` | Serve each named profile as an account. | — |
| `byobot server name` | Name the server. The app uses the name where it says "your server". | — |
| `byobot server notice_key` | Make the key that reads people's email addresses and the lock that seals them. | — |
| `byobot server notice` | Email everyone on the server, such as about a break-in. | — |
| `byobot account invite` | Make a link that lets someone new join. | — |
| `byobot account cancel_invite` | End an invite nobody used. | — |
| `byobot account admin` | Make an account the admin, who can invite people from the app. | — |
| `byobot account list` | List every account. | — |
| `byobot account remove` | Delete an account and its logbook for good. The server must be stopped. | — |
| `byobot app list` | List the apps an account allowed. | — |
| `byobot app remove` | Remove an app's access. | — |
| `byobot sync refused` | List what a phone's server refused and why. Only a phone's logbook has any. | `sync_refused`, not on a server |

On a server agents also get `connect_whoop`. It gives you a link to connect your WHOOP.
