//! Analysis views over the derived tables: strength sets and how they went against the plan, a day's values, each
//! exercise's progress, and weekly volume per muscle.

/// Each view by name; one reads only those before it.
pub(crate) const VIEWS: [(&str, &str); 5] = [
    ("strength_sets", STRENGTH_SETS),
    ("plan_vs_actual", PLAN_VS_ACTUAL),
    ("daily", DAILY),
    ("exercise_progress", EXERCISE_PROGRESS),
    ("weekly_volume_by_muscle", WEEKLY_VOLUME_BY_MUSCLE),
];

const STRENGTH_SETS: &str = r#"
CREATE VIEW IF NOT EXISTS strength_sets AS
SELECT s.*, s.reps * s.load_kg
  * CASE WHEN a.load_type IN ('dumbbell', 'kettlebell')
      AND NOT EXISTS (SELECT 1 FROM json_each(a.tags) WHERE value = 'one_weight') THEN 2 ELSE 1 END
  * CASE WHEN coalesce(s.side, 'both') = 'both'
      AND EXISTS (SELECT 1 FROM json_each(a.tags) WHERE value = 'unilateral') THEN 2 ELSE 1 END AS volume_kg
FROM (SELECT e.id, e.activity_id, e.session_id, e.local_date, e.started_at, e.round, e.side, e.warmup,
    coalesce(e.location_id, s.location_id) AS location_id,
    (SELECT value FROM metrics WHERE owner_kind = 'effort' AND owner_id = e.id AND part_id = '' AND code = 'reps') AS reps,
    (SELECT std_value FROM metrics WHERE owner_kind = 'effort' AND owner_id = e.id AND part_id = '' AND code = 'load')
      AS load_kg,
    (SELECT value FROM metrics WHERE owner_kind = 'effort' AND owner_id = e.id AND part_id = '' AND code = 'rir') AS rir,
    (SELECT value FROM metrics WHERE owner_kind = 'effort' AND owner_id = e.id AND part_id = '' AND code = 'rpe') AS rpe
  FROM efforts e LEFT JOIN sessions s ON s.id = e.session_id) s
LEFT JOIN activities a ON a.id = s.activity_id;"#;

const PLAN_VS_ACTUAL: &str = r#"
CREATE VIEW IF NOT EXISTS plan_vs_actual AS
SELECT e.id AS effort_id, e.planned_session_id, e.planned_effort_id, e.activity_id, e.round, e.local_date,
  t.value AS target_reps, t.min AS target_reps_min, t.max AS target_reps_max,
  l.std_value AS target_load_kg, l.std_min AS target_load_kg_min, l.std_max AS target_load_kg_max,
  a.reps AS actual_reps, a.load_kg AS actual_load_kg, a.rir AS actual_rir,
  coalesce(re.std_value, rb.std_value) AS target_rest_s,
  (SELECT std_value FROM metrics WHERE owner_kind = 'effort' AND owner_id = e.id AND part_id = '' AND code = 'rest')
    AS actual_rest_s
FROM efforts e JOIN strength_sets a ON a.id = e.id
LEFT JOIN planned_efforts pe ON pe.planned_session_id = e.planned_session_id AND pe.id = e.planned_effort_id
  AND pe.activity_id = e.activity_id
LEFT JOIN metrics t ON t.owner_kind = 'planned_session' AND t.owner_id = e.planned_session_id
  AND t.part_id = pe.id AND t.code = 'reps'
LEFT JOIN metrics l ON l.owner_kind = 'planned_session' AND l.owner_id = e.planned_session_id
  AND l.part_id = pe.id AND l.code = 'load'
LEFT JOIN metrics re ON re.owner_kind = 'planned_session' AND re.owner_id = e.planned_session_id
  AND re.part_id = pe.id AND re.code = 'rest'
LEFT JOIN metrics rb ON rb.owner_kind = 'planned_session' AND rb.owner_id = e.planned_session_id
  AND rb.part_id = pe.block_id AND rb.code = 'rest'
WHERE e.planned_effort_id IS NOT NULL;"#;

const DAILY: &str = r#"
CREATE VIEW IF NOT EXISTS daily AS
WITH woke(code) AS (VALUES ('sleeping_wrist_temperature'), ('sleep_stage'), ('whoop_strain')),
slept(code) AS (
  VALUES ('sleep_light_duration'), ('sleep_deep_duration'), ('sleep_rem_duration'), ('sleep_awake_duration')),
priority AS (
  SELECT coalesce((SELECT value FROM settings WHERE id = 'source_priority'), '{}') AS p),
ranks AS (
  SELECT code, source, CASE WHEN source IS NULL THEN 0 ELSE 1 + coalesce(
    (SELECT key FROM json_each(list) WHERE value = source), json_array_length(list)) END AS n
  FROM (SELECT k.code, k.source, coalesce(json_extract(p, '$.codes.' || k.code),
                                          nullif(json_extract(p, '$.default'), '[]'), '["whoop", "apple_health"]') AS list
        FROM (SELECT DISTINCT code, source FROM observations) k, priority)),
naps AS (
  SELECT id FROM source_records WHERE source = 'whoop' AND source_type = 'sleep' AND json_extract(raw, '$.nap')),
