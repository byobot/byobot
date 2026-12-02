"""A compact digest of recent training and recovery, so an agent can coach without writing SQL."""

from __future__ import annotations

import json
from collections import defaultdict
from datetime import date, timedelta

from byobot.core.store import Store
from byobot.reads import occurrence_items


def readable_seconds(seconds: float) -> str:
    """45 s, 1 min 30 s, 38 min, 1 h 12 min. Seconds only show under ten minutes."""
    if seconds < 60:
        return f"{round(seconds)} s"
    if seconds < 600:
        m, s = divmod(round(seconds), 60)
        return f"{m} min {s} s" if s else f"{m} min"
    h, m = divmod(round(seconds / 60), 60)
    return f"{h} h {m} min" if h and m else f"{h} h" if h else f"{m} min"


def _compact(rows: list[dict]) -> dict:
    out = {}
    for m in rows:
        value = m["text"] if m.get("text") is not None else m.get("value")
        if value is None and (m.get("min") is not None or m.get("max") is not None):
            value = f"{m.get('min') if m.get('min') is not None else ''}-{m.get('max') if m.get('max') is not None else ''}"
        if m.get("unit") == "s" and isinstance(value, (int, float)):
            out[m["code"]] = readable_seconds(value)
        else:
            out[m["code"]] = f"{_round(value)} {m['unit']}" if m.get("unit") else _round(value)
    return out


def _round(x):
    return int(x) if isinstance(x, float) and x.is_integer() else x


# Code -> the unit a review shows it in, as the registry spells units, and the factor from the code's own unit.
RECOVERY = {"whoop_recovery_score": ("%", 1), "hrv_rmssd": ("ms", 1), "hrv_sdnn": ("ms", 1),
            "resting_heart_rate": ("/min", 1), "whoop_sleep_performance": ("%", 1), "whoop_strain": (None, 1),
            "skin_temperature": ("Cel", 1), "sleeping_wrist_temperature": ("Cel", 1),
            "respiratory_rate": ("/min", 1), "oxygen_saturation": ("%", 1)}
BODY = {"body_mass": ("kg", 1), "body_fat_percentage": ("%", 1), "lean_body_mass": ("kg", 1),
        "vo2_max": ("mL/(kg.min)", 1), "body_mass_index": ("kg/m2", 1), "waist_circumference": ("cm", 100),
        "height": ("cm", 100)}
ACTIVITY = {"step_count": (None, 1), "distance_walking_running": ("km", 0.001), "distance_cycling": ("km", 0.001),
            "distance_swimming": ("km", 0.001), "flights_climbed": (None, 1), "active_energy": ("kcal", 1),
            "basal_energy": ("kcal", 1), "exercise_time": ("min", 1 / 60), "stand_time": ("min", 1 / 60),
            "heart_rate": ("/min", 1), "walking_heart_rate_average": ("/min", 1),
            "heart_rate_recovery_one_minute": ("/min", 1)}
MOBILITY = {"walking_speed": ("km/h", 3.6), "walking_step_length": ("cm", 100),
            "walking_double_support_percentage": ("%", 1), "walking_asymmetry_percentage": ("%", 1),
            "walking_steadiness": ("%", 1), "six_minute_walk_test_distance": ("m", 1),
            "stair_ascent_speed": ("km/h", 3.6), "stair_descent_speed": ("km/h", 3.6)}
VITALS = {"blood_pressure_systolic": ("mm[Hg]", 1), "blood_pressure_diastolic": ("mm[Hg]", 1),
          "blood_glucose": ("mg/dL", 1), "body_temperature": ("Cel", 1)}
KEYS = {**RECOVERY, **BODY, **ACTIVITY, **MOBILITY, **VITALS}
ASLEEP_KEY = "asleep"  # time asleep in a night, from its stages, in hours
UNITS = {**{k: unit for k, (unit, _) in KEYS.items()}, ASLEEP_KEY: "h"}


def _daily(store: Store, first: str, last: str) -> dict[str, dict]:
    """Each day's values by code, from the daily view: each from one source, yours first."""
    days: dict[str, dict] = defaultdict(dict)
    for r in store.rows("SELECT date, code, value FROM daily WHERE date >= ? AND date <= ? AND value IS NOT NULL",
                        [first, last]):
        if r["code"] == ASLEEP_KEY:
            days[r["date"]][ASLEEP_KEY] = r["value"] / 3600
        elif r["code"] in KEYS:
            days[r["date"]][r["code"]] = r["value"] * KEYS[r["code"]][1]
    return days


def _by_day(days: dict[str, dict], keys: set[str], first: str, last: str) -> list[dict]:
    out = []
    for d in sorted(days):
        values = {k: {"value": round(v, 1), **({"unit": UNITS[k]} if UNITS[k] else {})}
                  for k, v in sorted(days[d].items()) if k in keys}
        if values and first <= d <= last:
            out.append({"date": d, **values})
    return out


def _metric_rows(store: Store, kind: str, rid: str) -> list[dict]:
    return store.rows("SELECT code, value, min, max, text, unit FROM metrics WHERE owner_kind = ? AND owner_id = ?"
                      " AND part_id = '' ORDER BY code", (kind, rid))


