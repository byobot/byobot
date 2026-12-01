"""The analysis views, read as an agent reads them: through `query`."""

from __future__ import annotations

import pytest

from byobot.core import commands, sources
from byobot.core.query import query
from byobot.core.store import Store

from helpers import ME, Wall


def lift(activity, start, reps, kg=None, rpe=None, location="example_gym"):
    metrics = {"reps": {"value": reps}, **({"load": {"value": kg, "unit": "kg"}} if kg else {}),
               **({"rpe": {"value": rpe}} if rpe else {})}
    return {"kind": "effort", "payload": {"activity_id": activity, "location_id": location,
                                          "time": {"start": start}, "metrics": metrics}}


@pytest.fixture
def path(tmp_path):
    with Store(tmp_path / "s.db", wall=Wall()) as s:
        commands.log(s, ME, [
            {"kind": "activity", "id": "x.row", "payload": {
                "name": "Row", "targets": {"main": ["lats"], "synergists": ["biceps", "rear_delts"]}}},
            lift("x.row", "2026-03-04T10:00:00-05:00", 8, 60, rpe=7),
            lift("x.row", "2026-03-04T10:05:00-05:00", 6, 70, rpe=9),
            lift("x.row", "2026-03-04T10:10:00-05:00", 20),
            lift("x.row", "2026-03-06T10:00:00-05:00", 5, 80, location="home"),
            lift("x.row", "2026-03-09T10:00:00-05:00", 8, 62),
        ])
    return tmp_path / "s.db"


def rows(path, sql):
    return query(path, sql)["rows"]


def test_exercise_progress_is_one_row_per_activity_location_and_day(path):
    found = rows(path, "SELECT * FROM exercise_progress WHERE date = '2026-03-04'")
    assert found == [{"date": "2026-03-04", "activity_id": "x.row", "activity_name": "Row",
                      "location_id": "example_gym", "sets": 3, "total_reps": 34, "max_reps": 20,
                      "top_load_kg": 70.0, "volume_kg": 900.0, "best_e1rm_kg": 84.0, "avg_rpe": 8.0}]
    assert [r["location_id"] for r in rows(path, "SELECT * FROM exercise_progress ORDER BY date")] == \
        ["example_gym", "home", "example_gym"]


def test_weekly_volume_counts_each_set_for_every_muscle_it_works(path):
    found = rows(path, "SELECT * FROM weekly_volume_by_muscle ORDER BY week_start, muscle")
    assert found == [
        {"week_start": "2026-03-02", "muscle": "biceps", "main_sets": 0, "synergist_sets": 4, "main_volume_kg": None},
        {"week_start": "2026-03-02", "muscle": "lats", "main_sets": 4, "synergist_sets": 0, "main_volume_kg": 1300.0},
        {"week_start": "2026-03-02", "muscle": "rear_delts", "main_sets": 0, "synergist_sets": 4,
         "main_volume_kg": None},
        {"week_start": "2026-03-09", "muscle": "biceps", "main_sets": 0, "synergist_sets": 1, "main_volume_kg": None},
        {"week_start": "2026-03-09", "muscle": "lats", "main_sets": 1, "synergist_sets": 0, "main_volume_kg": 496.0},
        {"week_start": "2026-03-09", "muscle": "rear_delts", "main_sets": 0, "synergist_sets": 1,
         "main_volume_kg": None},
    ]


def test_daily_takes_each_value_from_one_source_yours_first(path):
    with Store(path, wall=Wall()) as s:
        sources.ingest_samples(s, [
            {"source": "apple_health", "source_id": f"bm{i}", "type": "HKQuantityTypeIdentifierBodyMass",
             "start": f"2026-03-0{d}T07:00:00-05:00", "end": f"2026-03-0{d}T07:00:00-05:00", "value": v, "unit": "kg"}
            for i, (d, v) in enumerate(((4, 82.0), (5, 81.6)))] + [
            {"source": "apple_health", "source_id": f"ws{i}", "type": "HKQuantityTypeIdentifierWalkingSpeed",
             "start": f"2026-03-05T{h}:00:00-05:00", "end": f"2026-03-05T{h}:00:00-05:00", "value": v, "unit": "m/s"}
            for i, (h, v) in enumerate((("09", 1.2), ("17", 1.4)))])
        commands.log(s, ME, [{"kind": "observation", "payload": {
            "code": "body_mass", "value": 81.5, "unit": "kg", "time": {"start": "2026-03-04T08:00:00-05:00"},
            "modality": "self_reported"}}])
    found = rows(path, "SELECT date, code, round(value, 2) AS value, unit, source FROM daily ORDER BY date, code")
    assert found == [
        {"date": "2026-03-04", "code": "body_mass", "value": 81.5, "unit": "kg", "source": None},
        {"date": "2026-03-05", "code": "body_mass", "value": 81.6, "unit": "kg", "source": "apple_health"},
        {"date": "2026-03-05", "code": "walking_speed", "value": 1.3, "unit": "m/s", "source": "apple_health"},
    ]
