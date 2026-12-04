"""Differential tests: the Rust logbook store against the Python one, fed and written the same way."""

import contextlib
import copy
import json
import sqlite3
from datetime import datetime, timedelta, timezone

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

from oracle import reducers, sources
from oracle.store import Store
from byobot.util import ByobotError

from helpers import AGENT, ME, Wall, effort, open_store, peer
from rust import test_contract, test_index

from byobot import byobot_core as rust

IDS = "019bb000-0000-7000-8000-"
EPOCH = datetime(1970, 1, 1, tzinfo=timezone.utc)
EFFORTS = [f"019cc000-0000-7000-8000-{i:012x}" for i in range(3)]
KINDS = {"Conflict": "conflict", "ValidationFailed": "invalid", "NotFound": "not_found"}


def counter(prefix=IDS):
    n = 0

    def new_id():
        nonlocal n
        n += 1
        return f"{prefix}{n:012x}"
    return new_id


def moment(at):
    """A datetime as the Rust core takes it: microseconds since the epoch and its UTC offset in minutes."""
    return (at - EPOCH) // timedelta(microseconds=1), at.utcoffset() // timedelta(minutes=1)


def rust_store(path, device_id="laptop", ids=IDS):
    """A Rust store on the same clock and ids as a Python test store."""
    wall = Wall()
    return rust.Store(str(path), lambda: moment(wall()), counter(ids), device_id)


def stores(path):
    """A Python and a Rust store of one logbook, with the same clock and ids."""
    py = open_store(path / "py.db", new_id=counter(), core=Store)
    rs = rust_store(path / "rs.db")
    rs.adopt(py.store_id, py.store_key.hex())
    return py, rs


def logbook(path):
    """Every table the store keeps, the derived ones too, and its meta."""
    with contextlib.closing(sqlite3.connect(path)) as c:
        tables = {t: sorted(c.execute(f"SELECT * FROM {t}").fetchall(), key=repr) for t in (
            "events", "records", "unprojected", "clocks", "devices", "rejections", *sorted(reducers.DERIVED))}
        return {**tables, "meta": c.execute("SELECT * FROM meta ORDER BY key").fetchall(),
                "version": c.execute("PRAGMA user_version").fetchone()}


def reason(text):
    """The reason, less the wording of a schema error, which the two cores phrase differently."""
    plain = text in ("", "not an event", "not JSON", "id reused with other content", "clock reading past 2200")
    return text if plain or text.startswith("broken rule") or text == "payload can't be read" else "schema"


def raised(call):
    try:
        return call(), None
    except ByobotError as exc:
        kind, message = KINDS[type(exc).__name__], str(exc)
    except ValueError as exc:
        kind, message = exc.args
    if kind == "invalid" and ": " in message:
        what, why = message.split(": ", 1)
        message = f"{what}: {reason(why)}"
    return None, (kind, message)


def outcomes(got):
    return [(outcome, reason(why)) for outcome, why in got]


changes = st.fixed_dictionaries({
    "kind": st.just("setting"), "id": st.just("home_zone"), "op": st.sampled_from(["put", "put", "retract", "erase"]),
}, optional={"payload": st.builds(lambda z: {"value": z}, st.sampled_from(test_index.ZONES)),
             "create": st.booleans(), "prev": st.lists(st.sampled_from([test_index.UNKNOWN, f"{IDS}{1:012x}"]),
                                                       max_size=2)}) | st.builds(
    lambda i, reps, op: {"kind": "effort", "id": i, "op": op, "payload": effort(reps)},
    st.sampled_from(EFFORTS), st.integers(1, 20), st.sampled_from(["put", "put", "retract"]))

steps = st.one_of(
    st.tuples(st.just("accept"), test_index.histories()),
    st.tuples(st.just("accept"), st.lists(test_contract.events(), max_size=3)),
    st.tuples(st.just("accept"), st.lists(st.sampled_from([c["data"] for c in test_contract.CASES]), max_size=3)),
    st.tuples(st.just("accept"), st.lists(st.sampled_from([None, 5, "x", {"id": 5}, {"id": f"{IDS}{1:012x}"}]),
                                          max_size=2)),
    st.tuples(st.just("write"), st.sampled_from([ME, AGENT]), st.lists(changes, min_size=1, max_size=3)),
)


