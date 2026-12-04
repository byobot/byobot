import pytest

from helpers import REPO


@pytest.fixture(autouse=True)
def shipped_library(byobot_home, monkeypatch):
    """The library the Rust core builds in, rather than the empty one other tests use."""
    monkeypatch.setenv("BYOBOT_LIBRARY", str(REPO / "library"))
