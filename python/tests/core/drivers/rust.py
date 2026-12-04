"""Schema 1's core on the Rust store: the v1 driver, with every event written, accepted and read by the Rust core."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Any

from byobot import byobot_core

from byobot.core.contract import Contract
from byobot.util import Conflict, NotFound, ValidationFailed

from rust.test_store import moment

from .v1 import V1

ERRORS = {"conflict": Conflict, "not_found": NotFound, "invalid": ValidationFailed}


def _json(method: str) -> Any:
    def read(store: RustStore, *args: Any) -> Any:
        out = store._call(method, *args)
        return [json.loads(e) for e in out] if isinstance(out, list) else out and json.loads(out)
    return read


class RustStore:
    """What the commands and the v1 driver use of a store, kept by the Rust core."""

    def __init__(self, path: Path, device_id: str, new_id: Any, wall: Any):
        self.path, self.wall, self.contract = Path(path), wall, Contract.shipped()
        self.core = byobot_core.Store(str(path), lambda: moment(wall()), new_id, device_id)

    event, events, history, batch, record, get, records, conflicts, clock_warnings = map(_json, [
        "event", "events", "history", "batch", "record", "get", "records", "conflicts", "clock_warnings"])

    store_id = property(lambda self: self.core.store_id)
    device_id = property(lambda self: self.core.device_id)
    store_key = property(lambda self: self.core.store_key)
    hlc = property(lambda self: self.core.hlc)

    def erased(self) -> list[tuple[str, str]]:
        return self._call("erased")

    def rows(self, sql: str, params: Any = ()) -> list[dict]:
        return self._call("rows", sql, list(params))

    def close(self) -> None:
        self.core = None

    def _call(self, method: str, *args: Any) -> Any:
        try:
            return getattr(self.core, method)(*args)
        except ValueError as e:
            if len(e.args) == 2 and e.args[0] in ERRORS:
                raise ERRORS[e.args[0]](e.args[1]) from None
            raise

    def write(self, actor: dict, changes: list[dict]) -> list[dict]:
        return [json.loads(e) for e in self._call("write", json.dumps(actor), json.dumps(changes))]

    def accept_many(self, events: list[Any]) -> list[tuple[str, str]]:
        return self._call("accept_many", [json.dumps(e) for e in events])

    def new_record_id(self, kind: str) -> str:
        return self._call("new_record_id", kind)

    def adopt(self, store_id: str, store_key: str) -> None:
        self._call("adopt", store_id, store_key)

    def export(self) -> list[str]:
        return self._call("export")

    def restore(self, lines: list[str]) -> dict:
        return json.loads(self._call("restore", list(lines)))

    def rebuild(self) -> None:
        self._call("rebuild")

    def use(self, contract: Contract) -> None:
        self._call("use_contract", json.dumps(contract.registry), json.dumps(list(contract.schemas.values())))
        self.contract = contract


def _command(method: str) -> Any:
    def run(store: RustStore, actor: dict, *args: Any) -> Any:
        args = [json.dumps(a) if isinstance(a, (dict, list)) else a for a in args]
        out = store._call(method, json.dumps(actor), *args)
        return [json.loads(e) for e in out] if isinstance(out, list) else json.loads(out)
    return staticmethod(run)


class RustCommands:
    """The commands, done by the Rust core."""

    log, correct, same_as, edit, replan, remove, erase, undo = map(
        _command, ["log", "correct", "same_as", "edit", "replan", "remove", "erase", "undo"])

    @staticmethod
    def resolve(store: RustStore, actor: dict, kind: str, rid: str, choice: Any, seen: Any = None) -> dict:
        seen = None if seen is None else json.dumps(seen)
        return json.loads(store._call("resolve", json.dumps(actor), kind, rid, json.dumps(choice), seen))


class RustSources:
    """The source lane, kept by the Rust core."""

    sample_type = staticmethod(byobot_core.sample_type)

    @staticmethod
    def record_id(store: RustStore, source: str, source_type: str, source_id: str) -> str:
        return store._call("record_id", source, source_type, str(source_id))

    @staticmethod
    def ingest(store: RustStore, source: str, records: list, deleted: list = ()) -> list[dict]:
        records = [(t, str(i), raw) for t, i, raw in records]
        written = store._call("ingest", source, json.dumps(records), json.dumps([(t, str(i)) for t, i in deleted]))
        return [json.loads(e) for e in written]

    @staticmethod
    def history(store: RustStore, rid: str) -> list[dict]:
        return [json.loads(e) for e in store._call("source_history", rid)]


class Rust(V1):
    name = "rust"
    commands, sources = RustCommands, RustSources

    def store(self, path: Path, device_id: str, new_id: Any, wall: Any) -> RustStore:
        return RustStore(path, device_id, new_id, wall)
