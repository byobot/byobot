"""Differential tests: the Rust record index against what the Python store keeps for the same events."""

import copy
import json

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

from helpers import fixture, open_store

rust = pytest.importorskip("byobot_core")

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
    with open_store(tmp_path_factory.mktemp("s") / "byobot.db") as store:
        store.accept_many(events)
        kept = store.record("setting", "home_zone")
        if kept is None:
            return
        held = store.history("setting", "home_zone")
        got = json.loads(rust.Contract().index(json.dumps(held)))
        assert got == {k: v for k, v in kept.items() if k not in ("kind", "id")}
