"""The data guide: what each table, view and column means, for agents writing SQL with `query`.

Served as `byobot schema guide` (the `schema` tool with name guide over MCP and the API) and the MCP resource
byobot://guide.
"""

from __future__ import annotations

CONVENTIONS = [
    "Start with the views daily, exercise_progress, weekly_volume_by_muscle, strength_sets and plan_vs_actual; drop "
    "to the tables only for what they leave out. `describe` shows what each one holds.",
    "Times are RFC 3339 text in the offset they were recorded in; *_ms columns are the same instant in Unix "
    "milliseconds, so order and compare by those. local_date is the date in that offset.",
    "Measurements and metrics are one row per code, with the code's meaning and unit in `byobot schema registry`. "
    "value, min, max and unit are as written; std_value, std_min, std_max are in the code's own unit (std_unit).",
    "Loads compare only within one location_id (gym): equipment differs between gyms.",
    "Everything comes from the logbook (`events`): who wrote what, when, and what undo took back. Sources' data "
    "(whoop, apple_health) is kept as source_records and read into observations and source_sessions.",
    "Several sources can measure the same thing. daily and occurrences pick one: yours first, then the "
    "source_priority setting (whoop before apple_health unless you change it).",
    "JSON columns (tags, targets, equipment, raw, fields, payload) are read with json_extract and json_each.",
]

TIME = {
    "started_at": "When it started.", "ended_at": "When it ended, if known.",
    "start_ms": "started_at in Unix milliseconds.", "end_ms": "ended_at in Unix milliseconds.",
    "offset_min": "The UTC offset it was recorded in, in minutes.", "local_date": "The date in that offset.",
    "zone": "The IANA time zone, if known.",
}
VALUE = {
    "code": "What was measured: a registry code such as body_mass, or your own starting with x.",
    "value": "The value as written.", "min": "The low end of a range.", "max": "The high end of a range.",
    "text": "A text value, such as a sleep stage.", "unit": "The unit as written.",
    "std_value": "value in the code's own unit.", "std_min": "min in the code's own unit.",
    "std_max": "max in the code's own unit.", "std_unit": "The code's own unit.",
    "overlay_id": "The correction (overlays.id) that set this value, if any.",
}
STATUS = "planned, in_progress, completed, skipped or cancelled."

