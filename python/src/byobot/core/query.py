"""Read-only SQL over the store for people and agents, done by the Rust core."""

from __future__ import annotations

import json
from functools import cache
from pathlib import Path

from byobot import byobot_core

from .store import SqliteError, failed

ddl = byobot_core.query_ddl


@cache
def objects() -> dict[str, tuple[str, tuple[tuple[str, str], ...]]]:
    """Each documented table and view: whether it is a table or a view, and its columns with their types."""
    return {name: (kind, tuple(map(tuple, columns)))
            for name, (kind, columns) in json.loads(byobot_core.query_objects()).items()}


def query(path: Path, sql: str, limit: int = 1000, seconds: float = 10) -> dict:
    """Run one read-only SQL statement, stopped after `seconds`. Writes, ATTACH and PRAGMA are refused."""
    try:
        return json.loads(byobot_core.query(Path(path), sql, limit, seconds))
    except ValueError as exc:
        raise failed(exc) from None


def describe(path: Path, table: str | None = None, values: int = 10, seconds: float = 10) -> dict:
    """Every table and view with its key and rows, or one's columns with a few of their values."""
    try:
        return json.loads(byobot_core.describe(Path(path), table, values, seconds))
    except ValueError as exc:
        raise failed(exc) from None


def busy(exc: BaseException) -> bool:
    """Whether a store call failed only because another process held the write lock past the busy timeout."""
    return isinstance(exc, SqliteError) and exc.kind == "locked"


def interrupted(exc: BaseException) -> bool:
    """Whether a store call ran past its time limit."""
    return isinstance(exc, SqliteError) and exc.kind == "interrupted"