readings AS (
  SELECT o.id, o.code, o.std_value, o.std_unit, o.text, o.start_ms, o.end_ms, o.source, r.n,
    CASE WHEN o.code IN (SELECT code FROM woke) THEN date(substr(coalesce(o.ended_at, o.started_at), 1, 19), '+6 hours')
      WHEN o.code IN (SELECT code FROM slept) THEN date(substr(coalesce(o.ended_at, o.started_at), 1, 19))
      ELSE o.local_date END AS date,
    CASE WHEN o.code = 'sleep_stage' THEN coalesce(
      (SELECT json_extract(raw, '$.device') FROM source_records WHERE id = o.source_record_id), '') END AS device
  FROM observations o JOIN ranks r ON r.code = o.code AND r.source IS o.source
  WHERE o.source_record_id IS NULL OR o.source_record_id NOT IN naps),
totals AS (
  SELECT date, CASE WHEN code IN ('sleep_light_duration', 'sleep_deep_duration', 'sleep_rem_duration') THEN 'asleep' ELSE code END AS code,
    std_value AS value, CASE WHEN code IN ('sleep_light_duration', 'sleep_deep_duration', 'sleep_rem_duration') THEN 's' ELSE std_unit END AS unit, n, source, start_ms,
    id
  FROM readings WHERE std_value IS NOT NULL AND code != 'sleep_stage'),
stages AS (
  SELECT date, n, source, max(seconds) AS value, min(start_ms) AS start_ms, min(id) AS id FROM (
    SELECT date, n, source, device, sum(end_ms - start_ms) / 1000.0 AS seconds, min(start_ms) AS start_ms,
      min(id) AS id
    FROM readings WHERE code = 'sleep_stage' AND text IN ('asleep_unspecified', 'asleep_core', 'asleep_deep', 'asleep_rem') AND end_ms IS NOT NULL
    GROUP BY date, n, source, device)
  GROUP BY date, n, source),
candidates AS (
  SELECT * FROM totals
  UNION ALL
  SELECT s.date, 'asleep', s.value, 's', s.n, s.source, s.start_ms, s.id FROM stages s
  WHERE NOT EXISTS (SELECT 1 FROM totals t WHERE t.date = s.date AND t.code = 'asleep' AND t.n = s.n
                    AND t.source IS s.source)),
per_source AS (
  SELECT date, code, CASE code WHEN 'hrv_sdnn' THEN 'hrv' WHEN 'hrv_rmssd' THEN 'hrv' WHEN 'sleeping_wrist_temperature' THEN 'skin_temperature' ELSE code END AS grp, printf('%06d', n) || coalesce(source, '') AS pick,
    unit, source, sum(value) AS total, avg(value) AS mean, value AS latest, max(printf('%015d', start_ms) || id)
  FROM candidates GROUP BY date, code, n, source),
ranked AS (SELECT *, min(pick) OVER (PARTITION BY date, grp) AS best FROM per_source)
SELECT date, code, CASE WHEN code = 'asleep' THEN total WHEN code IN ('walking_speed', 'walking_step_length', 'walking_double_support_percentage', 'walking_asymmetry_percentage', 'walking_steadiness', 'six_minute_walk_test_distance', 'stair_ascent_speed', 'stair_descent_speed', 'blood_pressure_systolic', 'blood_pressure_diastolic', 'blood_glucose', 'body_temperature', 'heart_rate_recovery_one_minute') THEN mean ELSE latest END AS value,
  unit, source
FROM ranked WHERE pick = best;"#;

const EXERCISE_PROGRESS: &str = r#"
CREATE VIEW IF NOT EXISTS exercise_progress AS
SELECT s.local_date, s.activity_id, a.name AS activity_name, s.location_id, count(*) AS sets,
  sum(s.reps) AS total_reps, max(s.reps) AS max_reps, max(s.load_kg) AS max_load_kg,
  sum(s.volume_kg) AS volume_kg,
  max(CASE WHEN s.reps BETWEEN 1 AND 12 THEN s.load_kg * (1 + s.reps / 30.0) END) AS max_e1rm_kg,
  avg(s.rpe) AS avg_rpe
FROM strength_sets s LEFT JOIN activities a ON a.id = s.activity_id
WHERE s.warmup IS NULL AND (s.reps IS NOT NULL OR s.load_kg IS NOT NULL)
GROUP BY s.local_date, s.activity_id, s.location_id;"#;

const WEEKLY_VOLUME_BY_MUSCLE: &str = r#"
CREATE VIEW IF NOT EXISTS weekly_volume_by_muscle AS
SELECT date(s.local_date, '-6 days', 'weekday 1') AS week_start, m.value AS muscle,
  sum(r.role = 'main') AS main_sets, sum(r.role = 'synergists') AS synergist_sets,
  sum(CASE WHEN r.role = 'main' THEN s.volume_kg END) AS main_volume_kg
FROM strength_sets s JOIN activities a ON a.id = s.activity_id
JOIN (SELECT 'main' AS role UNION ALL SELECT 'synergists') r
JOIN json_each(a.targets, '$.' || r.role) m
WHERE s.warmup IS NULL
GROUP BY week_start, muscle;"#;
