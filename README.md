<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/assets/byobot_banner_dark.svg">
  <img src="docs/assets/byobot_banner_light.svg" alt="byobot" width="100%">
</picture>

**The AI-native operating system for your health.**

byobot brings together your workouts, sleep and body measurements from the devices you already use. Give any AI agent access, and it can coach you and plan your training from everything you've done. Change your watch, your scale or your AI, and your history comes with you. You own your data, so you can see, export, move or delete it anytime.

The byobot iPhone app is an opinionated workout tracker built around your data. Workouts your AI plans appear in the app automatically, along with its coaching notes, and every set you log flows straight back.

Pre-alpha: not yet on PyPI or the App Store.

## Quickstart

Needs Python 3.10 or newer and [Rust](https://rustup.rs).

```bash
git clone https://github.com/byobot/byobot.git
pip install ./byobot/python

byobot init    # creates ~/.byobot/byobot.db
byobot log effort '{"activity_id": "barbell_back_squat", "metrics": {"reps": {"value": 5}, "load": {"value": 100, "unit": "kg"}}}'
byobot query "SELECT activity_id, reps, load_kg FROM strength_sets"
```

`byobot` lists every command as help text. Most commands then print JSON; `serve`, `mcp` and `remote serve` stay running.

## Connect an agent

```bash
claude mcp add byobot -- byobot mcp
```

Other MCP clients: `{"mcpServers": {"byobot": {"command": "byobot", "args": ["mcp"]}}}`

To have it plan your week, run its `weekly_plan` prompt (`/mcp__byobot__weekly_plan` in Claude Code).

## More than one person on a computer

Each person uses their own profile, with its own store, WHOOP sign-in, phone pairing and agent:

```bash
byobot --profile alex init
byobot --profile alex serve
claude mcp add byobot-alex -- byobot --profile alex mcp
```

Or set `BYOBOT_PROFILE=alex`. Without a profile, byobot uses the default one.

## Use it from an assistant on your phone

`byobot remote serve` serves the same tools over the internet, with sign-in, to assistants that take a remote MCP server (such as custom connectors in Claude). It listens on this computer only, so give it an https address with a tunnel, for example [Tailscale Funnel](https://tailscale.com/kb/1223/funnel). The computer must be awake.

```bash
tailscale funnel --bg 8780    # shows your address, such as https://example-laptop.example.ts.net
byobot remote serve --url https://example-laptop.example.ts.net
```

Add `https://example-laptop.example.ts.net/mcp` as a custom connector, and enter the code `byobot remote serve` shows when it asks. Approval lets the assistant read; tick Also let it make changes to let it write. An assistant approved before this change keeps read and write until you remove it with `byobot device remove` and approve it again. Each profile gets its own port and address: the next one is 8781, behind `tailscale funnel --bg --https=8443 8781`. `byobot device list` shows every connected assistant, and `byobot device remove` disconnects one.

For an assistant that calls an API instead, run `byobot remote key NAME` and point it at `https://example-laptop.example.ts.net/api/v1/openapi.json`.

## Pair the iPhone app

Run `byobot serve` (port 8765 by default) and scan the QR code it shows with the iPhone's Camera app, or enter the address, port and code by hand and check the fingerprint matches. To build the app, see [`apps/ios`](apps/ios).

The app and byobot work together when they share a release line (app 0.1 with byobot 0.1.x), which speaks sync protocol 1 and schema version 1; `byobot status` shows the version and schema version.

## Import from WHOOP

byobot talks to WHOOP's API directly, through your own app. Create one at [developer.whoop.com](https://developer.whoop.com) with the scopes `read:recovery`, `read:cycles`, `read:sleep` and `read:workout`, and the redirect URL `http://localhost:8766/whoop/callback`. Then:

```bash
byobot connect whoop    # once; asks for the app's client id and secret
byobot import whoop     # first run goes back 90 days, then picks up where it left off
```

## More

- [`schema/`](schema): the data contract
- [`library/`](library): the exercises byobot ships
- [`CONTRIBUTING.md`](CONTRIBUTING.md), [`AGENTS.md`](AGENTS.md), [`PRIVACY.md`](PRIVACY.md), [`SECURITY.md`](SECURITY.md), [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md)

## License

[Apache-2.0](LICENSE)