def step(py, rs, action):
    if action[0] == "accept":
        events = action[1]
        got = py.accept_many(copy.deepcopy(events))
        assert outcomes(rs.accept_many([json.dumps(e) for e in events])) == outcomes(got)
    else:
        _, actor, written = action
        expected, error = raised(lambda: py.write(actor, copy.deepcopy(written)))
        got, rs_error = raised(lambda: [json.loads(e) for e in rs.write(json.dumps(actor), json.dumps(written))])
        assert (got, rs_error) == (expected, error)


@settings(max_examples=300, deadline=None)
@given(st.lists(steps, min_size=1, max_size=6))
def test_the_logbook_is_what_the_python_store_keeps(tmp_path_factory, actions):
    path = tmp_path_factory.mktemp("s")
    py, rs = stores(path)
    with py:
        for action in actions:
            step(py, rs, action)
        assert [json.loads(e) for e in rs.events()] == py.events()
        assert rs.hlc == py.hlc
        assert rs.export() == list(py.export())
        assert logbook(path / "rs.db") == logbook(path / "py.db")
        assert reads(rs) == reads(py)


def reads(store):
    """Everything the shell reads from a store, from either core, in the Python store's shape."""
    if isinstance(store, Store):
        return _reads(store, lambda v: v)
    return _reads(store, lambda v: json.loads(v) if isinstance(v, str) else [
        json.loads(i) if isinstance(i, str) else i for i in v] if isinstance(v, list) else v)


def _reads(s, out):
    keys = [(r["kind"], r["id"]) for r in s.rows("SELECT kind, id FROM records ORDER BY kind, id")]
    batches = [r["batch"] for r in s.rows("SELECT DISTINCT batch FROM events WHERE batch IS NOT NULL ORDER BY batch")]
    return {
        "records": out(s.records()), "efforts": out(s.records("effort")), "conflicts": out(s.conflicts()),
        "conflict": out(s.conflicts("effort", EFFORTS[0])), "newer": set(map(tuple, s.newer())),
        "erased": [tuple(e) for e in s.erased()], "clocks": out(s.clock_warnings()), "counts": dict(out(s.counts())),
        "position": s.position(), "empty": s.is_empty(), "compact": s.compact_pending(), "device": s.device_id,
        "each": [(out(s.record(k, i)), out(s.get(k, i)), out(s.history(k, i))) for k, i in keys],
        "batches": [out(s.batch(b)) for b in batches], "missing": (out(s.record("effort", "nothing")),
                                                                    out(s.get("effort", "nothing"))),
        "event": out(s.event(f"{IDS}{1:012x}")),
        "rows": s.rows("SELECT * FROM metrics WHERE owner_kind = ? AND code != ? ORDER BY owner_id, code",
                       ["effort", "rir"]),
    }


def test_rows_bind_and_give_values_as_sqlite3_does(tmp_path):
    py, rs = stores(tmp_path)
    sql = "SELECT ? AS a, ? AS b, ? AS c, ? AS d, ? AS e, ? AS f, 1.5 AS g, x'00ff' AS h, 1 AS a"
    params = [None, True, 7, 2.5, "text", b"\x01"]
    with py:
        assert rs.rows(sql, params) == py.rows(sql, params) == [
            {"a": None, "b": 1, "c": 7, "d": 2.5, "e": "text", "f": b"\x01", "g": 1.5, "h": b"\x00\xff"}]
        assert rs.rows("SELECT 1 AS n WHERE 0") == py.rows("SELECT 1 AS n WHERE 0") == []


def test_a_read_past_its_time_limit_is_interrupted(tmp_path):
    rs = rust_store(tmp_path / "rs.db")
    rs.limit_time(0.05)
    with pytest.raises(ValueError) as raised:
        rs.rows("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n) SELECT count(*) FROM n")
    assert raised.value.args == ("interrupted", "interrupted")


