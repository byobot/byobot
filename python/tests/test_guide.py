"""The data guide covers every table, view and column an agent can query, and its examples run."""

from __future__ import annotations

from byobot import guide
from byobot.core.query import objects, query
from byobot.core.store import Store


def test_the_guide_describes_every_table_view_and_column():
    assert list(guide.OBJECTS) and set(guide.OBJECTS) == set(objects())
    for name, (_, columns) in objects().items():
        assert set(guide.OBJECTS[name]["columns"]) == {c for c, _ in columns}, name
        assert guide.OBJECTS[name]["about"] and all(guide.OBJECTS[name]["columns"].values()), name


def test_the_examples_run(tmp_path):
    with Store(tmp_path / "s.db"):
        pass
    for _, sql in guide.EXAMPLES:
        query(tmp_path / "s.db", sql)
    assert guide.markdown().startswith("# byobot data guide")


def test_schema_guide_serves_it(capsys):
    from helpers import cli

    code, out, _ = cli(capsys, "schema", "guide")
    assert code == 0 and out["name"] == "guide" and "daily" in out["objects"] and out["examples"]
