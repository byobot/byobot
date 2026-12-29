# The byobot contract, v1

Schema 1: the byobot logbook, one append-only log of events, each writing one record, written by people, agents and sources alike. Everything you read is computed from it.

| File | Defines |
|---|---|
| `event.schema.json` | The envelope, its three ops, and which payload each known kind carries |
| `records.schema.json` | The header and each kind's payload at its kind version in `registry.json`, and `location_2` and `plan_1` for a location as kind version 2 wrote it and a plan as kind version 1 did |
| `common.schema.json` | Ids, times, refs, measures |
| `registry.schema.json`, `registry.json` | Kinds, settings, derived-id namespaces and codes |
| `health.schema.json` | Samples as an app reads them from a health store |
| `sync.schema.json` | The sync messages between a phone and its server |

## Records and ids

A record is `kind` + `id`. Each event writes exactly one; its type is `<kind>.<op>`, such as `effort.put`.

| Kinds | Record id |
|---|---|
| `activity`, `location`, `setting` | A slug. Library activity ids never change. |
| `plan`, `planned_session`, `session`, `effort`, `observation` | A UUIDv7, minted when the record is created; a plan's day has a UUIDv5 (see "A plan's days"). |
| `source_record`, `overlay` | A UUIDv5 derived as below, so two devices produce the same id. |

