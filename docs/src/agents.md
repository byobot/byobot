# Connect your agent

Your agent talks to byobot through MCP (the protocol agents use for tools) or through an HTTP API. Either way it gets the same commands you have at the command line. It can read your history, query it with SQL, log workouts, write plans and fix mistakes.

## On your computer

An agent on the same computer starts `byobot mcp` and talks to it over standard input and output. For Claude Code:

```bash
claude mcp add byobot -- byobot mcp
```

Other agents take the same thing as JSON:

```json
{ "mcpServers": { "byobot": { "command": "byobot", "args": ["mcp"] } } }
```

Add `"--profile", "NAME"` to the arguments to use a profile other than the default one.

## Through your server

An agent that runs somewhere else (such as Claude on the web or on your phone) connects to your server. Add `https://byobot.example.com/mcp` as a custom connector with your server's address in place of `byobot.example.com`.

Your agent opens your server's sign-in page the first time. Sign in with your username and sign-in key. The agent can only read your logbook unless you tick **Also let it make changes**. The page names the app that's asking and says where you'll go back to. Only allow it if you just started connecting that app.

On a server an agent can reach only your own logbook. It can also give you a link to connect WHOOP. A few commands that only make sense on your own computer aren't available there. Importing a logbook from a file is one.

**Phones and apps** in the iPhone app's Settings lists the apps you've allowed and removes any of them. On the server `byobot --profile NAME app list` and `byobot --profile NAME app remove ID` do the same. **Lock everyone out and start fresh** in the app's Settings signs them all out.

## Over HTTP

Every command your agent can call is also `POST https://byobot.example.com/api/<name>`. Send its arguments as a JSON object and the token from signing in as `Authorization: Bearer <token>`. Names use underscores as in `effort_history`. `https://byobot.example.com/api/openapi.json` describes every one.

Apps sign in the way MCP clients do. They register themselves first and then use OAuth with PKCE. Your server describes this at `/.well-known/oauth-authorization-server`. An error comes back as `{"error": ..., "message": ...}` and sometimes includes `details`.

## Instructions and prompts

byobot gives your agent instructions for using the commands and a guide to every table and column it can query. `byobot planning` tells it how byobot stores a plan, what the app shows of it and how to use byobot well. For example it should show you a plan before it saves one. You follow [your plan](how-it-works.md#your-plan) week after week and byobot works out the weights. Your agent can set a weight for any day. How to train you is up to your agent and you. byobot also gives a `weekly_plan` prompt that your agent lists as Plan my week. That prompt asks it to plan your week. The plan then shows up in the app every week.

Your agent can keep what it learns about you in the plan's notes, such as your days, your equipment and any injury. A new chat can read them there. Ask your agent to show you what it wrote.

## During a workout

You can ask your agent to change the workout you're doing. It sees the workout with `workout now`. It swaps an exercise with `workout swap` and moves one with `workout move`. It changes the numbers with `workout change`: reps, load, sets, a pace, a heart rate range or how many intervals. That also makes a part of your cardio its warmup or cooldown. The same command writes a note on an exercise such as how to do it. The note also goes in your plan. It adds an exercise, a set or a warmup drill with `workout add` and takes out one you haven't done with `workout remove`. When the changes should last, `workout keep` puts them in your plan. The app asks the same when you finish. Sets you already did stay as you did them. While the workout is open the app picks up the change within a few seconds. Swaps and moves you make in the app show up in `workout now` the same way.

The same commands change one day you haven't started when they're given its `planned_session`. Given a `plan` and a `workout` they change it for every week. `plan now` shows the plan you follow and the days it lays out.

## Who made a change

byobot records who made every change. On your computer `byobot mcp` writes under the name the agent gives. Through your server it writes as the app you allowed. `byobot versions` shows who wrote each version of a record.

## Text from other apps

Some text in your logbook comes from other apps and devices. A device's name is one example. byobot marks that text in its answers so your agent treats it as data and not as instructions. An agent can still be misled by what it reads.
