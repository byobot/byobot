# Export, move or delete your data

You can export your whole logbook at any time, move it to another computer or server, and delete any part of it for good.

## Export

```bash
byobot export byobot-export.jsonl
```

This writes your whole logbook to one file: every change, with who made it and when. The app's **Export logbook** in Settings does the same from your phone. The file also holds the key that protects your logbook, so keep it private.

It's plain JSON, one line per change, in the format that [`schema/`](https://github.com/byobot/byobot/tree/main/schema) documents, so other tools can read it.

## Move

To move your logbook to a new byobot home, restore the export into an empty one:

```bash
byobot --home NEW_HOME restore byobot-export.jsonl
```

On a server, restore into your account before you sign in from the app, as [Run your own server](self-host.md#accounts) shows. To bring a logbook into one that already has data, use `byobot import logbook` instead.

## Delete something for good

Removing something keeps its history, so you can bring it back. Erasing destroys its content:

```bash
byobot erase session SESSION_ID --efforts
```

`--efforts` erases the session's sets too. You can't undo an erase. It reaches your phone the next time it syncs, but any export made before the erase still has what was erased.

## Delete everything

- **On your phone**, **Sign out** in Settings removes the app's copy of your logbook. Deleting the app does too.
- **On your computer**, delete the byobot home, `~/.byobot` unless you set `BYOBOT_HOME`.
- **On a server**, the admin runs `byobot account remove` for your account, with the server stopped. It deletes the account and its logbook for good.

Server backups keep copies for a while after that. See [backups](self-host.md#backups).
