"""Differential tests: the tables the Rust store derives against the Python store's, from a synthetic logbook."""

import contextlib
import json
import random
import sqlite3

import pytest

from byobot.core import commands
from byobot.util import ByobotError

from core.drivers.v1 import V1
from core.harness import World
from core.synth import persona, play
from helpers import ME, open_store
from rust.test_store import IDS, WALL, counter, logbook, outcomes

rust = pytest.importorskip("byobot_core")


def overlays(store, rng):
    """Your corrections, exclusions and same-as links on what the sources imported, and a source priority."""
    sessions = [r["id"] for r in store.rows("SELECT id FROM sessions")]
    for row in store.rows("SELECT id, kind FROM records WHERE kind = 'source_record' AND live = 1"):
        rid = row["id"]
        metric = store.rows("SELECT code, value, unit FROM metrics WHERE owner_id = ? LIMIT 1", (rid,))
        sample = store.rows("SELECT value, unit FROM observations WHERE source_record_id = ? AND value IS NOT NULL LIMIT 1", (rid,))
        workout = store.rows("SELECT started_at, ended_at FROM source_sessions WHERE id = ?", (rid,))
        moves = [
            lambda: commands.exclude(store, ME, rid),
            lambda: commands.same_as(store, ME, rid, "session", rng.choice(sessions)),
            lambda: commands.correct(store, ME, rid, {"name": "Example run"}),
            lambda: commands.correct(store, ME, rid, {"metrics": {metric[0]["code"]: {
                "value": round(metric[0]["value"]) + 1} | ({"unit": metric[0]["unit"]} if metric[0]["unit"] else {})}}),
            lambda: commands.correct(store, ME, rid, {"value": round(sample[0]["value"]) + 1, "unit": sample[0]["unit"]}),
            lambda: commands.correct(store, ME, rid, {"time": {"start": workout[0]["started_at"],
                                                               "end": workout[0]["started_at"]}}),
        ]
        if rng.random() < 0.3:
            with contextlib.suppress(ByobotError, IndexError):
                rng.choice(moves)()
    store.write(ME, [{"kind": "setting", "id": "source_priority", "op": "put",
                      "payload": {"value": {"default": ["apple_health", "whoop"], "codes": {"heart_rate": ["whoop"]}}}}])


@pytest.mark.parametrize("seed", [1, 2, 3])
def test_a_synthetic_logbook_projects_as_python_projects_it(tmp_path, seed):
    world = World(V1(), tmp_path / "world")
    play(world, persona(seed, 45))
    source = world.state("laptop").store
    overlays(source, random.Random(seed))
    events = source.events()
    random.Random(seed).shuffle(events)
    with open_store(tmp_path / "py.db", new_id=counter()) as py:
        py.adopt(source.store_id, source.store_key.hex())
        rs = rust.Store(str(tmp_path / "rs.db"), WALL, IDS, "laptop")
        rs.adopt(source.store_id, source.store_key.hex())
        for at in range(0, len(events), 40):
            batch = events[at:at + 40]
            assert outcomes(rs.accept_many([json.dumps(e) for e in batch])) == outcomes(py.accept_many(batch))
        expected = logbook(tmp_path / "py.db")
        assert logbook(tmp_path / "rs.db") == expected
        assert expected["overlays"] and expected["occurrences"] and expected["source_sessions"]
        del rs
    with contextlib.closing(sqlite3.connect(tmp_path / "rs.db")) as c, c:
        c.execute("UPDATE meta SET value = 'older' WHERE key = 'shape'")
    rust.Store(str(tmp_path / "rs.db"), WALL, IDS, "laptop")  # rebuilds every derived table
    assert logbook(tmp_path / "rs.db") == expected
