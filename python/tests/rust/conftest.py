import sys

import pytest

from helpers import REPO

# The Python core reads times, dates and SQL as Python 3.13's standard library does, and the Rust core follows it;
# older Pythons read some of them differently, so the two are compared on 3.13 and later.
collect_ignore_glob = [] if sys.version_info >= (3, 13) else ["test_*.py"]


@pytest.fixture(autouse=True)
def shipped_library(byobot_home, monkeypatch):
    """The library the Rust core builds in, rather than the empty one other tests use."""
    monkeypatch.setenv("BYOBOT_LIBRARY", str(REPO / "library"))
