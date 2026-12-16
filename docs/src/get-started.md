# Try it on your computer

This page installs byobot on your computer and connects your agent to it. You need [Rust](https://rustup.rs) to build it.

## Install

```bash
git clone https://github.com/byobot/byobot.git
cd byobot && cargo install --path crates/byobot
```

Then create your logbook:

```bash
byobot init
```

byobot keeps everything in one folder, the byobot home. It's `~/.byobot` unless you set `BYOBOT_HOME`. Run `byobot` alone to list the commands, and `byobot <command> --help` for details on one.

## Connect your agent

Add `byobot mcp` to your agent as an MCP server that runs a command. For Claude Code:

```bash
claude mcp add byobot -- byobot mcp
```

Most other agents take the same thing as JSON:

```json
{ "mcpServers": { "byobot": { "command": "byobot", "args": ["mcp"] } } }
```

Then ask it something, such as "What did I train this week?" or "Plan my next four weeks of lifting." Your logbook starts empty, so try asking it to log a workout you just did.

## Log something yourself

You can run every command your agent can. To log a weigh-in:

```bash
byobot log observation '{"code": "body_mass", "value": 80, "unit": "kg"}'
```

`byobot list observation` shows it, and `byobot review` sums up your last few weeks. byobot notes who made each change, yours or your agent's, and `byobot undo` reverses one. See [Fix a mistake](fix.md).

## Next

- [Bring in your data](import.md) from WHOOP, Apple Health and other logbooks.
- [Run your own server](self-host.md) to use the iPhone app and reach your logbook from anywhere.