OBJECTS: dict[str, dict] = {
    "daily": {
        "about": "One row per local date and code: that day's value, from one source. Most codes take the day's "
                 "latest reading; walking, stair, blood pressure, glucose, body temperature and heart rate recovery "
                 "codes average. Sleep and overnight readings count toward the morning they end on. The code asleep "
                 "is time asleep that night, in s.",
        "columns": {"date": "The local date.", "code": "A registry code, or asleep.",
                    "value": "The day's value, in unit.", "unit": "The code's own unit.",
                    "source": "Where the value came from: NULL for yours, else a source such as whoop."},
    },
    "exercise_progress": {
        "about": "One row per activity, location and local date, over sets with reps or a load.",
        "columns": {
            "date": "The local date.", "activity_id": "activities.id.", "activity_name": "activities.name.",
            "location_id": "Where the sets were done. Compare loads only within one.", "sets": "How many sets.",
            "total_reps": "Reps over those sets.", "max_reps": "Most reps in one set.",
            "top_load_kg": "Heaviest load in kg.", "volume_kg": "Sum of reps x load in kg.",
            "best_e1rm_kg": "Best estimated one-rep max in kg, load x (1 + reps / 30), over sets of 1 to 12 reps.",
            "avg_rpe": "Average RPE over sets that have one.",
        },
    },
    "weekly_volume_by_muscle": {
        "about": "One row per Monday-start week and muscle: each effort counts once for each muscle its activity "
                 "works, from activities.targets.",
        "columns": {"week_start": "The Monday the week starts on.",
                    "muscle": "A muscle name from `byobot schema vocabulary`.",
                    "main_sets": "Efforts where it is a main muscle.", "synergist_sets": "Efforts where it assists.",
                    "main_volume_kg": "Sum of reps x load in kg over the main sets."},
    },
    "strength_sets": {
        "about": "One row per effort, with its reps, load, RIR and RPE as plain columns.",
        "columns": {"id": "efforts.id.", "activity_id": "activities.id.", "session_id": "sessions.id, or NULL.",
                    "local_date": "The local date.", "performed_at": "When the set started.",
                    "round": "Which round of its block.", "side": "left, right or both.",
                    "location_id": "Its own location, else its session's.", "reps": "Repetitions.",
                    "load_kg": "Load in kg.", "rir": "Reps in reserve.", "rpe": "Perceived exertion, 0 to 10."},
    },
    "plan_vs_actual": {
        "about": "One row per effort that carries out a planned effort, with the plan's targets beside what was "
                 "done.",
        "columns": {"effort_id": "efforts.id.", "planned_session_id": "planned_sessions.id.",
                    "planned_effort_id": "planned_efforts.id.", "activity_id": "The activity done.",
                    "round": "Which round.", "local_date": "The local date it was done.",
                    "target_reps": "Target reps, when exact.", "target_reps_min": "Target reps, low end.",
                    "target_reps_max": "Target reps, high end.", "target_load_kg": "Target load in kg, when exact.",
                    "target_load_kg_min": "Target load in kg, low end.",
                    "target_load_kg_max": "Target load in kg, high end.", "actual_reps": "Reps done.",
                    "actual_load_kg": "Load done, in kg.", "actual_rir": "Reps in reserve."},
    },
    "activities": {
        "about": "Exercises and other activities: the library shipped with byobot, and your own.",
        "columns": {"id": "A lowercase id such as barbell_back_squat; yours start with x.", "name": "Its name.",
                    "movement_type": "compound or isolation.", "fatigue": "1 (little) to 4 (a lot).",
                    "tags": "JSON array of tags.", "load_type": "How it is loaded, such as barbell or bodyweight.",
                    "equipment": "JSON array of the kit it needs.",
                    "targets": "JSON object: main and synergists arrays of muscle names.",
                    "default_metrics": "JSON array of the codes it is usually logged with.",
                    "resistance_curve": "JSON object: where in the range it is hardest.",
                    "source": "library (shipped with byobot) or store (yours)."},
    },
    "locations": {"about": "Places training happens, such as a gym or home.",
                  "columns": {"id": "Its id.", "name": "Its name."}},
    "settings": {"about": "Your settings, such as source_priority and equipment.",
                 "columns": {"id": "The setting.", "value": "Its value, as JSON."}},
    "plans": {"about": "Training plans.",
              "columns": {"id": "Its id.", "name": "Its name.", "goal": "What it is for.",
                          "starts_on": "The date it starts.", "ends_on": "The date it ends, if set."}},
    "planned_sessions": {
        "about": "Sessions planned for a date.",
        "columns": {"id": "Its id.", "plan_id": "plans.id, or NULL.", "scheduled_on": "The date it is planned for.",
                    "name": "Its name.", "location_id": "Where it is planned.", "status": STATUS}},
    "planned_blocks": {
        "about": "The blocks of a planned session, in order; a block's efforts repeat for its rounds.",
        "columns": {"planned_session_id": "planned_sessions.id.", "id": "The block's id in its session.",
                    "position": "Its place, from 0.", "name": "Its name.", "rounds": "How many rounds."}},
    "planned_efforts": {
        "about": "The efforts of a planned block, in order. Their targets are metrics with owner_kind "
                 "planned_session and part_id the effort's id.",
        "columns": {"planned_session_id": "planned_sessions.id.", "block_id": "planned_blocks.id.",
                    "id": "The effort's id in its session.", "position": "Its place in its block, from 0.",
                    "activity_id": "activities.id.", "side": "left, right or both."}},
    "sessions": {
        "about": "Sessions you logged. Their efforts are rows of efforts.",
        "columns": {"id": "Its id.", "plan_id": "plans.id, or NULL.",
                    "planned_session_id": "The planned session it carries out, or NULL.", "name": "Its name.",
                    "location_id": "Where it happened.", **TIME, "status": STATUS}},
    "efforts": {
        "about": "One row per effort you logged: a set, a hold or an interval. Its metrics are in metrics with "
                 "owner_kind effort.",
        "columns": {"id": "Its id.", "session_id": "sessions.id, or NULL.", "activity_id": "activities.id.",
                    "planned_session_id": "The planned session it carries out, or NULL.",
                    "planned_effort_id": "The planned effort it carries out, or NULL.",
                    "round": "Which round of its block.", "side": "left, right or both.",
                    "location_id": "Its own location; NULL means its session's.",
                    "performed_at": "When it started.", **{k: v for k, v in TIME.items() if k != "started_at"},
                    "status": STATUS}},
    "observations": {
        "about": "Measurements: yours, and those read from sources. Each is one code at one time.",
        "columns": {"id": "Its id.", **VALUE, **TIME,
                    "modality": "sensed, self_reported, estimated or derived.",
                    "source": "The source it was read from, or NULL for yours.",
                    "source_record_id": "source_records.id it was read from, or NULL."}},
    "metrics": {
        "about": "The metrics of sessions, efforts, planned sessions and source workouts, one row per code.",
        "columns": {"owner_kind": "effort, session, planned_session or source_record.",
                    "owner_id": "The owner's id.",
                    "part_id": "Empty for the owner itself; for a planned session, the block or effort id.",
                    **VALUE}},
    "occurrences": {
        "about": "Each workout once, across your sessions and every source's: items that overlap by half or that "
                 "you marked same_as are one occurrence.",
        "columns": {"id": "The id of its best item.", **{k: v for k, v in TIME.items() if k != "zone"},
                    "name": "Its name."}},
    "occurrence_items": {
        "about": "The sessions and source workouts in each occurrence.",
        "columns": {"occurrence_id": "occurrences.id.", "kind": "session or source_record.",
                    "id": "sessions.id or source_records.id."}},
    "occurrence_metrics": {
        "about": "Each occurrence's metrics, each taken from its best item that has it.",
        "columns": {"occurrence_id": "occurrences.id.",
                    **{k: VALUE[k] for k in ("code", "value", "text", "unit", "std_value", "std_unit")},
                    "from_kind": "The kind of item it came from.", "from_id": "That item's id.",
                    "overlay_id": VALUE["overlay_id"]}},
    "source_records": {
        "about": "What sources gave, as they gave it: the current revision of each record.",
        "columns": {"id": "Its id.", "source": "Such as whoop or apple_health.",
                    "source_type": "The source's kind of record, such as sleep or quantity_sample.",
                    "source_id": "The source's own id.", "revised_at": "When the source last revised it.",
                    "excluded": "1 when you excluded it.", "raw": "The record as JSON."}},
    "source_links": {"about": "Source records that refer to one another, such as a recovery and its sleep.",
                     "columns": {"id": "source_records.id.", "related_id": "The source_records.id it refers to."}},
    "source_sessions": {
        "about": "Workouts read from sources. Their metrics are in metrics with owner_kind source_record.",
        "columns": {"id": "source_records.id.", "source": "The source.", "name": "Its name.", **TIME,
                    "overlay_id": VALUE["overlay_id"]}},
    "overlays": {
        "about": "Your changes to what sources gave: correct, exclude, or same_as.",
        "columns": {"id": "Its id.", "effect": "correct, exclude or same_as.",
                    "target_kind": "The kind of record it changes.", "target_id": "Its id.",
                    "with_kind": "For same_as, the other record's kind.", "with_id": "Its id.",
                    "fields": "For correct, the values to use, as JSON."}},
    "events": {
        "about": "The logbook: every write, oldest first, never changed. Undo writes a new event.",
        "columns": {"seq": "Its place in this store.", "id": "Its id.", "kind": "The kind of record it wrote.",
                    "record_id": "That record's id.", "op": "put (write), retract (remove) or erase.",
                    "kind_version": "The payload's version.", "hlc": "Its clock reading, for ordering across devices.",
                    "ts": "When it was written.", "device_id": "The device it was written on.",
                    "actor_kind": "human, agent or connector.", "actor_id": "Which one, such as whoop.",
                    "actor_model": "The agent's model, if an agent wrote it.",
                    "prev": "JSON array of the events it follows.", "batch": "The batch it was written in.",
                    "reverts": "The event it undoes, if any.", "redacted_by": "The erase that blanked it, if any.",
                    "payload": "The record as written, as JSON.", "header": "The event less its payload, as JSON."}},
    "records": {
        "about": "Each record's state in the logbook.",
        "columns": {"kind": "Its kind.", "id": "Its id.", "current": "events.id of its current version.",
                    "live": "1 unless removed.", "conflict": "1 when two writers changed it at once.",
                    "erased": "1 when erased.", "heads": "JSON array of its latest events.",
                    "tips": "heads, with events this byobot can't read."}},
    "unprojected": {"about": "Events this byobot can't read yet, kept until an upgrade can.",
                    "columns": {"event_id": "events.id.", "kind": "The record's kind.",
                                "record_id": "The record's id."}},
    "clocks": {"about": "The latest clock reading seen from each device.",
               "columns": {"device_id": "The device.", "hlc": "Its clock reading.", "seen_at": "When it was seen."}},
    "devices": {"about": "Phones paired with this store.",
                "columns": {"id": "Its id.", "name": "Its name.", "last_seen_at": "When it last synced.",
                            "paired_at": "When it was paired.", "revoked_at": "When it was unpaired."}},
    "rejections": {"about": "Events a device sent that this store refused, and why.",
                   "columns": {"device_id": "The device.", "event_id": "The event.", "reason": "Why.",
                               "at": "When."}},
}

