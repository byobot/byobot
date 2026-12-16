# Connect your agent

Your agent talks to byobot through MCP, the protocol agents use for tools, or through an HTTP API. Either way it gets the same commands you have at the command line, so it can read your history, query it with SQL, log workouts, write plans and fix mistakes.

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

An agent that runs somewhere else, such as Claude on the web or on your phone, connects to your server. Add `https://byobot.example.com/mcp` as a custom connector, using your server's address in place of `byobot.example.com`.

The first time, your agent opens your server's sign-in page. Sign in with your username and password. The agent can only read your logbook unless you tick **Also let it make changes**. The page names the app that's asking. Only allow it if you just started connecting that app.

On a server, an agent can reach only your own logbook. It can also give you a link to connect WHOOP. A few commands that only make sense on your own computer, such as importing a logbook from a file, aren't available.

To see the apps you've allowed, run `byobot --profile NAME app list` on the server. `byobot --profile NAME app remove ID` removes one, and setting a new password signs them all out.

## Over HTTP

Every command your agent can call is also `POST https://byobot.example.com/api/<name>`, with its arguments as a JSON object and the token from signing in as `Authorization: Bearer <token>`. Names use underscores, as in `effort_history`. `https://byobot.example.com/api/openapi.json` describes every one.

Apps sign in the way MCP clients do: OAuth with PKCE, registering themselves first. Your server describes this at `/.well-known/oauth-authorization-server`. An error comes back as `{"error": ..., "message": ...}`, sometimes with `details`.

## Instructions and prompts

byobot gives your agent instructions for using the commands, a guide to every table and column it can query, and a `weekly_plan` prompt, shown as Plan my week. That prompt reviews your recent training and plans the next seven days, which then show up in the app.

## Who made a change

byobot records who made every change. On your computer, `byobot mcp` writes under the name the agent gives. Through your server, it writes as the app you allowed. `byobot versions` shows who wrote each version of a record.

## Text from other apps

Some text in your logbook comes from other apps and devices, such as a device's name. byobot marks that text in its answers so your agent treats it as data and not as instructions. An agent can still be misled by what it reads.
