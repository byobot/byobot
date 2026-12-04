"""Differential tests: the Rust record index against what the Python store keeps for the same events."""

import copy
import json

from hypothesis import given, settings
from hypothesis import strategies as st

from oracle import sources
from oracle.store import Store

from helpers import fixture, open_store, peer

from byobot import byobot_core as rust

BASE = next(c["data"] for c in fixture("cases.json")["cases"] if c["name"] == "setting/home-zone")
ZONES = ["America/New_York", "Europe/Paris", "Asia/Tokyo"]
UNKNOWN = "019aa000-0000-7000-8000-ffffffffffff"


def event_id(i):
    return f"019aa000-0000-7000-8000-{i:012x}"


@st.composite
def histories(draw):
    """Events of one record: puts, retracts and erases that see some earlier ones, some of a newer kind version or
    schema, some redacted, delivered in any order."""
    out = []
    for i in range(draw(st.integers(1, 8))):
        e = copy.deepcopy(BASE)
        e["id"] = event_id(i)
        e["hlc"] = f"17951000000{draw(st.integers(0, 3))}0-{draw(st.integers(0, 2)):06}"
        e["prev"] = draw(st.lists(st.sampled_from([event_id(j) for j in range(i)] + [UNKNOWN]), unique=True,
                                  max_size=3)) if i else []
        e["op"] = draw(st.sampled_from(["put"] * 6 + ["retract"] * 2 + ["erase"]))
        if e["op"] == "put":
            e["payload"] = {"value": draw(st.sampled_from(ZONES))}
            e["kind_version"] = draw(st.sampled_from([1, 1, 1, 2]))
        else:
            e["payload"] = {}
            del e["kind_version"]
        if draw(st.integers(0, 9)) == 0:
            e["schema_version"] = 2
        if e["op"] != "erase" and draw(st.integers(0, 9)) == 0:
            e["redacted_by"], e["payload"] = UNKNOWN, {}
        out.append(e)
    return draw(st.permutations(out))


@settings(max_examples=500, deadline=None)
@given(histories())
def test_the_index_is_what_the_python_store_keeps(tmp_path_factory, events):
    with open_store(tmp_path_factory.mktemp("s") / "byobot.db", core=Store) as store:
        store.accept_many(events)
        kept = store.record("setting", "home_zone")
        if kept is None:
            return
        held = store.history("setting", "home_zone")
        got = json.loads(rust.Contract().index("setting", json.dumps(held)))
        assert got == {k: v for k, v in kept.items() if k not in ("kind", "id")}


STAMPS = [None, "", "2026-03-02T12:00:00Z", "2026-03-02T12:00:00.5+01:00", "2026-03-02T11:00:00.500Z",
          "2026-03-02T13:00:00-05:00", "2026-03-02T12:00:00", "yesterday", 5]


def revision(draw, source_type):
    if source_type == "sleep":
        raw = {"id": "s1", "start": "2026-03-02T04:00:00.000Z", "end": "2026-03-02T12:30:00.000Z",
               "score_state": "SCORED", "score": {"respiratory_rate": draw(st.sampled_from([15.2, 15.9]))}}
        if (at := draw(st.sampled_from(STAMPS))) is not None:
            raw["updated_at"] = at
        return raw
    raw = {"type": "HKQuantityTypeIdentifierBodyMass", "start": "2026-03-02T07:00:00Z", "value": draw(st.sampled_from([80,
           81])), "unit": "kg"}
    inner = draw(st.sampled_from([None, {}, {"modified_at": draw(st.sampled_from(STAMPS))}, ["x"]]))
    if inner is not None:
        raw["raw"] = inner
    if (at := draw(st.sampled_from(STAMPS))) is not None:
        raw["modified_at"] = at
    return raw


@st.composite
def imports(draw):
    """Revisions and deletions of a WHOOP sleep and a Health sample, imported on two replicas."""
    out = []
    for _ in range(draw(st.integers(1, 6))):
        source, source_type, source_id = draw(st.sampled_from([("whoop", "sleep", "s1"),
                                                                ("apple_health", "quantity_sample", "h1")]))
        if draw(st.integers(0, 4)) == 0:
            out.append((draw(st.integers(0, 1)), source, [], [(source_type, source_id)]))
        else:
            out.append((draw(st.integers(0, 1)), source, [(source_type, source_id, revision(draw, source_type))], []))
    return out


@settings(max_examples=300, deadline=None)
@given(imports(), st.randoms())
def test_a_source_records_index_is_what_the_python_store_keeps(tmp_path_factory, steps, random):
    path = tmp_path_factory.mktemp("s")
    with open_store(path / "a.db", core=Store) as a, peer(a, path / "b.db", "phone") as b:
        replicas = (a, b)
        for at, source, records, deleted in steps:
            sources.ingest(replicas[at], source, records, deleted)
        theirs = b.events()
        random.shuffle(theirs)
        a.accept_many(theirs)
        for found in a.rows("SELECT kind, id FROM records WHERE kind = 'source_record'"):
            kept = a.record("source_record", found["id"])
            held = a.history("source_record", found["id"])
            got = json.loads(rust.Contract().index("source_record", json.dumps(held)))
            assert got == {k: v for k, v in kept.items() if k not in ("kind", "id")}
