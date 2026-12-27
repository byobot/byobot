<picture>
  <source media="(prefers-color-scheme: dark)" srcset="brand/byobot_banner_dark.svg">
  <img src="brand/byobot_banner_light.svg" alt="byobot" width="100%">
</picture>

an open source personal health operating system. you own your data. bring any agent. (plus an opinionated workout app)

byobot keeps your workouts, sleep and body measurements in one logbook no matter which watch, scale or app they came from. Any AI agent you connect can read that logbook, plan your training and coach you. You keep your history when you switch devices or agents. You can export, move or delete it whenever you like.

The byobot iPhone app is an opinionated workout tracker. Sessions your agent plans show up in it. Each set you log goes back to your logbook.

byobot is pre-alpha. Nothing is released yet. The app isn't on the App Store.

## Try it

With Rust installed ([rustup.rs](https://rustup.rs)):

```bash
git clone https://github.com/byobot/byobot.git
cd byobot && cargo install --path crates/byobot
byobot init
```

Then add `byobot mcp` to your agent as an MCP server that runs a command. For Claude Code that's `claude mcp add byobot -- byobot mcp`. Run `byobot` alone to list the commands.

## Docs

The [docs](https://docs.byobot.app) cover running your own server, the iPhone app, connecting your agent, importing your data and every command. Their source is in [`docs/`](docs/src/introduction.md). To preview them locally, install [mdBook](https://rust-lang.github.io/mdBook/) and run `mdbook serve docs`.

`cargo test` runs the tests. To build the app, see [`apps/ios`](apps/ios).

## Add to the library

byobot ships a [library](library) of exercises and gym equipment. The app uses it to list what your gym has, suggest swaps and count sets for each muscle. If something you train with is missing, you can add it for everyone. You don't need to write any code. [`library/README.md`](library/README.md) has the steps.

## More

- [`schema/`](schema): the data contract
- [`CONTRIBUTING.md`](CONTRIBUTING.md), [`AGENTS.md`](AGENTS.md), [`PRIVACY.md`](PRIVACY.md), [`SECURITY.md`](SECURITY.md), [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md)

## License

[Apache-2.0](LICENSE)