def _exercises(store: Store, first: str, last: str) -> tuple[list[dict], dict[str, dict]]:
    """Each activity's sets by location, most often done first, and the sets each muscle got each week."""
    targets = {r["id"]: json.loads(r["targets"]) if r["targets"] else {}
               for r in store.rows("SELECT id, targets FROM activities")}
    efforts = store.rows(
        "SELECT e.id, e.activity_id, e.local_date, e.side, coalesce(e.location_id, s.location_id) AS location_id"
        " FROM efforts e LEFT JOIN sessions s ON s.id = e.session_id"
        " WHERE e.local_date >= ? AND e.local_date <= ? ORDER BY e.start_ms, e.id", [first, last])

    occasions: dict[tuple, dict] = {}
    weekly: dict[str, dict] = defaultdict(lambda: defaultdict(lambda: {"main": 0, "synergist": 0}))
    for e in efforts:
        day = e["local_date"]
        sets = occasions.setdefault((e["activity_id"], e["location_id"]), {}).setdefault(day, [])
        entry = _compact(_metric_rows(store, "effort", e["id"]))
        if e["side"]:
            entry["side"] = e["side"]
        sets.append(entry)
        week = (date.fromisoformat(day) - timedelta(days=date.fromisoformat(day).weekday())).isoformat()
        for role, key in (("main", "main"), ("synergists", "synergist")):
            for muscle in targets.get(e["activity_id"], {}).get(role, []):
                weekly[week][muscle][key] += 1

    exercises = []
    for (activity_id, location_id), days in sorted(occasions.items(), key=lambda kv: -len(kv[1])):
        recent = sorted(days)[-2:]
        exercises.append({"activity_id": activity_id, "location_id": location_id, "days_done": len(days),
                          "recent": [{"date": d, "sets": days[d]} for d in recent]})
    return exercises, weekly


def _workouts(store: Store, first: str, last: str) -> list[dict]:
    workouts = []
    for o in store.rows("SELECT * FROM occurrences WHERE local_date >= ? AND local_date <= ? ORDER BY start_ms, id",
                        [first, last]):
        items = occurrence_items(store, o["id"])
        mine = [i["id"] for i in items if i["kind"] == "session"]
        session = store.rows("SELECT location_id, planned_session_id FROM sessions WHERE id = ?", mine[:1]) if mine \
            else []
        entry = {"date": o["local_date"], "name": o["name"], **(session[0] if session else {})}
        if mine:
            entry["sets"] = store.rows("SELECT count(*) AS n FROM efforts WHERE session_id = ?", mine[:1])[0]["n"]
        found = _compact(store.rows("SELECT code, value, NULL AS min, NULL AS max, text, unit FROM occurrence_metrics"
                                    " WHERE occurrence_id = ? ORDER BY code", [o["id"]]))
        if found:
            entry["metrics"] = found
        from_sources = sorted({i["source"] for i in items if i["source"]})
        if from_sources:
            entry["sources"] = from_sources
        workouts.append(entry)
    return workouts


def _adherence(store: Store, first: str, last: str) -> tuple[dict, list[dict]]:
    """How many planned sessions before ``last`` were done, and the planned sessions from ``first`` on."""
    done = {r["p"] for r in store.rows("SELECT planned_session_id AS p FROM sessions WHERE planned_session_id IS NOT NULL"
                                       " UNION SELECT planned_session_id FROM efforts WHERE planned_session_id IS NOT NULL")}
    planned = store.rows("SELECT id, scheduled_on, name, plan_id, location_id, status FROM planned_sessions"
                         " WHERE scheduled_on >= ? ORDER BY scheduled_on, id", [first])
    past = [p for p in planned if p["scheduled_on"] < last and p["status"] not in ("skipped", "cancelled")]
    adherence = {
        "planned": len(past),
        "done": sum(p["id"] in done for p in past),
        "missed": [{k: p[k] for k in ("id", "scheduled_on", "name")} for p in past if p["id"] not in done],
    }
    return adherence, planned


def review(store: Store, weeks: int, until: str | None = None) -> dict:
    end = date.fromisoformat(until) if until else date.today()
    start = end - timedelta(weeks=weeks)
    first, last = start.isoformat(), end.isoformat()
    exercises, weekly = _exercises(store, first, last)
    workouts = _workouts(store, first, last)
    adherence, planned = _adherence(store, first, last)
    daily = _daily(store, first, last)
    return {
        "from": first,
        "to": last,
        "sessions": workouts,
        "plan_adherence": adherence,
        "exercises": exercises,
        "weekly_sets_per_muscle": {w: dict(sorted(m.items())) for w, m in sorted(weekly.items())},
        "recovery": _by_day(daily, {*RECOVERY, ASLEEP_KEY}, first, last),
        "body": _by_day(daily, set(BODY), first, last),
        "activity": _by_day(daily, set(ACTIVITY), first, last),
        "mobility": _by_day(daily, set(MOBILITY), first, last),
        "vitals": _by_day(daily, set(VITALS), first, last),
        "upcoming": [p for p in planned if p["scheduled_on"] >= last],
    }
