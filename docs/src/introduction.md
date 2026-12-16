<div class="hero">
<h1><img class="banner" src="assets/brand/byobot_banner_light.svg" alt="byobot"><img class="banner dark" src="assets/brand/byobot_banner_dark.svg" alt=""></h1>
<p class="tagline">
an open source personal health operating system. you own your data. bring any agent. (plus an opinionated workout app)
</p>
<p class="meta"><span class="pill">Pre-alpha</span><span>Nothing is released yet. Docs follow main<span class="commit"></span>.</span></p>
</div>

byobot keeps your workouts, sleep and body measurements in one logbook, whichever watch, scale or app they came from. Any AI agent you connect can read that logbook, plan your training and write the plan to your phone. If you switch devices or agents, your history stays put. You can export, move or delete it whenever you like.

<div class="paths">
<a class="path" href="get-started.html"><span class="eyebrow">Start</span><strong>Try it on your computer</strong><span>Install byobot and connect your agent in a few minutes.</span></a>
<a class="path" href="self-host.html"><span class="eyebrow">Start</span><strong>Run your own server</strong><span>Use the iPhone app and reach your logbook from anywhere.</span></a>
<a class="path" href="agents.html"><span class="eyebrow">Guide</span><strong>Connect your agent</strong><span>Give an agent you already use your data, over MCP or HTTP.</span></a>
<a class="path" href="commands.html"><span class="eyebrow">Reference</span><strong>Commands</strong><span>Every command, from the command line or your agent.</span></a>
</div>

## What it's made of

- **The `byobot` program** keeps your logbook. It imports from your devices and answers your agent through MCP, the protocol agents use for tools, or an HTTP API.
- **A byobot server** is the same program, started with `byobot host` on a machine you pick. Your phone and agents reach it over HTTPS, and each person signs in to their own account.
- **The iPhone app** is a workout tracker. It shows the sessions your agent planned, and each set you log goes back to the server.

The code is at [github.com/byobot/byobot](https://github.com/byobot/byobot), under the Apache-2.0 license.
