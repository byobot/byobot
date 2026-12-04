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

from byobot.util import ValidationFailed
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


# A view has no key of its own; these columns pick out one row.
_VIEW_KEYS = {"daily": ("date", "code"), "exercise_progress": ("date", "activity_id", "location_id"),
              "plan_vs_actual": ("effort_id",), "strength_sets": ("id",),
              "weekly_volume_by_muscle": ("week_start", "muscle")}


@functools.cache
def keys() -> dict[str, tuple[str, ...]]:
    """The columns that pick out one row of each documented table and view."""
    conn = sqlite3.connect(":memory:")
    try:
        conn.executescript(ddl())
        return {t: _VIEW_KEYS[t] if kind == "view" else
                tuple(c[1] for c in sorted(conn.execute(f"PRAGMA table_info({t})"), key=lambda c: c[5]) if c[5])
                for t, (kind, _) in objects().items()}
    finally:
        conn.close()


@functools.cache
def _readable() -> dict[str, frozenset[str]]:
    """The tables, views and columns `ddl()` documents, less those kept out; anything else in the file stays out."""
    found = {t: frozenset(c.lower() for c, _ in cols) | {"rowid"} for t, (_, cols) in objects().items()}
    schema = frozenset({"type", "name", "tbl_name", "rootpage", "sql"})
    json = frozenset({"key", "value", "type", "atom", "id", "parent", "fullkey", "path", "json", "root"})
    return {**found, "sqlite_master": schema, "sqlite_schema": schema, "json_each": json, "json_tree": json}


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
    return isinstance(exc, sqlite3.OperationalError) and str(exc) == "interrupted"


COUNT_CAP = 100_000  # rows counted past a limit


def _count(cur: sqlite3.Cursor, seen: int, cap: int) -> tuple[int, bool]:
    """How many rows the statement gives, counting on up to `cap` or the deadline; whether that is all of them."""
    cur.connection.text_factory = bytes  # counting reads no text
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


def _reader(path: Path, seconds: float) -> sqlite3.Connection:
    conn = sqlite3.connect(Path(path).resolve().as_uri() + "?mode=ro", uri=True)
    conn.execute("PRAGMA query_only=ON")
    conn.set_authorizer(_authorize)
    limit_time(conn, seconds)
    return conn


def _json(column: str, value: Any) -> Any:
    """A value as JSON holds it: JSON has no Infinity, NaN or BLOB."""
    if isinstance(value, bytes):
        raise ValidationFailed(f"query refused: column {column!r} is a BLOB, which JSON can't hold; select hex() of it")
    return None if isinstance(value, float) and not math.isfinite(value) else value


def query(path: Path, sql: str, params: Iterable[Any] = (), limit: int = 1000, seconds: float = 10) -> dict:
    """Run one read-only SQL statement, stopped after `seconds`. Writes, ATTACH and PRAGMA are refused."""
    conn = _reader(path, seconds)
    try:
        try:
            cur = conn.execute(sql, tuple(params))
            columns = [d[0] for d in cur.description or []]
            fetched = cur.fetchmany(limit + 1)
            out = {"columns": columns, "rows": [dict(zip(columns, map(_json, columns, r))) for r in fetched[:limit]],
                   "truncated": len(fetched) > limit}
            if out["truncated"]:
                out["total_rows"], out["total_rows_exact"] = _count(cur, len(fetched), limit + COUNT_CAP)
            return out
        except (sqlite3.DatabaseError, sqlite3.Warning) as exc:
            if interrupted(exc):
                raise ValidationFailed(f"query stopped after {seconds:g} s; narrow it or add a LIMIT") from None
            raise ValidationFailed(f"query refused: {exc}", hint(str(exc))) from None
    finally:
        conn.close()


def describe(path: Path, table: str | None = None, values: int = 10, seconds: float = 10) -> dict:
    """What the tables and views hold: each one's key and rows, or for one of them each column's nulls, distinct values,
    range and commonest values. Long text shows no values."""
    if table is not None and table not in objects():
        raise ValidationFailed(f"no table or view named {table!r}", hint(f"no such table: {table}"))
    conn = _reader(path, seconds)
    try:
        def count(t: str) -> int:
            return conn.execute(f'SELECT count(*) FROM "{t}"').fetchone()[0]

        try:
            if table is None:
                return {"objects": [{"name": t, "kind": kind, "key": list(keys()[t]), "rows": count(t)}
                                    for t, (kind, _) in objects().items()]}
            kind, cols = objects()[table]
            columns = []
            for name, decl in cols:
                c = f'"{name}"'
                nulls, distinct, lo, hi, longest = conn.execute(
                    f'SELECT count(*) - count({c}), count(DISTINCT {c}), min({c}), max({c}), max(length({c})) '
                    f'FROM "{table}"').fetchone()
                info: dict[str, Any] = {"name": name, "type": decl or None, "nulls": nulls, "distinct": distinct}
                if (longest or 0) <= 100:
                    info["min"], info["max"] = lo, hi
                    if 0 < distinct <= 100 and values > 0:
                        info["top"] = [{"value": v, "rows": n} for v, n in conn.execute(
                            f'SELECT {c}, count(*) FROM "{table}" WHERE {c} IS NOT NULL GROUP BY 1 ORDER BY 2 DESC, 1 '
                            "LIMIT ?", (values,))]
                columns.append(info)
            return {"name": table, "kind": kind, "key": list(keys()[table]), "rows": count(table), "columns": columns}
        except sqlite3.OperationalError as exc:
            if interrupted(exc):
                raise ValidationFailed(f"describe stopped after {seconds:g} s; query the table instead") from None
            raise
    finally:
        conn.close()


def busy(exc: BaseException) -> bool:
    """Whether a store call failed only because another process held the write lock past the busy timeout."""
    return isinstance(exc, sqlite3.OperationalError) and str(exc).startswith(("database is locked", "database is busy"))
