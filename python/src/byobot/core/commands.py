"""What a person or an agent may do to the byobot logbook: each command checks its input and writes events through
the store, done by the Rust core."""

from __future__ import annotations

import json
from typing import Any

from byobot import byobot_core

from .store import Store

AUTHORED = tuple(byobot_core.AUTHORED)
TAKEN_BACK = (*AUTHORED, "overlay")  # what remove and undo work on
ERASABLE = (*(k for k in AUTHORED if k != "setting"), "source_record")  # an erased id can't be written again


def _run(store: Store, method: str, actor: dict, *args: Any) -> Any:
    out = store._call(method, json.dumps(actor), *(json.dumps(a) if isinstance(a, (dict, list)) else a for a in args))
    return [json.loads(e) for e in out] if isinstance(out, list) else json.loads(out)


def merge_patch(target: Any, patch: Any) -> Any:
    """RFC 7396: `patch` merged into `target`."""
    return json.loads(byobot_core.merge_patch(json.dumps(target), json.dumps(patch)))


def check_activity_id(store: Store, rid: str) -> None:
    """Refuse an id in the library's namespace that isn't a library activity."""
    store._call("check_activity_id", rid)


def log(store: Store, actor: dict, records: list[dict]) -> list[dict]:
    return _run(store, "log", actor, records)


def correct(store: Store, actor: dict, target: str, fields: dict) -> dict:
    return _run(store, "correct", actor, target, fields)


def exclude(store: Store, actor: dict, target: str, notes: str | None = None) -> dict:
    return _run(store, "exclude", actor, target, notes)


def same_as(store: Store, actor: dict, target: str, kind: str, rid: str) -> dict:
    return _run(store, "same_as", actor, target, kind, rid)


def edit(store: Store, actor: dict, kind: str, rid: str, patch: dict) -> dict:
    return _run(store, "edit", actor, kind, rid, patch)


def replan(store: Store, actor: dict, rid: str, payload: dict) -> dict:
    return _run(store, "replan", actor, rid, payload)


def remove(store: Store, actor: dict, kind: str, rid: str, reason: str | None = None) -> dict:
    return _run(store, "remove", actor, kind, rid, reason)


def erase(store: Store, actor: dict, kind: str, rid: str, with_efforts: bool = False) -> list[dict]:
    return _run(store, "erase", actor, kind, rid, with_efforts)


def undo(store: Store, actor: dict, event_id: str) -> list[dict]:
    return _run(store, "undo", actor, event_id)


def resolve(store: Store, actor: dict, kind: str, rid: str, choice: str | dict, seen: list[str] | None = None) -> dict:
    seen = None if seen is None else json.dumps(seen)
    return _run(store, "resolve", actor, kind, rid, json.dumps(choice), seen)


def linked(store: Store, kind: str, rid: str, link: str | None = None) -> list[tuple[str, str]]:
    """The live records whose payload names `kind` `rid`, by any reference or only by the field `link`."""
    return store._call("linked", kind, rid, link)
