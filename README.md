<picture>
  <source media="(prefers-color-scheme: dark)" srcset="brand/byobot_banner_dark.svg">
  <img src="brand/byobot_banner_light.svg" alt="byobot" width="100%">
</picture>

**The AI-native operating system for your health.**

an open source personal health operating system. you own your data. bring any agent. (plus an opinionated workout app)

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

## Docs

[The docs](docs/src/introduction.md) cover running your own server, the iPhone app, connecting your agent, bringing in your data and every command. To read them as a site, install [mdBook](https://rust-lang.github.io/mdBook/) and run `mdbook serve docs`.

`cargo test` runs the tests. To build the app, see [`apps/ios`](apps/ios).

## More

- [`schema/`](schema): the data contract
- [`library/`](library): the exercises byobot ships
- [`CONTRIBUTING.md`](CONTRIBUTING.md), [`AGENTS.md`](AGENTS.md), [`PRIVACY.md`](PRIVACY.md), [`SECURITY.md`](SECURITY.md), [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md)

## License

[Apache-2.0](LICENSE)
