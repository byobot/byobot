"""The eval store: three weeks of placeholder training and health data, the same every run.

Nov 2 to 20, 2026, in UTC-05:00. Squat, bench press and row on Mondays, Wednesdays and Fridays, all at example_gym
but Wednesday Nov 11 at home. A plan for every one of those days; Friday Nov 20 was missed. Apple Health gives
resting heart rate, steps, sleep and weekly weight; WHOOP gives Nov 18's sleep and recovery and a workout that is
the same as that day's session.
"""

from __future__ import annotations

from datetime import date, timedelta
from pathlib import Path

from byobot.core import commands, sources
from byobot.core.store import Store

ME = {"kind": "human", "id": "me"}
OFFSET = "-05:00"
DAYS = [date(2026, 11, 2) + timedelta(days=d) for d in range(19)]
TRAINING = [d for d in DAYS if d.weekday() in (0, 2, 4)]  # Nov 2, 4, 6, 9, 11, 13, 16, 18, 20
DONE = TRAINING[:-1]
ACTIVITIES = {
    "x.squat": {"name": "Squat", "targets": {"main": ["quads", "glutes"]}},
    "x.bench_press": {"name": "Bench Press", "targets": {"main": ["chest"], "synergists": ["triceps", "front_delts"]}},
    "x.row": {"name": "Row", "targets": {"main": ["lats"], "synergists": ["biceps"]}},
}


def uid(n: int) -> str:
    return f"01a2147e-0000-7000-8000-{n:012x}"


PLAN = uid(1)


def at(day: date, time: str) -> str:
    return f"{day.isoformat()}T{time}{OFFSET}"