EXAMPLES = [
    ("Average resting heart rate per week over the last eight weeks",
     "SELECT date(date, '-6 days', 'weekday 1') AS week, round(avg(value), 1) AS resting_hr FROM daily "
     "WHERE code = 'resting_heart_rate' AND date >= date('now', '-56 days') GROUP BY week ORDER BY week"),
    ("Hours asleep each night this month",
     "SELECT date, round(value / 3600, 1) AS hours FROM daily WHERE code = 'asleep' "
     "AND date >= date('now', 'start of month') ORDER BY date"),
    ("Best estimated one-rep max for an activity at each location",
     "SELECT location_id, max(best_e1rm_kg) AS e1rm_kg FROM exercise_progress "
     "WHERE activity_id = 'barbell_back_squat' GROUP BY location_id"),
    ("Sets per muscle last week",
     "SELECT muscle, main_sets, synergist_sets FROM weekly_volume_by_muscle "
     "WHERE week_start = date('now', '-13 days', 'weekday 1') ORDER BY main_sets DESC"),
    ("Planned sets done below their target reps",
     "SELECT local_date, activity_id, actual_reps, coalesce(target_reps, target_reps_min) AS target FROM "
     "plan_vs_actual WHERE actual_reps < coalesce(target_reps, target_reps_min) ORDER BY local_date DESC"),
    ("Workouts in the last 30 days, once each across sources",
     "SELECT local_date, name, (SELECT std_value FROM occurrence_metrics m WHERE m.occurrence_id = o.id "
     "AND m.code = 'active_energy') AS kcal FROM occurrences o WHERE local_date >= date('now', '-30 days') "
     "ORDER BY start_ms"),
]


def guide() -> dict:
    return {"conventions": CONVENTIONS, "objects": OBJECTS,
            "examples": [{"question": q, "sql": sql} for q, sql in EXAMPLES]}


def markdown() -> str:
    out = ["# byobot data guide", "", *[f"- {c}" for c in CONVENTIONS]]
    for name, o in OBJECTS.items():
        out += ["", f"## {name}", "", o["about"], "", *[f"- `{c}`: {d}" for c, d in o["columns"].items()]]
    out += ["", "## Examples"]
    for q, sql in EXAMPLES:
        out += ["", q, "", "```sql", sql, "```"]
    return "\n".join(out) + "\n"
