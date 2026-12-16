# Fix a mistake

Each change is added to your logbook with who made it and when, so you can always fix a mistake, and undo the fix. Ask your agent to do any of this, or run the commands yourself.

## Change or remove something

To fix a set you logged with the wrong reps, edit it with just the fields that change:

```bash
byobot edit effort EFFORT_ID '{"metrics": {"reps": {"value": 6}}}'
```

`byobot remove effort EFFORT_ID` removes it. `byobot list effort` shows your sets and their ids, and `byobot versions effort EFFORT_ID` shows every version of one and who wrote it.

## Undo a change

Every change you or your agent make returns an event id. `byobot undo EVENT_ID` puts things back the way they were before that change. An undo is itself a change, so you can undo it too.

## Fix what a source imported

You don't edit what a device sent. You add your own fix on top, and it stays even when the source sends the same data again:

- `byobot correct ID '{"value": 79.5, "unit": "kg"}'` uses your values over the source's, such as a weigh-in the scale got wrong.
- `byobot exclude ID` leaves something out of everything you and your agent read, such as a weigh-in that wasn't you.
- `byobot same_as ID OTHER_ID` says an imported workout is the same as another one, so it's counted once.

`byobot list source_record` and `byobot list workout` show the ids. `byobot remove overlay ID` or `byobot undo` removes a fix.

## Two changes at once

If two devices, or you and your agent, change the same thing before either sees the other's change, byobot keeps both and shows a conflict instead of choosing for you. `byobot conflicts` lists each one with both versions. `byobot resolve` settles it by keeping one version, removing the record, or writing a combined version. The app shows the same conflicts in Settings.

## Delete something for good

Removing something keeps its history, so you can bring it back. To destroy it, see [Export, move or delete your data](your-data.md#delete-something-for-good).
