"""Differential tests: what a phone may push to the Rust core, and the plan it reads back, against the Python core."""

import copy
import json
import subprocess
import sys

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

from byobot.core import commands, hlc, relay

from helpers import ME, PHONE
from rust.test_store import logbook, raised, reason, stores

rust = pytest.importorskip("byobot_core")

RECORDS = {
    "effort": [f"019dd000-0000-7000-8000-{i:012x}" for i in range(3)],
    "session": ["019dd100-0000-7000-8000-000000000001"],
    "plan": ["019dd200-0000-7000-8000-000000000001"],
    "location": ["example_gym", "example_park"],
    "setting": ["home_zone", "not_a_setting"],
    "note": ["019dd300-0000-7000-8000-000000000001"],
    "source_record": ["019dd400-0000-7000-8000-000000000001"],
}
PAYLOADS = {
    "effort": {"activity_id": "barbell_back_squat", "time": {"start": "2026-11-23T07:40:00-05:00"}},
    "session": {"time": {"start": "2026-11-23T07:30:00-05:00"}},
    "plan": {"name": "Strength", "starts_on": "2026-11-01"},
    "location": {"name": "Example gym"},
    "setting": {"value": "America/New_York"},
    "note": {"text": "felt strong"},
    "source_record": {},
}
SEEDED = [
    {"kind": "location", "id": "example_gym", "payload": {"name": "Example gym"}},
    {"kind": "location", "id": "example_park", "payload": {"name": "Example park"}},
    {"kind": "planned_session", "payload": {"scheduled_on": "2026-11-24", "name": "Legs", "blocks": [
        {"efforts": [{"activity_id": "goblet_squat"}]}]}},
    {"kind": "effort", "payload": {"activity_id": "hack_squat", "time": {"start": "2026-10-20T07:40:00Z"}}},
]


REFUSALS = ("events must be authored by the paired device that pushes them",
            "events must be authored by the paired device's user", "a phone writes only what a person writes",
            "a newer byobot wrote this record; update the app to change it", "this id was erased; choose another")


def said(text):
    """A refusal, less the wording of a schema error, which the two cores phrase differently."""
    return text if text in REFUSALS else reason(text)


def answered(answer):
    for r in (r for k in ("results", "rejected") if isinstance((answer or {}).get(k), list) for r in answer[k]):
        if "reason" in r:
            r["reason"] = said(r["reason"])
    return answer


def kept(path):
    """The logbook, with each refusal kept as `said` reads it."""
    tables = logbook(path)
    tables["rejections"] = sorted(((d, e, said(r), at) for d, e, r, at in tables["rejections"]), key=repr)
    return tables


@st.composite
def events(draw, n):
    """A phone's push, mostly well formed, with ids, prevs and authors gone wrong now and then."""
    out = []
    for i in range(n):
        kind = draw(st.sampled_from(list(RECORDS)))
        op = draw(st.sampled_from(["put", "put", "put", "retract", "erase"]))
        event = {"id": f"019de000-0000-7000-8000-{i:012x}", "schema_version": 1,
                 "record": {"kind": kind, "id": draw(st.sampled_from(RECORDS[kind]))}, "op": op,
                 "hlc": hlc.format((1764000000000 + 1000 * i, 0)), "ts": "2026-11-23T08:00:00-05:00",
                 "device_id": PHONE, "actor": ME, "prev": [], "payload": PAYLOADS[kind] if op == "put" else {}}
        if op == "put":
            event["kind_version"] = draw(st.sampled_from([1, 1, 2]))
        earlier = [e["id"] for e in out if isinstance(e, dict) and e.get("record") == event["record"]]
        if earlier and draw(st.integers(0, 3)):
            event["prev"] = [draw(st.sampled_from(earlier))]
        flaw = draw(st.sampled_from([None] * 8 + ["device", "actor", "loose actor", "redacted", "id again",
                                                  "bad id", "no record", "payload"]))
        if flaw == "device":
            event["device_id"] = "another-device"
        elif flaw == "actor":
            event["actor"] = {"kind": "agent", "id": "example-agent"}
        elif flaw == "loose actor":
            event["actor"] = {"id": "me", "kind": "human"}
        elif flaw == "redacted":
            event["redacted_by"] = event["id"]
        elif flaw == "id again" and out:
            event["id"] = draw(st.sampled_from([e["id"] for e in out if isinstance(e, dict)] or [event["id"]]))
        elif flaw == "bad id":
            event["id"] = draw(st.sampled_from(["bad id\n", "x" * 200, 5]))
        elif flaw == "no record":
            event["record"] = draw(st.sampled_from([None, {"kind": 1, "id": "x"}, {"kind": "effort"}]))
        elif flaw == "payload":
            event["payload"] = {"x_new_field": 1}
        sent = [e for e in out if isinstance(e, dict)]
        out.append(draw(st.sampled_from([event] * 8 + ["not an event"] + ([copy.deepcopy(sent[-1])] if sent else []))))
    return out


