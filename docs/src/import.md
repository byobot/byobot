# Bring in your data

byobot imports from the devices and services you already use. Everything it imports is kept as the source sent it, and your own changes sit on top, so importing again never undoes a fix you made. When two sources record the same workout, byobot counts it once.

## WHOOP

byobot imports recovery, sleep, strain and workouts from WHOOP. It signs in with a WHOOP developer app of your own, which is free to make.

**On a server**, the server's admin sets up one WHOOP app for everyone, as [Run your own server](self-host.md#whoop) describes. Each person then taps **Connect WHOOP** in the app's Settings, or asks their agent for a link, and the server imports their WHOOP every hour.

**On your computer**, make an app in [WHOOP's developer dashboard](https://developer.whoop.com/docs/developing/getting-started) with the redirect URL `http://localhost:8766/whoop/callback` and the recovery, cycles, sleep and workout scopes. Then sign in, in a terminal:

```bash
byobot connect whoop
```

It asks for your app's client id and secret, then opens WHOOP's sign-in in your browser. After that, import whenever you like:

```bash
byobot import whoop
```

The first import reads the last 90 days. Each one after starts a week before the newest data, so it picks up anything WHOOP rescored, and running it twice changes nothing. `byobot disconnect whoop` ends byobot's access at WHOOP and keeps what was imported.

## Apple Health

The iPhone app reads body measurements, heart, activity, mobility, vitals, sleep and workouts from Apple Health, and sends them to your server. See [Use the iPhone app](app.md#apple-health).

## Your own exercises

byobot ships a library of exercises, each with the muscles it works and how it's loaded, which is how the app suggests swaps. To add your own, give each one an id that starts with `x.`:

```bash
byobot import activities '[{"id": "x.cable_fly", "name": "Cable Fly", "load_type": "cable", "movement_type": "isolation", "targets": {"main": ["chest"]}}]'
```

An activity with a library id replaces that library exercise for you. `byobot schema vocabulary` lists the muscle, load type and equipment names, and [the library's README](https://github.com/byobot/byobot/tree/main/library) says how to add an exercise for everyone.

## Another logbook

To bring in a logbook kept apart from yours, such as one from another server, import its export file:

```bash
byobot import logbook byobot-export.jsonl
```

Importing the same file twice changes nothing. To move your logbook instead, see [Export, move or delete your data](your-data.md).
