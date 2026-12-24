# Bring in your data

byobot imports from devices and services you already use. It keeps each import exactly as the source sent it and stores your changes on top. Importing again never undoes a fix you made. byobot counts a workout once even when two sources have it.

## WHOOP

byobot imports recovery, sleep, strain and workouts from WHOOP. It signs in through a WHOOP developer app of your own. Making one is free.

**On a server** the server's admin sets up one WHOOP app for everyone as [Run your own server](self-host.md#whoop) describes. Each person then taps **Connect WHOOP** in the app's Settings or asks their agent for a link. The server imports their WHOOP when they or one of their agents connects and at most once an hour.

**On your computer** make an app in [WHOOP's developer dashboard](https://developer.whoop.com/docs/developing/getting-started) with the redirect URL `http://localhost:8766/whoop/callback` and the recovery, cycles, sleep and workout scopes. Then sign in from a terminal:

```bash
byobot connect whoop
```

It asks for your app's client id and secret. Then it opens WHOOP's sign-in page in your browser. After that you can import whenever you like:

```bash
byobot import whoop
```

The first import reads the last 90 days. Later imports start a week before the newest data to pick up anything WHOOP rescored. Running an import twice changes nothing. `byobot disconnect whoop` ends byobot's access to WHOOP and keeps what was already imported.

## Apple Health

The iPhone app reads body measurements, heart, activity, mobility, vitals, sleep and workouts from Apple Health and sends them to your server. See [Use the iPhone app](app.md#apple-health).

## Your own exercises

byobot comes with a library of exercises. Each one lists the muscles it works and how it's loaded. The app uses that to suggest swaps. Give each of your own exercises an id that starts with `x.`:

```bash
byobot import activities '[{"id": "x.cable_fly", "name": "Cable Fly", "load_type": "cable", "movement_type": "isolation", "targets": {"main": ["chest"]}}]'
```

Your version replaces a library exercise for you if you use its id. `byobot schema vocabulary` lists the muscle, load type and equipment names. [The library's README](https://github.com/byobot/byobot/tree/main/library) says how to add an exercise for everyone.

## Another logbook

To add another logbook to yours, such as one from another server, import its export file:

```bash
byobot import logbook byobot-export.jsonl
```

Importing the same file twice changes nothing. To move your logbook instead, see [Export, move or delete your data](your-data.md).