bodies = st.builds(lambda e, v: {"events": e, **v}, st.integers(0, 6).flatmap(events),
                   st.sampled_from([{}, {"kind_versions": {}}, {"kind_versions": {"effort": 2}},
                                    {"kind_versions": {"effort": 0}}, {"kind_versions": None}]))
seeds = st.lists(st.sampled_from(["log", "remove", "erase"]), max_size=3)
days = st.sampled_from(["2026-11-22", "2026-11-23", "20261124", "2026-W48", "2026-W48-1x", "2026-11-31",
                        "not a day", "", "2026-12-05"])


def seed(py, rs, steps):
    """The same records written on both stores by the commands."""
    for step in steps:
        if step == "log":
            on_py = lambda: commands.log(py, ME, copy.deepcopy(SEEDED))
            on_rs = lambda: rs.log(json.dumps(ME), json.dumps(SEEDED))
        else:
            on_py = lambda: getattr(commands, step)(py, ME, "location", "example_gym")
            on_rs = lambda: getattr(rs, step)(json.dumps(ME), "location", "example_gym")
        assert raised(on_rs)[1] == raised(on_py)[1]


@settings(max_examples=200, deadline=None)
@given(seeds, st.lists(bodies, min_size=1, max_size=3),
       st.lists(st.tuples(days, days, st.sampled_from([PHONE, "another-device", None])), max_size=4))
def test_a_phone_pushes_and_reads_what_it_does_on_python(tmp_path_factory, steps, pushes, windows):
    path = tmp_path_factory.mktemp("relay")
    py, rs = stores(path)
    seed(py, rs, steps)
    for body in pushes:
        expected, error = raised(lambda: relay.push_events(py, PHONE, copy.deepcopy(body)))
        got, rs_error = raised(lambda: rs.push_events(PHONE, json.dumps(body), json.dumps(ME)))
        assert (rs_error, answered(got and json.loads(got))) == (error, answered(expected))
    for start, end, device in windows:
        try:
            expected = relay.plan_window(py, start, end, device)
        except OverflowError:  # Python can't count back from the first days of year 1; Rust starts there
            continue
        assert answered(json.loads(rs.plan_window(start, end, device))) == answered(expected)
    py.close()
    assert kept(path / "rs.db") == kept(path / "py.db")


samples = st.lists(st.fixed_dictionaries({
    "source": st.sampled_from(["apple_health"] * 5 + ["whoop"]),
    "source_id": st.sampled_from(["h1", "h2"]),
    "type": st.just("HKQuantityTypeIdentifierBodyMass"),
    "start": st.just("2026-11-23T07:00:00Z"), "value": st.sampled_from([80, 80.5]), "unit": st.just("kg"),
}) | st.sampled_from([5, {}]), max_size=3)


@settings(max_examples=100, deadline=None)
@given(st.lists(st.fixed_dictionaries({}, optional={"samples": samples, "deleted": samples}) |
                st.sampled_from([None, {"samples": None}, {"samples": [{}] * (relay.MAX_BATCH + 1)}]),
                min_size=1, max_size=3))
def test_a_phone_s_samples_are_taken_as_python_takes_them(tmp_path_factory, bodies):
    path = tmp_path_factory.mktemp("samples")
    py, rs = stores(path)
    for body in bodies:
        expected, error = raised(lambda: relay.accept_samples(py, copy.deepcopy(body)))
        got, rs_error = raised(lambda: rs.accept_samples(json.dumps(body)))
        assert (rs_error, got and json.loads(got)) == (error, expected)
    py.close()
    assert logbook(path / "rs.db") == logbook(path / "py.db")



def test_a_push_stops_while_another_process_holds_the_store(tmp_path):
    _, rs = stores(tmp_path)
    hold = "import sqlite3, sys; c = sqlite3.connect(sys.argv[1]); c.execute('BEGIN IMMEDIATE'); print(); input()"
    # its own process: SQLite's locks don't reach between two copies of SQLite in one process
    with subprocess.Popen([sys.executable, "-c", hold, tmp_path / "rs.db"], stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, text=True) as other:
        other.stdout.readline()
        assert raised(lambda: rs.push_events(PHONE, json.dumps({"events": ["x"]}), json.dumps(ME)))[1] == \
            ("busy", "[]")
        other.communicate("")
