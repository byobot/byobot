"""Read-only SQL over a store: the documented tables, an authorizer that keeps the rest out, and a time limit."""

from __future__ import annotations

import difflib
import functools
import math
import re
import sqlite3
import time
from pathlib import Path
from typing import Any, Iterable

from ..util import ValidationFailed
from . import reducers
from .store import DDL, _statements


def ddl() -> str:
    """The store's SQL tables, for people and agents writing queries."""
    return "\n".join(s.strip() for s in _statements(DDL + reducers.DDL)) + "\n"


_READ_ACTIONS = {sqlite3.SQLITE_SELECT, sqlite3.SQLITE_READ, sqlite3.SQLITE_FUNCTION, sqlite3.SQLITE_RECURSIVE}
# The store's own key and the paired devices' token hashes stay out of queries.
_UNREADABLE = {("meta", None), ("devices", "token_sha256")}


@functools.cache
def objects() -> dict[str, tuple[str, tuple[tuple[str, str], ...]]]:
    """Each documented table and view: whether it is a table or a view, and its (column, type) pairs, less those
    kept out."""
    conn = sqlite3.connect(":memory:")
    try:
        conn.executescript(ddl())
        found = conn.execute("SELECT name, type FROM sqlite_schema WHERE type IN ('table', 'view') ORDER BY name")
        return {t: (kind, tuple((c[1], c[2]) for c in conn.execute(f"PRAGMA table_xinfo({t})")
                                if (t, c[1]) not in _UNREADABLE))
                for t, kind in found.fetchall() if (t, None) not in _UNREADABLE}
    finally:
        conn.close()


@functools.cache
def _readable() -> dict[str, frozenset[str]]:
    """The tables, views and columns `ddl()` documents, less those kept out; anything else in the file stays out."""
    found = {t: frozenset(c.lower() for c, _ in cols) | {"rowid"} for t, (_, cols) in objects().items()}
    schema = frozenset({"type", "name", "tbl_name", "rootpage", "sql"})
    return {**found, "sqlite_master": schema, "sqlite_schema": schema}


def hint(error: str) -> dict | None:
    """For a table or column that doesn't exist, the closest real names."""
    found = re.search(r"no such (table|column): (?:\w+\.)?(\w+)", error)
    if not found:
        return None
    kind, name = found.groups()
    tables = list(objects())
    known = tables if kind == "table" else sorted({c for _, cols in objects().values() for c, _ in cols})
    contains = sorted((k for k in known if name.lower() in k.lower()), key=len)
    close = list(dict.fromkeys([*difflib.get_close_matches(name.lower(), known, n=5, cutoff=0.6), *contains]))[:5]
    return {kind: name, "did_you_mean": close} if close else {kind: name, "tables": tables}


def _authorize(action: int, table: Any, column: Any, database: Any, *_: Any) -> int:
    # A read with no database is a row count or a CTE: it carries no column of a stored table.
    if action == sqlite3.SQLITE_READ and database is not None and column.lower() not in _readable().get(table, ()):
        return sqlite3.SQLITE_DENY
    return sqlite3.SQLITE_OK if action in _READ_ACTIONS else sqlite3.SQLITE_DENY


PROGRESS_INTERVAL = 10_000  # SQLite steps between deadline checks


def limit_time(conn: sqlite3.Connection, seconds: float) -> None:
    """Stop statements on ``conn`` that run past ``seconds`` from now: SQLite raises ``OperationalError('interrupted')``."""
    deadline = time.monotonic() + seconds
    conn.set_progress_handler(lambda: time.monotonic() > deadline, PROGRESS_INTERVAL)


def interrupted(exc: BaseException) -> bool:
    return isinstance(exc, sqlite3.OperationalError) and "interrupt" in str(exc).lower()


COUNT_CAP = 100_000  # rows counted past a limit


def _count(cur: sqlite3.Cursor, seen: int, cap: int) -> tuple[int, bool]:
    """How many rows the statement gives, counting on up to `cap` or the deadline; whether that is all of them."""
    try:
        for _ in cur:
            seen += 1
            if seen >= cap:
                return seen, False
    except sqlite3.OperationalError as exc:
        if interrupted(exc):
            return seen, False
        raise
    return seen, True


def query(path: Path, sql: str, params: Iterable[Any] = (), limit: int = 1000, seconds: float = 10) -> dict:
    """Run one read-only SQL statement, stopped after `seconds`. Writes, ATTACH and PRAGMA are refused."""
    conn = sqlite3.connect(Path(path).resolve().as_uri() + "?mode=ro", uri=True)
    try:
        conn.execute("PRAGMA query_only=ON")
        conn.set_authorizer(_authorize)
        limit_time(conn, seconds)
        try:
            cur = conn.execute(sql, tuple(params))
            columns = [d[0] for d in cur.description or []]
            fetched = cur.fetchmany(limit + 1)
        except (sqlite3.DatabaseError, sqlite3.Warning) as exc:
            if interrupted(exc):
                raise ValidationFailed(f"query stopped after {seconds:g} s; narrow it or add a LIMIT") from None
            raise ValidationFailed(f"query refused: {exc}", hint(str(exc))) from None
        rows = [{c: None if isinstance(v, float) and not math.isfinite(v) else v for c, v in zip(columns, r)}
                for r in fetched[:limit]]  # JSON has no Infinity or NaN
        out = {"columns": columns, "rows": rows, "truncated": len(fetched) > limit}
        if out["truncated"]:
            out["total_rows"], out["total_rows_exact"] = _count(cur, len(fetched), limit + COUNT_CAP)
        return out
    finally:
        conn.close()


def busy(exc: BaseException) -> bool:
    """Whether a store call failed only because another process held the write lock past the busy timeout."""
    return isinstance(exc, sqlite3.OperationalError) and str(exc).startswith(("database is locked", "database is busy"))
