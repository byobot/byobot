# Connect your agent

Your agent reaches byobot through MCP, the protocol AI agents use for tools, or through a plain HTTP API. Either way it gets the same commands you have at the command line: it can read your history, run SQL over it, log workouts, write plans and fix mistakes.

## On your computer

An agent on the same computer runs `byobot mcp` and talks to it over standard input and output. For Claude Code:

```bash
claude mcp add byobot -- byobot mcp
```

Other agents take the same thing as JSON:

```json
{ "mcpServers": { "byobot": { "command": "byobot", "args": ["mcp"] } } }
```

Add `"--profile", "NAME"` to the arguments to use a profile other than the default one.

## From anywhere, through your server

An agent that runs elsewhere, such as Claude on the web or on your phone, connects to your server. Add `https://byobot.example.com/mcp` as a custom connector, with your server's address in place of `byobot.example.com`.

The first time, your agent sends you to your server's sign-in page. Sign in with your username and password. The agent can only read your logbook unless you tick **Also let it make changes**. The page names the app asking, and you should only allow it if you started connecting it just now.

On a server, an agent reaches only your own logbook. It can also give you a link to connect your WHOOP. A few commands that only make sense on your own computer, such as importing a logbook from a file, are left out.

To see the apps you've allowed, run `byobot --profile NAME app list` on the server. `byobot --profile NAME app remove ID` takes one back, and setting a new password signs them all out.

## Over HTTP

Every command your agent can call is also `POST https://byobot.example.com/api/<name>`, with its arguments as a JSON object and the token from signing in as `Authorization: Bearer <token>`. Names use underscores, as in `effort_history`. `https://byobot.example.com/api/openapi.json` describes every one.

Apps sign in the way MCP clients do: OAuth with PKCE, registering themselves first. Your server describes this at `/.well-known/oauth-authorization-server`. An error comes back as `{"error": ..., "message": ...}`, sometimes with `details`.

## What your agent sees

Along with the commands, byobot gives your agent instructions on how to use them, a guide to every table and column it can query, and a `weekly_plan` prompt, shown as Plan my week, that reviews your recent training and plans the next seven days for the app to pick up.

Every change is kept with who made it. On your computer, `byobot mcp` writes as the agent, by the name it gives. Through your server, it writes as the app you allowed. `byobot versions` shows who wrote each version of anything.

Some text in your logbook comes from other apps and devices, such as a device's name. byobot marks it in its answers so your agent treats it as data, not as instructions, but an agent can still be misled by what it reads.
