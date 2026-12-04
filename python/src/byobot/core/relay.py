"""What a relay device, such as a phone, may write into the byobot logbook, and the plan it reads back, done by the
Rust core. Every transport uses these (today only the hub), so a second one would follow the same rules."""

from __future__ import annotations

import json
import re
from typing import Any

from .contract import documents
from .store import Store, failed

PERSON = {"kind": "human", "id": "me"}  # a relay logs the person's training; it doesn't get to name another actor
EVENT_ID = re.compile(documents()[0]["common"]["$defs"]["id"]["pattern"])


class Cut(Exception):
    """A push stopped part way because the store was busy; `results` are the events settled before it."""

    def __init__(self, results: list[dict]):
        super().__init__("the store is busy")
        self.results = results


def push_events(store: Store, device_id: str, body: Any, actor: dict = PERSON) -> dict:
    """A device's events request, answered with each event's outcome."""
    try:
        return json.loads(store.core.push_events(device_id, json.dumps(body), json.dumps(actor)))
    except ValueError as exc:
        if exc.args[0] == "busy":
            raise Cut(json.loads(exc.args[1])) from None
        raise failed(exc) from None


def accept_samples(store: Store, body: Any) -> dict:
    return json.loads(store._call("accept_samples", json.dumps(body)))


def plan_window(store: Store, start: str, end: str, device_id: str | None = None) -> dict:
    """The plan a device reads for the days from `start` to `end`, with what it needs to log against it."""
    return json.loads(store._call("plan_window", start, end, device_id))
