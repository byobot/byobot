# Fix a mistake

byobot never quietly overwrites anything. Every change is added to your logbook with who made it and when, so a mistake can always be fixed, and a fix can always be taken back. You can ask your agent to do any of this, or run the commands yourself.

## Change or remove something

To fix a set you logged with the wrong reps, edit it with just the fields that change:

```bash
byobot edit effort EFFORT_ID '{"metrics": {"reps": {"value": 6}}}'
```

`byobot remove effort EFFORT_ID` removes it. `byobot list effort` shows your sets with their ids, and `byobot versions effort EFFORT_ID` shows every version of one, with who wrote it.

## Undo a change

Every change you or your agent make comes back with an event id. `byobot undo EVENT_ID` puts things back as they were before it. An undo is a change too, so you can undo it in turn.

## Fix what a source imported

You don't edit what a device sent. Instead you add your own fix on top, which stays even when the source sends the same data again:

- `byobot correct ID '{"value": 79.5, "unit": "kg"}'` uses your values over the source's, such as a weigh-in the scale got wrong.
- `byobot exclude ID` leaves something out of everything you and your agent read, such as a weigh-in that wasn't you.
- `byobot same_as ID OTHER_ID` says an imported workout is the same as another one, so it's counted once.

`byobot list source_record` and `byobot list workout` show the ids. `byobot remove overlay ID` or `byobot undo` takes a fix back.

## Two changes at once

If two devices, or you and your agent, change the same thing before either has seen the other's change, byobot keeps both and shows it as a conflict rather than picking one silently. `byobot conflicts` lists each one with both versions. `byobot resolve` ends it by keeping one version, removing the thing, or writing a combined version. The app shows the same conflicts in Settings.

## Delete something for good

Removing something keeps its history, so it can be brought back. To destroy it instead, see [Export, move or delete your data](your-data.md#delete-something-for-good).
