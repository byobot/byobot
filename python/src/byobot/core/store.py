"""Schema 1's store: the byobot logbook (an append-only log of events), a record index over it and the tables
derived from it, kept by the Rust core."""

from __future__ import annotations

import json
import os
from datetime import datetime, timedelta, timezone
from pathlib import Path
from typing import Any, Callable, Iterable

from byobot import byobot_core

from .. import library
from ..util import ByobotError, Conflict, NotFound, ValidationFailed
from .contract import Contract

EPOCH = datetime(1970, 1, 1, tzinfo=timezone.utc)
PROGRESS_INTERVAL = 10_000  # SQLite steps between deadline checks


class SqliteError(Exception):
    """SQLite stopped a statement: `kind` is "locked" when another process held the write lock past the busy timeout,
    "interrupted" when a time limit ran out, and "sqlite" otherwise."""

    def __init__(self, kind: str, message: str):
        super().__init__(message)
        self.kind = kind


ERRORS = {"conflict": Conflict, "not_found": NotFound, "invalid": ValidationFailed}


def failed(exc: ValueError) -> Exception:
    """The shell's error for one the Rust core raised as (kind, message[, details as JSON])."""
    kind, message, *details = exc.args
    if kind in ("locked", "interrupted", "sqlite"):
        return SqliteError(kind, message)
    return ERRORS.get(kind, ByobotError)(message, json.loads(details[0]) if details else None)


def _local_now() -> datetime:
    return datetime.now().astimezone()


def _library() -> str | None:
    """Another activity library than the shipped one, when BYOBOT_LIBRARY names it."""
    return json.dumps(library.activities()) if os.environ.get("BYOBOT_LIBRARY") else None


class Store:
    def __init__(self, path: Path | str, *, contract: Contract | None = None, device_id: str | None = None,
                 wall: Callable[[], datetime] = _local_now, new_id: Callable[[], str] | None = None,
                 migrate: bool = True, trace: Callable[[str], Any] | None = None):
        self.path, self.wall = Path(path), wall
        self.contract = contract or Contract.shipped()

        def moment() -> tuple[int, int]:
            at = wall()
            return (at - EPOCH) // timedelta(microseconds=1), at.utcoffset() // timedelta(minutes=1)

        registry, schemas = (None, None) if contract is None else (
            json.dumps(contract.registry), json.dumps(list(contract.schemas.values())))
        try:
            self.core = byobot_core.Store(str(self.path), moment, new_id, device_id, registry, schemas, _library(),
                                          migrate, trace)
        except ValueError as exc:
            raise failed(exc) from None

    def close(self) -> None:
        self.core = None

    def __enter__(self) -> Store:
        return self

    def __exit__(self, *exc: Any) -> None:
        self.close()

    def _call(self, method: str, *args: Any) -> Any:
        try:
            return getattr(self.core, method)(*args)
        except ValueError as exc:
            raise failed(exc) from None

    def _json(self, method: str, *args: Any) -> Any:
        out = self._call(method, *args)
        return [json.loads(e) for e in out] if isinstance(out, list) else out and json.loads(out)

    # -- identity ------------------------------------------------------------

    store_id = property(lambda self: self.core.store_id)
    device_id = property(lambda self: self.core.device_id)
    store_key = property(lambda self: self.core.store_key)
    hlc = property(lambda self: self.core.hlc)

    # -- the logbook ---------------------------------------------------------

    def event(self, event_id: str) -> dict | None:
        return self._json("event", event_id)

    def events(self, since: int = 0) -> list[dict]:
        return self._json("events", since)

    def history(self, kind: str, rid: str) -> list[dict]:
        return self._json("history", kind, rid)

    def batch(self, batch_id: str) -> list[dict]:
        return self._json("batch", batch_id)

    def position(self) -> int:
        return self._call("position")

    def is_empty(self) -> bool:
        return self._call("is_empty")

    def compact_pending(self) -> bool:
        return self._call("compact_pending")

    def accept(self, event: Any) -> tuple[str, str]:
        return self.accept_many([event])[0]

    def accept_many(self, events: Iterable[Any]) -> list[tuple[str, str]]:
        return self._call("accept_many", [json.dumps(e) for e in events])

    def write(self, actor: dict, changes: list[dict]) -> list[dict]:
        return self._json("write", json.dumps(actor), json.dumps(changes))

    def new_record_id(self, kind: str) -> str:
        return self._call("new_record_id", kind)

    def adopt(self, store_id: str, store_key: str) -> None:
        self._call("adopt", store_id, store_key)

    def use(self, contract: Contract) -> None:
        self._call("use_contract", json.dumps(contract.registry), json.dumps(list(contract.schemas.values())))
        self.contract = contract

    def rebuild(self) -> None:
        self._call("rebuild")

    # -- records -------------------------------------------------------------

    def record(self, kind: str, rid: str) -> dict | None:
        return self._json("record", kind, rid)

    def get(self, kind: str, rid: str) -> dict | None:
        return self._json("get", kind, rid)

    def newer(self, kind: str | None = None) -> set[tuple[str, str]]:
        return set(self._call("newer", kind))

    def records(self, kind: str | None = None) -> list[dict]:
        return self._json("records", kind)

    def conflicts(self, kind: str | None = None, rid: str | None = None) -> list[dict]:
        return self._json("conflicts", kind, rid)

    def erased(self) -> list[tuple[str, str]]:
        return self._call("erased")

    def clock_warnings(self) -> list[dict]:
        """Devices whose clocks run far ahead of this one's."""
        return self._json("clock_warnings")

    def counts(self) -> dict:
        return dict(self._call("counts"))

    def rows(self, sql: str, params: Iterable[Any] = ()) -> list[dict]:
        return self._call("rows", sql, list(params))

    def limit_time(self, seconds: float) -> None:
        """Stop this store's statements that run past `seconds` from now."""
        self._call("limit_time", seconds, PROGRESS_INTERVAL)

    # -- backup --------------------------------------------------------------

    def export(self) -> list[str]:
        """The whole logbook as JSON lines: a header with the store's id and key, then every event."""
        return self._call("export")

    def restore(self, lines: Iterable[str]) -> dict:
        """Become the store an export came from: its id, its key and every event. Only an empty store can."""
        return self._json("restore", list(lines))

    # -- paired devices ------------------------------------------------------

    def pair(self, device_id: str, name: str, token_sha256: str) -> dict:
        return self._json("pair", device_id, name, token_sha256)

    def peer(self, device_id: str) -> dict | None:
        return self._json("peer", device_id)

    def peer_for_token(self, token_sha256: Any) -> dict | None:
        return self._json("peer_for_token", token_sha256 if isinstance(token_sha256, str) else "")

    def peers(self) -> list[dict]:
        return self._json("peers")

    def received(self, device_id: str) -> str | None:
        return self._call("received", device_id)

    def note_rejections(self, device_id: str, results: list[tuple[str, str | None]]) -> None:
        self._call("note_rejections", device_id, list(results))

    def rejections(self, device_id: str, limit: int = 1000) -> list[dict]:
        return [{"id": i, "reason": r} for i, r in self._call("rejections", device_id, limit)]

    def unpair(self, device_id: str) -> dict:
        return self._json("unpair", device_id)
