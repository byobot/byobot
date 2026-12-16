# byobot

**The AI-native operating system for your health.**

an open source personal health operating system. you own your data. bring any agent. (plus an opinionated workout app)

byobot brings your workouts, sleep and body measurements together from the devices you already use, into one logbook that belongs to you. Bring any AI agent, and it can read your history, plan your training and coach you from everything you've done. Change your watch, your scale or your AI, and your history comes with you. You can see, export, move or delete your data at any time.

byobot is pre-alpha. Nothing is released yet, and the iPhone app isn't on the App Store yet.

## What it's made of

- **The `byobot` program** keeps your logbook. It imports from your devices, and it gives your agent your data through MCP, the protocol AI agents use for tools, and an HTTP API.
- **A byobot server** is the same program, run as `byobot host` on a machine you choose. Your phone and your agents reach it over HTTPS, and each person signs in to their own account.
- **The iPhone app** is a workout tracker built around your logbook. Workouts your agent plans show up in it, and every set you log goes straight back.

## Where to start

- To see what byobot does, [try it on your computer](get-started.md). It takes a few minutes.
- To use the app and reach your logbook from anywhere, [run your own server](self-host.md).
- To give an agent you already use your data, see [Connect your agent](agents.md).
- To understand the design, read [How byobot works](how-it-works.md).

The code is at [github.com/byobot/byobot](https://github.com/byobot/byobot), under the Apache-2.0 license.
