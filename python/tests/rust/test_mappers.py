"""Differential tests: the Rust source mappers against the Python ones, on raw payloads of each source."""

import json

import pytest
from hypothesis import assume, given, settings
from hypothesis import strategies as st

from byobot.core import mappers

from rust.test_contract import numbers

rust = pytest.importorskip("byobot_core")

times = st.builds("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{}{}".format, st.integers(1900, 2100), st.integers(1, 12),
                  st.integers(1, 28), st.integers(0, 23), st.integers(0, 59), st.integers(0, 59),
                  st.sampled_from(["", ".5", ".123", ".999999"]),
                  st.sampled_from(["Z", "+00:00", "-00:00", "-05:00", "+05:30", "+14:00"])) | \
    st.sampled_from(["2026-11-22T10:00:00", "2026-11-22 10:00:00Z", "2026-11-22T10:00:00.1234567Z", "20261122T100000Z",
                     "2026-11-22T10:00:00Z\n", "2026-11-22T10:00:00+0500"])
offsets = st.sampled_from(["-05:00", "+05:30", "+00:00", "-00:00", "+23:59", "+05:99", "+24:00", "-23:99", "05:00",
                           "+5:00", "Z", ""])
junk = st.none() | st.booleans() | numbers | st.text(max_size=8) | st.sampled_from([[], [1], {}, {"a": 1}])
values = numbers | st.booleans() | st.none() | junk


def weighted(*choices):
    """One of the (weight, strategy) choices, drawn in proportion to its weight."""
    return st.sampled_from([s for w, s in choices for _ in range(w)]).flatmap(lambda s: s)


def maybe(strategy):
    """Mostly `strategy`, sometimes junk."""
    return weighted((6, strategy), (1, junk))


def raw(fields, optional=None):
    """A raw dict, mostly with all of `fields`, sometimes only some of them or not a dict at all."""
    every = {**fields, **(optional or {})}
    whole = st.fixed_dictionaries({k: maybe(v) for k, v in fields.items()},
                                  optional={k: maybe(v) for k, v in (optional or {}).items()})
    return weighted((6, whole), (1, st.fixed_dictionaries({}, optional=every)), (1, junk))


scores = raw({"stage_summary": raw({k: values for k in mappers.STAGES})}, {k: values for k in (
    "sleep_performance_percentage", "respiratory_rate", "recovery_score", "resting_heart_rate", "hrv_rmssd_milli",
    "spo2_percentage", "skin_temp_celsius", "strain", "average_heart_rate", "max_heart_rate", "distance_meter",
    "kilojoule")})
whoop = raw({"start": times, "end": times, "created_at": times, "score_state": st.just("SCORED"), "score": scores},
            {"timezone_offset": offsets, "sleep_id": st.sampled_from(["s1", 1, 1.5, True, [1], None]),
             "updated_at": times,
             "sport_name": st.sampled_from([*mappers.SPORTS, "cycling", "ice_hockey", "rock--climbing_", "-", ""])})
health = raw({"type": st.sampled_from([*mappers.codes(), "HKWorkoutTypeIdentifier", "HKUnknown"]), "start": times,
              "value": numbers | st.sampled_from([*mappers.HEALTH_ACTIVITIES, "asleepREM", "inBed", "ABc", "aBCd",
                                                  "crossTraining", "x9Yz", "Élan", "ok", ""])},
             {"unit": st.sampled_from([*mappers.UNITS, "kg", "%", ""]), "end": times, "modified_at": times,
              "raw": raw({}, {k: numbers for k in ("duration_s", "distance_m", "heart_rate_avg_bpm",
                                                   "heart_rate_max_bpm", "energy_kcal")} | {"modified_at": times})})
payloads = weighted(
    (4, st.tuples(st.just("whoop"), st.sampled_from(["sleep", "recovery", "cycle", "workout"]), whoop)),
    (3, st.tuples(st.just("apple_health"), st.sampled_from(["quantity_sample", "category_sample", "workout"]), health)),
    (1, st.tuples(st.sampled_from(["whoop", "hume"]), st.sampled_from(["body", "weight"]), whoop | health)),
).map(lambda t: {"source": t[0], "source_type": t[1], "source_id": "r1", "raw": t[2]})
sleeps = st.lists(st.tuples(st.just("sleep"), st.sampled_from(["s1", "1", "True", "1.5", "[1]"]), whoop), max_size=3)


def python(payload, related):
    found = {(t, i): r for t, i, r in reversed(related)}
    try:
        out = mappers.read(payload, lambda t, i: found.get((t, i)))
    except (KeyError, TypeError, ValueError, AttributeError):
        return None
    except OverflowError:  # Python's float overflow, an open question
        assume(False)
    return json.loads(json.dumps(out))


@settings(max_examples=2000, deadline=None)
@given(payloads, sleeps)
def test_a_raw_payload_reads_as_python_reads_it(payload, related):
    expected = python(payload, related)
    got = rust.read(json.dumps(payload), [(t, i, json.dumps(r)) for t, i, r in related])
    assert (json.loads(got) if got else None) == expected


@settings(max_examples=500, deadline=None)
@given(payloads)
def test_revisions_are_ordered_as_python_orders_them(payload):
    event = {"id": "e1", "payload": payload}
    assert rust.revised(json.dumps(payload)) == mappers.revised(payload)
    assert tuple(rust.revision_order(json.dumps(event))) == mappers.revision_order(event)
