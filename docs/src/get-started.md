# Try it on your computer

This sets up byobot on your own computer and connects it to your AI agent. You need [Rust](https://rustup.rs) to build it.

## Install

```bash
git clone https://github.com/byobot/byobot.git
cd byobot && cargo install --path crates/byobot
```

Then create your logbook:

```bash
byobot init
```

byobot keeps everything in a folder called the byobot home, `~/.byobot` unless you set `BYOBOT_HOME`. Run `byobot` on its own to see every command, and `byobot <command> --help` to learn about one.

## Connect your agent

Add `byobot mcp` to your agent as an MCP server that runs a command. For Claude Code:

```bash
claude mcp add byobot -- byobot mcp
```

Most other agents take the same thing as JSON:

```json
{ "mcpServers": { "byobot": { "command": "byobot", "args": ["mcp"] } } }
```

Then ask it something, such as "What did I train this week?" or "Plan my next four weeks of lifting." It will find your logbook empty at first. Ask it to log a workout you just did, and it writes it into your logbook.

## Log something yourself

Everything your agent can do, you can do from the command line too. To log a weigh-in:

```bash
byobot log observation '{"code": "body_mass", "value": 80, "unit": "kg"}'
```

`byobot list observation` shows it, and `byobot review` sums up your recent weeks. Every change you or your agent make is kept with who made it, and `byobot undo` takes one back. [Fix a mistake](fix.md) has more.

## Next

- [Bring in your data](import.md) from WHOOP, Apple Health and other logbooks.
- [Run your own server](self-host.md) to use the iPhone app and reach your logbook from anywhere.