Derived ids are UUIDv5 over the [RFC 8785](https://www.rfc-editor.org/rfc/rfc8785) canonical JSON of an array, with the namespace from `registry.json`. Numbers are doubles: a payload is refused if a number isn't finite, or is written without a fraction or exponent and its double doesn't write it back the same, in full or as ECMAScript writes it (`9007199254740993` is refused; `9007199254740993.0` reads as `9007199254740992`). [`canonical.json`](../fixtures/v1/canonical.json) has test vectors, and [`ids.json`](../fixtures/v1/ids.json) the ids of example payloads.

- `source_record` record: `["<source>", "<source_type>", "<source_id>"]` in `source_record`.
- Its `put` event: `["<record id>", "<mac>"]` in `source_revision`, where `mac` is the lowercase hex HMAC-SHA256 of the canonical JSON of the payload, keyed by the store key.
- Its `retract` event (deleted at the source): `["<record id>", "<prev[0]>"]` in `source_deletion`, or `["<record id>", "<device_id>"]` with an empty `prev` when the deletion came before any revision, so each device writes its own. That one hides every revision whose own revision time is not later than its `hlc`.
- `overlay` record: `["<effect>", "<target kind>", "<target id>"]` in `overlay`, so there is one overlay per effect and target.

The store key is 32 random bytes created with the store. It never enters the logbook; a server sends it to a phone on its first sync, and export and restore carry it. It keeps an erased source payload from being recovered by hashing guesses against event ids.

## Order and time

- Events order by `hlc`, then `id`. A writer sets `hlc` to the larger of its wall clock in ms and the highest `hlc` it has seen, raising the counter when the milliseconds don't move. Receiving an event raises the highest seen. A writer never follows it more than a week ahead of its own wall clock, so one clock far in the future can't drag the others along.
- An `hlc` at or past 2200-01-01T00:00:00Z (7258118400000 ms) is rejected, whatever the event's `schema_version`.
- `ts` is the author's wall time, for display. Neither `ts` nor arrival order decides anything.
- Instants compare as instants, never as text. A record's local date comes from its own offset (or its `zone`); anything without one uses the `home_zone` setting, never the reading machine's zone. [`times.json`](../fixtures/v1/times.json) has timestamps and dates to read, and the instant each one names.
- A command writes a time given without an offset, or in UTC (`Z`), in the `home_zone` setting's offset at that instant.

## Writes and conflicts

- `prev` lists the events of the record the author saw as current. A record's heads are its events no other event of it names in `prev`. Two or more heads with different content are a conflict: reads show the head with the highest `hlc` and `id`, flagged, counted once. An ordinary write names the one version it was made from, so a conflict stays until a resolve names the heads the person saw.
- `retract` removes a record and conflicts like any edit.
- Any `put` or `retract` you write may say why in `reason`, such as why a set was removed. A `retract` carries nothing else.
- Undo is a command, not an op: it writes the record's previous content (or a `retract` if the undone event created it) with `reverts` set and `prev` naming the undone event, which must be the record's only head.
- `erase` always wins and never conflicts. Every replica then blanks the payload and `reason` of each event of that record, sets `erased_by`, and keeps ids and order so the logbook still replays. An event of an erased record arriving later is stored blanked. Nothing derived from an erased payload's content may remain, except ids made with the store key.
- Source records never conflict. Only connectors `put` or `retract` them, with `prev` empty on a `put` and naming the deleted revision on a `retract`. The current revision is the latest by the time its mapper reads from `raw`, then by the rest of `raw` as canonical JSON, then event id; a `retract` hides the record only while the revision it names is current. Your changes to a source's record are overlays.

## Delivery

Each delivered event gets one outcome:

- `duplicate`: the id is already held. For a source record's event the id commits to its content, so differing `ts`, `hlc`, `device_id`, `actor` or `batch` don't matter; for any other event, the same id with different content is `rejected`.
- `stored_unprojected`: a valid envelope of a kind, kind version or setting this replica doesn't know. It is kept, relayed and read after an upgrade.
- `stored_unprojected` too: an event of a later `schema_version` whose `id`, `record`, `op`, `hlc`, `prev` and `payload` still parse (`$defs/later` in `event.schema.json`). It is kept and relayed exactly as received and never applied, except that an `erase` is honored. Its record can't be changed until an upgrade, except a setting, which has only one id: setting it again replaces the version not understood.
- `rejected`: a malformed envelope, an event over 1 MiB (1048576 bytes) as canonical JSON, a payload that breaks its kind's schema, or a rule below. Never for arrival order: an event whose `prev`, `reverts` or links name something not yet here is accepted.
- `accepted`: anything else.

A writer stamps a `put` with the kind version it writes. A record holding a version this replica doesn't know can't be changed here until an upgrade, so an older replica never drops fields it can't see.

A blank copy of an event (`erased_by` set) is `rejected` unless its record's erase is here, so nothing can be blanked without one. Senders put each record's erase ahead of its blank copies.

Codes are open too. A code, unit or category value this replica's registry doesn't list is kept as written and not converted. Commands refuse them when writing; writers use registry codes or their own `x.` ones.

## Sync

A phone and its server are replicas of one store (`request` and `answer` in `sync.schema.json`, modeled in [`spec/sync.qnt`](../../spec/sync.qnt)).

- Each exchange sends up to 500 events each way, in arrival order, fewer once they pass 4 MiB. `pulled` is a position in the server's log, `pushed` one in the phone's own.
- Each event's `chain` is the SHA-256 of the previous event's chain followed by its id (the first's is of its id alone). The phone sends the server's last `seq` and `chain` it saw as `head`; if the server's log no longer has that chain there, as after a restore from an older backup, it answers `reset` and the phone sends and takes everything again by id.
- The server checks what it takes like any delivery. Beyond that it refuses only an erase no command writes: of a setting or a library activity, whose id is needed again. Any other well-formed erase from a phone of its store is always taken. Refused events come back with a reason, which the phone keeps in its `refused` table and `sync refused` lists.
- A server can limit how large a store grows. Past that it takes only erases of records it holds, and an exchange that brings anything else is an error, so the phone keeps those events and sends them again once there's room.
- A phone that has never synced names no store and sends nothing; the server answers with its store id and key, and the phone holds that store from then on. The app logs nothing before this.
- A phone of another store, as after the server's store was replaced, is answered `other_store`. It keeps every event and counts them all unsent; `byobot restore` or `import logbook` of its export brings them to the server.

## Merged workouts

Reads show a workout once, however many authors recorded it.

- Your sessions are a workout each; two never merge.
- Two source sessions belong together when they overlap by at least half the shorter one (one without an end, when it falls within the other) or a `same_as` overlay ties them, directly or through other source sessions.
- Such a group joins the session one of its members is tied to by `same_as`, or else a session one of them overlaps as above: of several, the one they share the most time with, then the one that starts first, then the lowest id. A group that joins none is a workout of its own.
- Each value comes from the first record that has it: yours, then sources in `source_priority` order (its `codes` override `default` for those codes; without it, `whoop` then `apple_health`), then the earlier start, then the lower id. The workout's time comes from the first record.

## Planned session parts

Writing a planned session gives each block and planned effort without an `id` one, so a replan keeps the ids that logged efforts answer. Positions count from 0, and an id is taken once the new payload gives it or a part here has been given it.

- A block takes the id of the block at its position before, else `<record id>.<block>`.
- First, each planned effort takes the id of the one at its position before, if that has the same `activity_id` and its id isn't taken.
- Then each one still without an id takes the id of the first planned effort before with the same `activity_id` whose id isn't taken, else `<record id>.<block>.<effort>`, with `.2`, `.3`, … added until no planned effort before has it and it isn't taken.

A plan's blocks and planned efforts get their ids the same way, within their workout. A workout without an `id` takes that of the workout before with the same `name`, else of the one at its position if no new one has that name, else `<plan id>.<position>`, counting on from there until no workout before or now has it.

## A plan's days

The plan followed on a date is the one in the `followed_plans` entry with the latest `from` on or before it. Each of its workouts falls on that date if `days` names its weekday and it has blocks. Nothing is written for the day until someone changes or starts it.

- The day's record is a `planned_session` whose id is the UUIDv5 of `[<workout id>, <date>]` in the namespace of the plan's id, so two devices that write one day write one record. Its `links.part_of` names the plan and, as `part`, the workout. No other planned session has a UUIDv5.
- A day that was moved keeps its id. Its `time` says where it is now.
- A day counts as started once a session or an effort `answers` it. Starting one writes it as it stands, before the session, and it changes no further with the plan.
- Until then it reads as the plan's workout with the day's own changes. The plan as it stood in clock order when the day's version was written is the base, and a part is a workout, block, effort, target or note. What only one of the two changed stands, and where both did the day's own does.
- A date that has passed reads from the plan as it stood when the date ended.
- A retracted day is the plan's again. An erased one is gone.

## Rules beyond the schemas

Fixture cases that break one of these name it in `rule`, and must be rejected:

- `time_order`: `time.start <= time.end`, as instants.
- `date_order`: `starts_on <= ends_on` in a plan of kind version 1.
- `real_date`: every timestamp and date in the event, `ts` included, names a day the calendar has.
- `range_order`: in a measure or an observation's `reference`, `min <= max`, and an estimate's `value` lies within its bounds.
- `code_value`: a known code's value has its type (a quantity carries a unit, others don't), matches its `pattern`, and lies within its bounds once converted to its unit.
- `part_ids`: block and planned effort ids are unique within a planned session, and with its workouts' ids within a plan.
- `self_reference`: an event's `prev` and `reverts` don't name the event itself.
- `derived_id`: a source record's or overlay's record id is the one derived above.
