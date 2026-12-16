<div class="hero">
<h1><img class="banner" src="assets/brand/byobot_banner_light.svg" alt="byobot"><img class="banner dark" src="assets/brand/byobot_banner_dark.svg" alt=""></h1>
<p class="tagline">
an open source personal health operating system. you own your data. bring any agent. (plus an opinionated workout app)
</p>
<p class="meta"><span class="pill">Pre-alpha</span><span>Nothing is released yet. Docs follow main<span class="commit"></span>.</span></p>
</div>

byobot brings your workouts, sleep and body measurements together from the devices you already use, into one logbook that belongs to you. Bring any AI agent, and it can read your history, plan your training and coach you from everything you've done. Change your watch, your scale or your AI, and your history comes with you. You can see, export, move or delete your data at any time.

<div class="paths">
<a class="path" href="get-started.html"><span class="eyebrow">Start</span><strong>Try it on your computer</strong><span>Install byobot and connect your agent in a few minutes.</span></a>
<a class="path" href="self-host.html"><span class="eyebrow">Start</span><strong>Run your own server</strong><span>Use the iPhone app and reach your logbook from anywhere.</span></a>
<a class="path" href="agents.html"><span class="eyebrow">Guide</span><strong>Connect your agent</strong><span>Give an agent you already use your data, over MCP or HTTP.</span></a>
<a class="path" href="commands.html"><span class="eyebrow">Reference</span><strong>Commands</strong><span>Every command, from the command line or your agent.</span></a>
</div>

## What it's made of

- **The `byobot` program** keeps your logbook. It imports from your devices, and it gives your agent your data through MCP, the protocol AI agents use for tools, and an HTTP API.
- **A byobot server** is the same program, run as `byobot host` on a machine you choose. Your phone and your agents reach it over HTTPS, and each person signs in to their own account.
- **The iPhone app** is a workout tracker built around your logbook. Workouts your agent plans show up in it, and every set you log goes straight back.

The code is at [github.com/byobot/byobot](https://github.com/byobot/byobot), under the Apache-2.0 license.
