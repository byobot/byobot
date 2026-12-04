"""Differential tests: read-only SQL on the Rust core against the Python one, over the same store file."""

import functools
import json
import tempfile
from pathlib import Path

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

from oracle import commands, query, sources
from oracle.store import Store
from byobot.util import ByobotError

from helpers import ME, open_store, whoop_workout
from rust.test_relay import SEEDED

from byobot import byobot_core as rust

TABLES = sorted(query.objects())


@functools.cache
def seeded() -> Path:
    """A store with records of each kind a person and a source write, shared by every query."""
    path = Path(tempfile.mkdtemp()) / "byobot.db"
    with open_store(path, core=Store) as store:
        commands.log(store, ME, SEEDED + [
            {"kind": "effort", "payload": {"activity_id": "barbell_back_squat", "time": {"start": "2026-11-23T07:40:00Z"},
                                           "metrics": {"reps": {"value": 5}, "load": {"value": 100, "unit": "kg"}}}},
        ])
        sources.ingest(store, "whoop", [("workout", "w1", whoop_workout(
            "w1", "2026-11-22T10:00:00.000Z", "2026-11-22T11:00:00.000Z"))])
    return path


def answered(call, parse):
    """What a call gave, or the error it refused with: its kind, its message and its details."""
    try:
        return parse(call())
    except ByobotError as exc:
        return "invalid", exc.message, exc.details
    except ValueError as exc:
        kind, message, *details = exc.args
        return kind, message, json.loads(details[0]) if details else None


def same(on_py, on_rs):
    assert answered(on_rs, json.loads) == answered(on_py, lambda v: v)


def columns(table):
    return [c for c, _ in query.objects()[table][1]]


@st.composite
def selects(draw):
    """A query over the store: mostly well formed, with names misspelled, kept out or made up, values JSON can't
    hold, and statements around it now and then."""
    table = draw(st.sampled_from(TABLES + ["recrods", "meta", "sqlite_schema", "json_each('[1,\"a\",null]')"]))
    names = columns(table) if table in query.objects() else ["key", "value", "name", "type"]
    if table not in query.objects() or query.objects()[table][0] == "table":
        names.append("rowid")  # a view's rowid is gone in the SQLite the Rust core builds in
    picked = draw(st.lists(st.sampled_from(names + [
        "*", "count(*)", "efort", "token_sha256", "x'00'", "1e999", "1/0", "-0.0", "9223372036854775807",
        "abs(-9223372036854775808)", "CAST(x'ff41' AS TEXT)", "'a;b'", "\"kind\"", "[id]", "?", ":named",
        "typeof(1)", "interrupted"]), min_size=1, max_size=3))
    sql = f"SELECT {', '.join(picked)} FROM {table}"
    if draw(st.booleans()):
        sql += f" WHERE {draw(st.sampled_from(names))} IS NOT NULL"
    if draw(st.booleans()):
        sql += " ORDER BY 1 DESC"
    sql = draw(st.sampled_from(["", "", ";", "-- c\n", "/* c */ "])) + sql
    return sql + draw(st.sampled_from(["", "", ";", ";;", "; SELECT 1", " -- c", " /* c", ";\v", "\x00", " garbage"]))


@settings(max_examples=500, deadline=None)
@given(selects() | st.text(st.sampled_from("SELECT 1;,*()'\"[]-/ \nFROMrecods?x"), max_size=30),
       st.integers(0, 4))
def test_queries_answer_as_python_answers_them(sql, limit):
    path = seeded()
    same(lambda: query.query(path, sql, limit=limit), lambda: rust.query(path, sql, limit))


@settings(max_examples=100, deadline=None)
@given(st.sampled_from([None, *TABLES, "nope", "recrods", "it's", "work\touts", "évents"]), st.integers(0, 12))
def test_describe_answers_as_python_answers_it(table, values):
    path = seeded()
    same(lambda: query.describe(path, table, values), lambda: rust.describe(path, table, values))


@given(st.sampled_from(["no such column: ", "no such table: ", "no such table: main.", "near x: "]),
       st.text(st.characters(max_codepoint=0x3FF), max_size=12))  # the two cores' Unicode tables differ past it
def test_a_missing_name_gets_the_hint_python_gives(error, name):
    hint = rust.query_hint(error + name)
    assert (hint and json.loads(hint)) == query.hint(error + name)


def test_the_documented_tables_are_python_s():
    assert rust.query_ddl() == query.ddl()
    assert json.loads(rust.query_objects()) == {t: [k, [list(c) for c in cols]] for t, (k, cols) in
                                                query.objects().items()}


@pytest.mark.parametrize("seconds", [0.05, 0.2])
def test_a_long_query_stops_where_python_s_does(seconds):
    forever = "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM c) SELECT count(*) FROM c"
    path = seeded()
    same(lambda: query.query(path, forever, seconds=seconds), lambda: rust.query(path, forever, 1000, seconds))
