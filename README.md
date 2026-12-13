<picture>
  <source media="(prefers-color-scheme: dark)" srcset="brand/byobot_banner_dark.svg">
  <img src="brand/byobot_banner_light.svg" alt="byobot" width="100%">
</picture>

**The AI-native operating system for your health.**

byobot brings together your workouts, sleep and body measurements from the devices you already use. Give any AI agent access, and it can coach you and plan your training from everything you've done. Change your watch, your scale or your AI, and your history comes with you. You own your data, so you can see, export, move or delete it anytime.

The byobot iPhone app is an opinionated workout tracker built around your data. Workouts your AI plans appear in the app automatically, along with its coaching notes, and every set you log flows straight back.

Pre-alpha: nothing is released yet, and the app isn't on the App Store yet.

## Try it

With Rust installed ([rustup.rs](https://rustup.rs)):

```bash
git clone https://github.com/byobot/byobot.git
cd byobot && cargo install --path crates/byobot
byobot init
```

Then give your agent the `byobot mcp` command as a stdio MCP server; for Claude Code, `claude mcp add byobot -- byobot mcp`. `byobot` alone lists every command.

To bring in WHOOP data, create your own app in [WHOOP's developer dashboard](https://developer.whoop.com/docs/developing/getting-started) with the redirect URL `http://localhost:8766/whoop/callback` and the recovery, cycles, sleep and workout scopes, then run `byobot connect whoop` and `byobot import whoop`.

## Run a server

`byobot host` serves each named profile in a byobot home as an account, so phones can sync and assistants can connect from anywhere. It listens on `127.0.0.1:8765`; put HTTPS in front of it, such as [Caddy](https://caddyserver.com) or [Tailscale](https://tailscale.com/kb/1242/tailscale-serve), and tell it where people reach it:

```bash
byobot host --url https://byobot.example.com
byobot --profile guest account invite
```

The invite is a link that lets that person set their password, as `byobot --profile guest account password` does at the server; a new password signs out every app the account approved. An assistant connects to `https://byobot.example.com/mcp` and signs in to an account, which approves it to read, or to make changes too. `byobot --profile guest app list` shows the apps an account approved.

[`docs/self-host.md`](docs/self-host.md) sets one up on a Linux server, with WHOOP imports and hourly encrypted backups.

The default profile isn't served. To bring its logbook into an account before anyone uses it, run `byobot export byobot-export.jsonl`, then `byobot --profile guest restore byobot-export.jsonl`.

`cargo test` runs the tests. To build the app, see [`apps/ios`](apps/ios).

## More

- [`schema/`](schema): the data contract
- [`library/`](library): the exercises byobot ships
- [`CONTRIBUTING.md`](CONTRIBUTING.md), [`AGENTS.md`](AGENTS.md), [`PRIVACY.md`](PRIVACY.md), [`SECURITY.md`](SECURITY.md), [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md)

## License

[Apache-2.0](LICENSE)
