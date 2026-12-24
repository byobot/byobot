# Export, move or delete your data

You can export your whole logbook at any time and move it to another computer or server. You can also delete any part of it for good.

## Export

```bash
byobot export byobot-export.jsonl
```

This writes your whole logbook to one file. That's every change with who made it and when. The app's **Export logbook** in Settings does the same from your phone. The file also holds the key that protects your logbook. Keep it private.

It's plain JSON with one line per change. [`schema/`](https://github.com/byobot/byobot/tree/main/schema) documents the format so other tools can read it.

## Move

Restore the export into an empty byobot home to move your logbook there:

```bash
byobot --home NEW_HOME restore byobot-export.jsonl
```

On a server you restore into your account before you sign in from the app. [Run your own server](self-host.md#accounts) shows how. Use `byobot import logbook` instead to bring a logbook into one that already has data.

## Delete something for good

Removing something keeps its history so you can bring it back. Erasing destroys its content:

```bash
byobot erase session SESSION_ID --efforts
```

This works in a logbook on your own computer. One on a server is locked and the app can't erase from it yet.

`--efforts` erases the session's sets too. You can't undo an erase. Any export made before the erase still has what was erased.

## Delete everything

- **On your phone**, **Sign out** in Settings removes the app's copy of your logbook. Deleting the app does too.
- **On your computer**, delete the byobot home. That's `~/.byobot` unless you set `BYOBOT_HOME`.
- **On a server**, **Delete account** in the app's Settings deletes your account and its logbook for good. The admin can also stop the server and run `byobot account remove`.

Server backups keep copies for a while after that. See [backups](self-host.md#backups).