@settings(max_examples=150, deadline=None)
@given(test_index.imports(), st.randoms())
def test_source_imports_are_taken_in_the_same_way(tmp_path_factory, imported, random):
    path = tmp_path_factory.mktemp("s")
    py, rs = stores(path)
    with py, peer(py, path / "a.db") as a, peer(py, path / "b.db", "phone") as b:
        for at, source, records, deleted in imported:
            sources.ingest((a, b)[at], source, records, deleted)
        events = a.events() + b.events()
        random.shuffle(events)
        assert outcomes(rs.accept_many([json.dumps(e) for e in events])) == outcomes(py.accept_many(events))
        assert logbook(path / "rs.db") == logbook(path / "py.db")


def test_an_export_restores_the_same_way(tmp_path):
    with open_store(tmp_path / "source.db", new_id=counter(), core=Store) as source:
        source.write(ME, [{"kind": "setting", "id": "home_zone", "op": "put", "payload": {"value": "Europe/Paris"}},
                          {"kind": "effort", "id": EFFORTS[0], "op": "put", "payload": effort()}])
        source.write(ME, [{"kind": "effort", "id": EFFORTS[0], "op": "erase"}])
        lines = list(source.export())
    for name, given in (("whole", lines), ("cut", lines[:-1]), ("junk", ["{}"]), ("none", [])):
        py = open_store(tmp_path / f"py-{name}.db", new_id=counter(), core=Store)
        rs = rust_store(tmp_path / f"rs-{name}.db")
        with py:
            for _ in range(2):  # the second into a store no longer empty, if the first took
                expected, error = raised(lambda: py.restore(given))
                got, rs_error = raised(lambda: json.loads(rs.restore(given)))
                assert (got, rs_error) == (expected, error)
        del rs
        assert logbook(tmp_path / f"rs-{name}.db")["events"] == logbook(tmp_path / f"py-{name}.db")["events"]


def test_paired_devices_are_kept_the_same_way(tmp_path):
    py, rs = stores(tmp_path)
    with py:
        for call in (("pair", "phone", "Example iPhone", "a" * 64), ("pair", "tablet", "Example iPad", "b" * 64),
                     ("peer_for_token", "a" * 64), ("peer_for_token", "c" * 64),
                     ("note_rejections", "phone", [("e1", "broken rule: x"), ("e2", "schema"), ("e1", None)]),
                     ("unpair", "tablet"), ("unpair", "nobody"), ("peer_for_token", "b" * 64),
                     ("pair", "tablet", "Example iPad", "d" * 64)):
            name, *args = call
            expected, error = raised(lambda: getattr(py, name)(*args))
            got, rs_error = raised(lambda: getattr(rs, name)(*args))
            assert (json.loads(got) if isinstance(got, str) else got, rs_error) == (expected, error)
        assert [json.loads(p) for p in rs.peers()] == py.peers()
        assert rs.rejections("phone", 10) == [(r["id"], r["reason"]) for r in py.rejections("phone", 10)]
        assert rs.received("laptop") == py.received("laptop")
        assert logbook(tmp_path / "rs.db") == logbook(tmp_path / "py.db")


def test_a_store_from_a_newer_byobot_is_refused(tmp_path):
    with contextlib.closing(sqlite3.connect(tmp_path / "newer.db")) as c:
        c.execute("PRAGMA user_version = 7")
    with pytest.raises(ValueError, match="written by a newer byobot"):
        rust_store(tmp_path / "newer.db", None)
    with pytest.raises(ByobotError, match="written by a newer byobot"):
        Store(tmp_path / "newer.db")


def test_each_core_opens_the_others_store(tmp_path):
    with open_store(tmp_path / "byobot.db", new_id=counter(), core=Store) as py:
        py.write(ME, [{"kind": "effort", "id": EFFORTS[0], "op": "put", "payload": effort()}])
        py.conn.execute("CREATE TABLE cloud_meta (key TEXT)")
    rs = rust_store(tmp_path / "byobot.db", None, "019dd000-0000-7000-8000-")
    rs.write(json.dumps(ME), json.dumps([{"kind": "effort", "id": EFFORTS[0], "op": "put", "payload": effort(8)}]))
    del rs
    with open_store(tmp_path / "byobot.db", core=Store) as py:
        assert py.get("effort", EFFORTS[0])["payload"] == effort(8)
        assert py.counts()["efforts"] == 1
        assert not py.rows("SELECT name FROM sqlite_schema WHERE name = 'cloud_meta'")
        assert not py.compact_pending()
