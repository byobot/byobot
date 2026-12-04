"""Differential tests: the Rust source lane against the Python one."""

import copy
import json

import pytest
from hypothesis import given, settings
from hypothesis import strategies as st

from byobot.core import sources
from byobot.util import plain_text

from rust import test_index
from rust.test_store import logbook, raised, stores

rust = pytest.importorskip("byobot_core")


@given(st.text(), st.integers(0, 120))
def test_text_from_other_apps_is_cleaned_the_same_way(text, limit):
    assert rust.plain_text(text, limit) == plain_text(text, limit)


def written(events):
    return [e if isinstance(e, dict) else json.loads(e) for e in events]


@settings(max_examples=200, deadline=None)
@given(test_index.imports())
def test_imports_write_what_python_writes(tmp_path_factory, imported):
    path = tmp_path_factory.mktemp("sources")
    py, rs = stores(path)
    for _, source, records, deleted in imported:
        expected, error = raised(lambda: sources.ingest(py, source, copy.deepcopy(records), deleted))
        got, rs_error = raised(lambda: rs.ingest(source, json.dumps(records), json.dumps(deleted)))
        assert (rs_error, got and written(got)) == (error, expected and written(expected))
    for found in py.rows("SELECT id FROM records WHERE kind = 'source_record'"):
        history = [json.loads(e) for e in rs.source_history(found["id"])]
        assert history == sources.history(py, found["id"])
    for source in ("whoop", "apple_health"):
        assert rs.last_start(source) == sources.last_start(py, source)
    py.close()
    assert logbook(path / "rs.db") == logbook(path / "py.db")


names = st.sampled_from(["Example iPhone", " Example\u200b iPhone\n", "\x00", "", 5, None])
samples = st.fixed_dictionaries({
    "source": st.sampled_from(["apple_health", "apple_health", "other"]),
    "source_id": st.sampled_from(["h1", "h2"]),
    "type": st.sampled_from(["HKQuantityTypeIdentifierBodyMass", "HKCategoryTypeIdentifierSleepAnalysis",
                             "HKWorkoutTypeIdentifier"]),
}, optional={
    "start": st.just("2026-03-02T07:00:00Z"), "value": st.sampled_from([80, 80.0, 81, 1, True]),
    "unit": st.just("kg"), "modified_at": st.sampled_from(test_index.STAMPS), "device": names,
    "origin_app": names, "from_a_newer_phone": st.just(1),
}) | st.sampled_from([{}, {"source": "apple_health", "source_id": 1, "type": "x"}, 5])
deletions = st.fixed_dictionaries({"source": st.sampled_from(["apple_health", "other"]),
                                   "source_id": st.sampled_from(["h1", "h2"])},
                                  optional={"type": st.sampled_from(["HKWorkoutTypeIdentifier", 5])})


@settings(max_examples=200, deadline=None)
@given(st.lists(st.tuples(st.lists(samples, max_size=3), st.lists(deletions, max_size=2)), min_size=1, max_size=4))
def test_samples_write_what_python_writes(tmp_path_factory, batches):
    path = tmp_path_factory.mktemp("samples")
    py, rs = stores(path)
    for taken, gone in batches:
        expected, error = raised(lambda: sources.ingest_samples(py, copy.deepcopy(taken), copy.deepcopy(gone)))
        got, rs_error = raised(lambda: rs.ingest_samples(json.dumps(taken), json.dumps(gone)))
        expected = None if error else [(s, written(e)) for s, e in expected.items()]
        assert (rs_error, None if rs_error else [(s, written(e)) for s, e in got]) == (error, expected)
    py.close()
    assert logbook(path / "rs.db") == logbook(path / "py.db")
