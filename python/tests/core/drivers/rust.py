"""Schema 1's core on the Rust store: the v1 driver, with every event written and accepted by the Rust core.

The Python commands and source imports still decide what to write, and reads go through a second connection
to the same file, so a difference in what the Rust store keeps shows up as a scenario failing for this driver.
"""

from __future__ import annotations

import json
import sqlite3
from pathlib import Path
from typing import Any

import byobot_core

from byobot.core.contract import Contract
from byobot.core.store import Store
from byobot.util import Conflict, NotFound, ValidationFailed

from rust.test_store import moment

from .v1 import V1

ERRORS = {"conflict": Conflict, "not_found": NotFound, "invalid": ValidationFailed}


class RustStore:
    """What the commands and the v1 driver use of a store, kept by the Rust core."""

    def __init__(self, path: Path, device_id: str, new_id: Any, wall: Any):
        self.path, self.wall, self.contract = Path(path), wall, Contract.shipped()
        self.core = byobot_core.Store(str(path), lambda: moment(wall()), new_id, device_id)
        self.conn = sqlite3.connect(path, isolation_level=None)
        self.conn.row_factory = sqlite3.Row

    _get, store_id, device_id, store_key = Store._get, Store.store_id, Store.device_id, Store.store_key
    event, events, history, batch, rows = Store.event, Store.events, Store.history, Store.batch, Store.rows
    record, get, records, conflicts, erased = Store.record, Store.get, Store.records, Store.conflicts, Store.erased

    def close(self) -> None:
        self.conn.close()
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


class Rust(V1):
    name = "rust"

    def store(self, path: Path, device_id: str, new_id: Any, wall: Any) -> RustStore:
        return RustStore(path, device_id, new_id, wall)
