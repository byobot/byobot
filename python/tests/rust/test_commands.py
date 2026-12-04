"""Differential tests: the Rust commands, and the time reading under them, against the Python ones."""

import copy
import json
from datetime import datetime, timedelta
from zoneinfo import ZoneInfo, available_timezones

from hypothesis import assume, given, settings
from hypothesis import strategies as st

from oracle import commands
from byobot.util import ValidationFailed

from helpers import AGENT, ME
from rust.test_store import logbook, raised, stores

from byobot import byobot_core as rust

EPOCH = datetime(1970, 1, 1)
ZONES = sorted(available_timezones())
SEEDS = ["2026-03-02T10:00:00.123456+05:30", "20260302T100000,5-0530", "2026-W10-1 10Z", "2026W101T10:00:00",
         "2026-03-02", "2026-W53-7", "2020-W53-7T00", "2026-03-02T10:00+05:30:15.25"]


def read(text):
    """What Python reads: the wall time and the offset, in microseconds."""
    try:
        at = datetime.fromisoformat(text)
    except ValueError:
        return None
    offset = at.utcoffset()
    return ((at.replace(tzinfo=None) - EPOCH) // timedelta(microseconds=1),
            None if offset is None else offset // timedelta(microseconds=1))


@st.composite
def mangled(draw):
    text = list(draw(st.sampled_from(SEEDS)))
    for _ in range(draw(st.integers(1, 3))):
        i = draw(st.integers(0, len(text)))
        what = draw(st.sampled_from("0123456789-:T W+Z.,zé٣\x00"))
        edit = draw(st.sampled_from(["swap", "add", "drop"]))
        if edit == "add" or not text:
            text.insert(i, what)
        elif edit == "swap":
            text[min(i, len(text) - 1)] = what
        else:
            del text[min(i, len(text) - 1)]
    return "".join(text)


@settings(max_examples=2000)
@given(mangled() | st.text("0123456789-:T W+Z.,z", max_size=30))
def test_times_read_as_python_reads_them(text):
    assert rust.fromisoformat(text) == read(text)


def local(ts, zone):
    try:
        return commands._local(ts, zone and ZoneInfo(zone))
    except (ValidationFailed, OverflowError):  # Python overflows at the edges of time; Rust refuses
        return "out of range"


@st.composite
def near_a_change(draw, zone):
    """A time in the day before or after the zone's offset changes, if it changes in the year."""
    info = ZoneInfo(zone or "America/New_York")
    year = draw(st.sampled_from([1918, 1945, 1970, 1996, 2007, 2026, 2037, 2050]))
    days = [datetime(year, 1, 1) + timedelta(days=d) for d in range(366)]
    changes = [b for a, b in zip(days, days[1:]) if info.utcoffset(a) != info.utcoffset(b)] or days
    return draw(st.sampled_from(changes)) + timedelta(minutes=draw(st.integers(-1440, 1440)))


@st.composite
def stamps(draw):
    zone = draw(st.none() | st.sampled_from(ZONES))
    at = draw(near_a_change(zone) | st.datetimes(datetime(1, 1, 1), datetime(9999, 12, 31, 23, 59, 59)))
    text = at.isoformat(timespec=draw(st.sampled_from(["seconds", "minutes", "milliseconds", "microseconds"])))
    return text + draw(st.sampled_from(["", "Z", "z", "+05:30", "-00:00"])), zone


@settings(max_examples=1000)
@given(stamps())
def test_local_times_are_written_as_python_writes_them(stamp):
    ts, zone = stamp
    expected = local(ts, zone)
    assume(expected != "out of range" or not ts.startswith("0001-01-0"))  # Python can't count back from year 1
    try:
        got = rust.local(ts, zone) or ts
    except ValueError:
        got = "out of range"
    assert got == expected


def planned(blocks, name="Legs"):
    return {"scheduled_on": "2026-03-03", "name": name, "blocks": blocks}


activities = st.sampled_from(["barbell_back_squat", "goblet_squat", "hack_squat"])
times = st.sampled_from(["2026-03-08T02:30:00", "2026-03-02T10:00:00Z", "2026-03-02T10:00:00+01:00",
                         "2026-03-02T10:00", "0001-01-01T00:00:00Z", "not a time"])
blocks = st.lists(st.fixed_dictionaries({"efforts": st.lists(st.fixed_dictionaries({"activity_id": activities}),
                                                               min_size=1, max_size=3)}), min_size=1, max_size=3)
records = st.one_of(
    st.builds(lambda b: {"kind": "planned_session", "payload": planned(b)}, blocks),
    st.builds(lambda a, t, n: {"kind": "effort", "payload": {"activity_id": a, "time": {"start": t},
                                                           "metrics": {"reps": {"value": n}}}},
              activities, times, st.integers(1, 20)),
)
logs = st.tuples(st.just("log"), st.lists(records, min_size=1, max_size=2))
actions = st.one_of(
    logs,
    st.tuples(st.just("zone"), st.sampled_from(["America/New_York", "Asia/Kolkata"])),
    st.tuples(st.just("replan"), st.integers(0, 3), blocks, st.randoms()),
    st.tuples(st.just("edit"), st.integers(0, 3), st.sampled_from([{"name": "Push"}, {"notes": "Easy"},
                                                                    {"notes": None}, {"blocks": None}])),
    st.tuples(st.just("remove"), st.integers(0, 3)),
    st.tuples(st.just("erase"), st.integers(0, 3)),
    st.tuples(st.just("undo"), st.integers(0, 6)),
    st.tuples(st.just("resolve"), st.integers(0, 3)),
)


def run(py, rs, action, made, written):
    """One command on both stores, its outcome on each."""
    name, *args = action
    pick = (lambda i: made[i % len(made)]) if made else (lambda i: ("effort", "019cc000-0000-7000-8000-000000000000"))
    if name == "log":
        return (lambda: commands.log(py, ME, copy.deepcopy(args[0])),
                lambda: rs.log(json.dumps(ME), json.dumps(args[0])))
    if name == "zone":
        change = [{"kind": "setting", "id": "home_zone", "op": "put", "payload": {"value": args[0]}}]
        return lambda: py.write(ME, change), lambda: rs.write(json.dumps(ME), json.dumps(change))
    kind, rid = pick(args[0])
    if name == "replan":
        found = py.get(kind, rid)
        old = [x["id"] for b in (found or {}).get("payload", {}).get("blocks", []) for x in (b, *b["efforts"])]
        new = copy.deepcopy(args[1])
        for part in (x for b in new for x in (b, *b["efforts"])):
            if old and args[2].random() < .3:
                part["id"] = args[2].choice(old)
        return (lambda: commands.replan(py, AGENT, rid, planned(copy.deepcopy(new))),
                lambda: rs.replan(json.dumps(AGENT), rid, json.dumps(planned(new))))
    if name == "edit":
        return (lambda: commands.edit(py, ME, kind, rid, dict(args[1])),
                lambda: rs.edit(json.dumps(ME), kind, rid, json.dumps(args[1])))
    if name == "remove":
        return lambda: commands.remove(py, ME, kind, rid), lambda: rs.remove(json.dumps(ME), kind, rid)
    if name == "erase":
        return lambda: commands.erase(py, ME, kind, rid), lambda: rs.erase(json.dumps(ME), kind, rid)
    if name == "undo":
        event = written[args[0] % len(written)] if written else "019cc000-0000-7000-8000-000000000000"
        return lambda: commands.undo(py, ME, event), lambda: rs.undo(json.dumps(ME), event)
    return (lambda: commands.resolve(py, ME, kind, rid, "remove"),
            lambda: rs.resolve(json.dumps(ME), kind, rid, json.dumps("remove")))


def events(out):
    out = out if isinstance(out, list) else [out]
    return [e if isinstance(e, dict) else json.loads(e) for e in out]


@settings(max_examples=200, deadline=None)
@given(st.builds(lambda first, rest: [first, *rest], logs, st.lists(actions, max_size=8)))
def test_the_commands_write_what_python_writes(tmp_path_factory, steps):
    path = tmp_path_factory.mktemp("commands")
    py, rs = stores(path)
    made, written = [], []
    for action in steps:
        on_py, on_rs = run(py, rs, action, made, written)
        try:
            expected, error = raised(on_py)
        except OverflowError:  # Python crashes on a UTC time that is out of range in the home zone; Rust refuses it
            assert raised(on_rs)[1][1].endswith("is out of range")
            continue
        got, rs_error = raised(on_rs)
        assert (rs_error, got and events(got)) == (error, expected and events(expected))
        for e in events(expected or []):
            written.append(e["id"])
            if e["record"]["kind"] != "setting" and (e["record"]["kind"], e["record"]["id"]) not in made:
                made.append((e["record"]["kind"], e["record"]["id"]))
    py.close()
    assert logbook(path / "rs.db") == logbook(path / "py.db")
