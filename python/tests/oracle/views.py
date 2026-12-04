"""Analysis views over the derived tables: a day's values, each exercise's progress, and weekly volume per muscle."""

from __future__ import annotations

from .occurrences import DEFAULT_PRIORITY

MEAN = ("walking_speed", "walking_step_length", "walking_double_support_percentage", "walking_asymmetry_percentage",
        "walking_steadiness", "six_minute_walk_test_distance", "stair_ascent_speed", "stair_descent_speed",
        "blood_pressure_systolic", "blood_pressure_diastolic", "blood_glucose", "body_temperature",
        "heart_rate_recovery_one_minute")
# Measured overnight, so they count toward the morning, like sleep.
OVERNIGHT = ("sleeping_wrist_temperature",)
ASLEEP = ("sleep_light_duration", "sleep_deep_duration", "sleep_rem_duration")
ASLEEP_STAGES = ("asleep_unspecified", "asleep_core", "asleep_deep", "asleep_rem")
# Codes that measure the same thing, so a day takes them from one source.
SAME = {"hrv_sdnn": "hrv", "hrv_rmssd": "hrv", "sleeping_wrist_temperature": "skin_temperature"}


def _list(names) -> str:
    return ", ".join(f"'{n}'" for n in names)


def _json(names) -> str:
    return "'[" + ", ".join(f'"{n}"' for n in names) + "]'"


# The day a night belongs to, in the offset it was recorded in: one ending in the evening counts toward the next morning.
NIGHT = "date(substr(coalesce(o.ended_at, o.started_at), 1, 19), '+6 hours')"
SAME_CASE = " ".join(f"WHEN '{k}' THEN '{v}'" for k, v in SAME.items())

DAILY = f"""
CREATE VIEW IF NOT EXISTS daily AS
WITH priority AS (
  SELECT coalesce((SELECT value FROM settings WHERE id = 'source_priority'), '{{}}') AS p),
ranks AS (
  SELECT code, source, CASE WHEN source IS NULL THEN 0 ELSE 1 + coalesce(
    (SELECT key FROM json_each(list) WHERE value = source), json_array_length(list)) END AS n
  FROM (SELECT k.code, k.source, coalesce(json_extract(p, '$.codes.' || k.code),
                                          nullif(json_extract(p, '$.default'), '[]'), {_json(DEFAULT_PRIORITY)}) AS list
        FROM (SELECT DISTINCT code, source FROM observations) k, priority)),
naps AS (
  SELECT id FROM source_records WHERE source = 'whoop' AND source_type = 'sleep' AND json_extract(raw, '$.nap')),
readings AS (
  SELECT o.id, o.code, o.std_value, o.std_unit, o.text, o.start_ms, o.end_ms, o.source, r.n,
    CASE WHEN o.code IN ({_list((*OVERNIGHT, *ASLEEP, 'sleep_stage'))}) THEN {NIGHT} ELSE o.local_date END AS date,
    CASE WHEN o.code = 'sleep_stage' THEN coalesce(
      (SELECT json_extract(raw, '$.device') FROM source_records WHERE id = o.source_record_id), '') END AS device
  FROM observations o JOIN ranks r ON r.code = o.code AND r.source IS o.source
  WHERE o.source_record_id IS NULL OR o.source_record_id NOT IN naps),
totals AS (
  SELECT date, CASE WHEN code IN ({_list(ASLEEP)}) THEN 'asleep' ELSE code END AS code,
    std_value AS value, CASE WHEN code IN ({_list(ASLEEP)}) THEN 's' ELSE std_unit END AS unit, n, source, start_ms,
    id
  FROM readings WHERE std_value IS NOT NULL AND code != 'sleep_stage'),
stages AS (
  SELECT date, n, source, max(seconds) AS value, min(start_ms) AS start_ms, min(id) AS id FROM (
    SELECT date, n, source, device, sum(end_ms - start_ms) / 1000.0 AS seconds, min(start_ms) AS start_ms,
      min(id) AS id
    FROM readings WHERE code = 'sleep_stage' AND text IN ({_list(ASLEEP_STAGES)}) AND end_ms IS NOT NULL
    GROUP BY date, n, source, device)
  GROUP BY date, n, source),
candidates AS (
  SELECT * FROM totals
  UNION ALL
  SELECT s.date, 'asleep', s.value, 's', s.n, s.source, s.start_ms, s.id FROM stages s
  WHERE NOT EXISTS (SELECT 1 FROM totals t WHERE t.date = s.date AND t.code = 'asleep' AND t.n = s.n
                    AND t.source IS s.source)),
per_source AS (
  SELECT date, code, CASE code {SAME_CASE} ELSE code END AS grp, printf('%06d', n) || coalesce(source, '') AS pick,
    unit, source, sum(value) AS total, avg(value) AS mean, value AS latest, max(printf('%015d', start_ms) || id)
  FROM candidates GROUP BY date, code, n, source),
ranked AS (SELECT *, min(pick) OVER (PARTITION BY date, grp) AS best FROM per_source)
SELECT date, code, CASE WHEN code = 'asleep' THEN total WHEN code IN ({_list(MEAN)}) THEN mean ELSE latest END AS value,
  unit, source
FROM ranked WHERE pick = best;"""

EXERCISE_PROGRESS = """
CREATE VIEW IF NOT EXISTS exercise_progress AS
SELECT s.local_date AS date, s.activity_id, a.name AS activity_name, s.location_id, count(*) AS sets,
  sum(s.reps) AS total_reps, max(s.reps) AS max_reps, max(s.load_kg) AS top_load_kg,
  sum(s.reps * s.load_kg) AS volume_kg,
  max(CASE WHEN s.reps BETWEEN 1 AND 12 THEN s.load_kg * (1 + s.reps / 30.0) END) AS best_e1rm_kg,
  avg(s.rpe) AS avg_rpe
FROM strength_sets s LEFT JOIN activities a ON a.id = s.activity_id
WHERE s.reps IS NOT NULL OR s.load_kg IS NOT NULL
GROUP BY s.local_date, s.activity_id, s.location_id;"""

WEEKLY_VOLUME_BY_MUSCLE = """
CREATE VIEW IF NOT EXISTS weekly_volume_by_muscle AS
SELECT date(s.local_date, '-6 days', 'weekday 1') AS week_start, m.value AS muscle,
  sum(r.role = 'main') AS main_sets, sum(r.role = 'synergists') AS synergist_sets,
  sum(CASE WHEN r.role = 'main' THEN s.reps * s.load_kg END) AS main_volume_kg
FROM strength_sets s JOIN activities a ON a.id = s.activity_id
JOIN (SELECT 'main' AS role UNION ALL SELECT 'synergists') r
JOIN json_each(a.targets, '$.' || r.role) m
GROUP BY week_start, muscle;"""

VIEWS = {"daily": DAILY, "exercise_progress": EXERCISE_PROGRESS, "weekly_volume_by_muscle": WEEKLY_VOLUME_BY_MUSCLE}
