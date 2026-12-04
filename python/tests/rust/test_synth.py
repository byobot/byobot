"""A synthetic year written by one core, read, described and rebuilt the same by the other."""

import json
import shutil
from datetime import datetime, timezone

import pytest

from byobot.core import query
from byobot.core.store import Store

from core.drivers.v1 import V1
from core.harness import World
from core.synth import persona, play

rust = pytest.importorskip("byobot_core")

from core.drivers.rust import Rust, RustStore  # noqa: E402

LATER = datetime(2027, 6, 1, tzinfo=timezone.utc)
CORES = {
    "python": lambda path: Store(path, device_id="laptop", wall=lambda: LATER),
    "rust": lambda path: RustStore(path, "laptop", lambda: "unused", lambda: LATER),
}


@pytest.fixture(scope="module", params=[V1, Rust], ids=["python", "rust"])
def written(request, tmp_path_factory):
    """The hub's store after a year written by one core: the core's name and the file."""
    directory = tmp_path_factory.mktemp(request.param.name)
    world = World(request.param(), directory)
    play(world, persona(1, 365))
    world.close()
    return {"v1": "python"}.get(request.param.name, request.param.name), directory / f"laptop.{request.param.name}.db"


def copy(path, to):
    for part in path.parent.glob(path.name + "*"):
        shutil.copy(part, to / part.name)
    return to / path.name


def contents(core, path, rebuild=False):
    """Every table and view as the core reads it, and SQLite's own checks of the file."""
    store = CORES[core](path)
    try:
        if rebuild:
            store.rebuild()
        names = [r["name"] for r in store.rows("SELECT name FROM sqlite_schema WHERE type IN ('table', 'view') "
                                               "AND name NOT LIKE 'sqlite_%' ORDER BY name")]
        out = {t: sorted(map(repr, store.rows(f'SELECT * FROM "{t}"'))) for t in names}
        out["checks"] = store.rows("PRAGMA integrity_check") + store.rows("PRAGMA foreign_key_check")
        return out
    finally:
        store.close()


def described(core, path):
    if core == "python":
        return [query.describe(path, t) for t in [None, *query.objects()]]
    return [json.loads(rust.describe(path, t, 10, 10)) for t in [None, *query.objects()]]


def other(core):
    return "rust" if core == "python" else "python"


def test_the_other_core_reads_the_year_as_written(written, tmp_path):
    core, path = written
    assert contents(other(core), copy(path, tmp_path)) == contents(core, path)


def test_the_other_core_describes_it_the_same(written):
    core, path = written
    assert described(other(core), path) == described(core, path)


def test_the_other_core_rebuilds_the_same_tables(written, tmp_path):
    core, path = written
    assert contents(other(core), copy(path, tmp_path), rebuild=True) == contents(core, path)


def test_each_key_picks_out_one_row(written):
    core, path = written
    store = CORES[core](path)
    try:
        for name, key in query.keys().items():
            cols = ", ".join(f'"{c}"' for c in key)
            [(rows, keys)] = map(dict.values, store.rows(
                f'SELECT count(*), (SELECT count(*) FROM (SELECT DISTINCT {cols} FROM "{name}")) FROM "{name}"'))
            assert rows == keys, name
    finally:
        store.close()
