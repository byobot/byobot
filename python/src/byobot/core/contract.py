"""The contract every byobot implementation shares: its schemas, its registry, and the times it writes."""

from __future__ import annotations

import json
import re
from datetime import date, datetime
from functools import cache
from typing import Any

from byobot import byobot_core

SCHEMA_VERSION = byobot_core.SCHEMA_VERSION
SCHEMA_NAMES = ("common", "records", "event", "registry", "sync")

TIMESTAMP = re.compile(r"([0-9]{4}-[0-9]{2}-[0-9]{2}T(?:[01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9])(?:\.([0-9]{1,9}))?"
                       r"(Z|[+-](?:[01][0-9]|2[0-3]):[0-5][0-9])")
DAY = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")


@cache
def documents() -> tuple[dict[str, dict], dict]:
    """The shipped schemas by name, and the shipped registry."""
    schemas, registry = byobot_core.documents()
    return {n: json.loads(s) for n, s in zip(SCHEMA_NAMES, schemas)}, json.loads(registry)


def instant(ts: str) -> datetime:
    """An RFC 3339 timestamp, the schema's form, read alike on every Python; digits past the microsecond are dropped."""
    found = TIMESTAMP.fullmatch(ts)
    if found is None:
        raise ValueError(f"not an RFC 3339 timestamp: {ts!r}")
    whole, fraction, offset = found.groups()
    return datetime.fromisoformat(f"{whole}.{(fraction or '')[:6]:0<6}{'+00:00' if offset == 'Z' else offset}")


def day(text: str) -> date:
    """A YYYY-MM-DD day that exists, read alike on every Python."""
    if DAY.fullmatch(text) is None:
        raise ValueError(f"not a YYYY-MM-DD day: {text!r}")
    return date.fromisoformat(text)


def stamp(at: datetime) -> str:
    return at.isoformat(timespec="milliseconds").replace("+00:00", "Z")


class Rejected(Exception):
    def __init__(self, reason: str):
        super().__init__(reason)
        self.reason = reason


def sync_errors(definition: str, document: Any) -> list[str]:
    """Why a sync protocol message (a `$defs` entry of sync.schema.json, such as plan_window) is malformed."""
    return byobot_core.sync_errors(definition, json.dumps(document))


class Contract:
    """The schemas and registry one install knows. `registry` may be newer than the shipped one."""

    def __init__(self, registry: dict, schemas: dict[str, dict] | None = None):
        self.registry, self.schemas = registry, schemas or documents()[0]
        self.core = byobot_core.Contract(json.dumps(registry), schemas and json.dumps(list(schemas.values())))

    @classmethod
    def shipped(cls) -> Contract:
        return _shipped()

    def version(self, kind: str) -> int | None:
        known = self.registry["kinds"].get(kind)
        return known and known["version"]

    def kind_versions(self) -> dict[str, int]:
        return {k: v["version"] for k, v in self.registry["kinds"].items()}

    def check(self, event: dict) -> None:
        """Raise Rejected if the event breaks the schemas or a rule."""
        reason = self.core.check(json.dumps(event))
        if reason is not None:
            raise Rejected(reason)

    def payload_errors(self, kind: str, payload: Any, rid: str | None = None) -> list[str]:
        """Why a payload can't be written as a `kind` record."""
        return self.core.payload_errors(kind, json.dumps(payload), rid)


@cache
def _shipped() -> Contract:
    return Contract(documents()[1])