def sets(i: int, day: date) -> list[tuple[str, int, float, float | None]]:
    """(activity, reps, kg, rpe) for the i-th session."""
    home = day == date(2026, 11, 11)
    squat = 60.0 if home else 100 + 2.5 * i
    bench = 60 + 1.25 * i
    row = 50 + 2.5 * (i // 2)
    out = [("x.squat", 5, squat, 7.0 + i % 2 if n == 2 else None) for n in range(3)]
    out += [("x.bench_press", 6 if (i == 6 and n == 2) else 8, bench, None) for n in range(3)]
    out += [("x.row", 10, row, None) for n in range(3)]
    return out


def sample(type_: str, source_id: str, start: str, end: str, value, unit: str | None = None, **extra) -> dict:
    s = {"source": "apple_health", "source_id": source_id, "type": f"HK{type_}", "start": start, "end": end,
         "value": value, **extra}
    return {**s, "unit": unit} if unit else s


def build(path: Path) -> Path:
    with Store(path) as s:
        records = [{"kind": "activity", "id": k, "payload": v} for k, v in ACTIVITIES.items()]
        records += [{"kind": "location", "id": "example_gym", "payload": {"name": "Example gym"}},
                    {"kind": "location", "id": "home", "payload": {"name": "Home"}},
                    {"kind": "plan", "id": PLAN, "payload": {"name": "Base block", "starts_on": "2026-11-02"}}]
        for day in TRAINING:
            records.append({"kind": "planned_session", "id": uid(100 + day.day), "payload": {
                "scheduled_on": day.isoformat(), "name": "Full body", "location_id": "example_gym",
                "links": {"part_of": {"kind": "plan", "id": PLAN}},
                "blocks": [{"id": "b", "efforts": [
                    {"id": "squat", "activity_id": "x.squat", "metrics": {"reps": {"value": 5}}},
                    {"id": "bench", "activity_id": "x.bench_press", "metrics": {"reps": {"min": 8, "max": 10}}},
                    {"id": "row", "activity_id": "x.row", "metrics": {"reps": {"value": 10}}}]}]}})
        commands.log(s, ME, records)
        for i, day in enumerate(DONE):
            sid = uid(200 + day.day)
            location = "home" if day == date(2026, 11, 11) else "example_gym"
            batch = [{"kind": "session", "id": sid, "payload": {
                "name": "Full body", "location_id": location, "time": {"start": at(day, "10:00:00"),
                                                                      "end": at(day, "11:00:00")},
                "links": {"answers": {"kind": "planned_session", "id": uid(100 + day.day)},
                          "part_of": {"kind": "plan", "id": PLAN}}}}]
            for n, (activity, reps, kg, rpe) in enumerate(sets(i, day)):
                metrics = {"reps": {"value": reps}, "load": {"value": kg, "unit": "kg"}}
                if rpe is not None:
                    metrics["rpe"] = {"value": rpe}
                part = {"x.squat": "squat", "x.bench_press": "bench", "x.row": "row"}[activity]
                batch.append({"kind": "effort", "payload": {
                    "activity_id": activity, "round": n % 3 + 1, "time": {"start": at(day, f"10:{n * 5:02d}:00")},
                    "metrics": metrics, "links": {
                        "part_of": {"kind": "session", "id": sid},
                        "answers": {"kind": "planned_session", "id": uid(100 + day.day), "part": part}}}})
            commands.log(s, ME, batch)
        health = []
        for d, day in enumerate(DAYS):
            health.append(sample("QuantityTypeIdentifierRestingHeartRate", f"rhr{d}", at(day, "08:00:00"),
                                 at(day, "08:00:00"), 52 + d % 3, "count/min"))
            health.append(sample("QuantityTypeIdentifierStepCount", f"steps{d}", at(day, "00:00:00"),
                                 at(day, "23:59:00"), 8000 + 500 * (d % 4)))
            night = day - timedelta(days=1)
            short = day == date(2026, 11, 10)
            health.append(sample("CategoryTypeIdentifierSleepAnalysis", f"core{d}",
                                 at(night if not short else day, "23:00:00" if not short else "00:00:00"),
                                 at(day, "03:00:00" if not short else "05:00:00"), "asleepCore",
                                 device="Example Watch"))
            if not short:
                health.append(sample("CategoryTypeIdentifierSleepAnalysis", f"rem{d}", at(day, "03:00:00"),
                                     at(day, "06:30:00"), "asleepREM", device="Example Watch"))
            if day.weekday() == 0:
                health.append(sample("QuantityTypeIdentifierBodyMass", f"mass{d}", at(day, "07:00:00"),
                                     at(day, "07:00:00"), 82.0 - 0.4 * (d // 7), "kg"))
        sources.ingest_samples(s, health)
        commands.log(s, ME, [{"kind": "observation", "payload": {
            "code": "body_mass", "value": 80.9, "unit": "kg", "time": {"start": at(DAYS[-1], "07:30:00")},
            "modality": "self_reported"}}])
        scored = {"updated_at": "2026-11-18T14:00:00Z", "score_state": "SCORED"}
        sources.ingest(s, "whoop", [
            ("sleep", "n18", {**scored, "id": "n18", "start": "2026-11-18T04:00:00Z", "end": "2026-11-18T11:00:00Z",
                              "timezone_offset": OFFSET, "score": {"stage_summary": {
                                  "total_light_sleep_time_milli": 10_800_000,
                                  "total_slow_wave_sleep_time_milli": 5_400_000,
                                  "total_rem_sleep_time_milli": 7_200_000}}}),
            ("recovery", "18", {**scored, "cycle_id": 18, "sleep_id": "n18", "created_at": "2026-11-18T12:00:00Z",
                                "score": {"recovery_score": 35, "resting_heart_rate": 49, "hrv_rmssd_milli": 40}}),
            ("workout", "w18", {**scored, "id": "w18", "start": "2026-11-18T15:05:00Z",
                                "end": "2026-11-18T15:55:00Z", "timezone_offset": OFFSET,
                                "sport_name": "weightlifting", "score": {"strain": 9.5}}),
        ])
    return path
