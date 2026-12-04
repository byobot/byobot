"""Questions an agent is asked, each with SQL over the views that answers it, checked against a fixed store.

Add a case to evals/cases.json; evals/store.py says what the store holds.
"""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from byobot.core.query import query
from evals.store import build

CASES = json.loads((Path(__file__).parents[2] / "crates/byobot-core/tests/evals/cases.json").read_text())


@pytest.fixture(scope="module")
def evals_store(tmp_path_factory):
    library = tmp_path_factory.mktemp("library")
    (library / "vocabulary.json").write_text("{}")
    with pytest.MonkeyPatch.context() as mp:
        mp.setenv("BYOBOT_LIBRARY", str(library))
        yield build(tmp_path_factory.mktemp("evals") / "byobot.db")


@pytest.mark.parametrize("case", CASES, ids=[c["question"] for c in CASES])
def test_eval(evals_store, case):
    rows = query(evals_store, case["sql"])["rows"]
    assert [list(r.values()) for r in rows] == case["answer"]
