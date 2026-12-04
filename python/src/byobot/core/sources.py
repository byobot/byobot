"""The source lane: connectors write each record they fetch as a revision of a `source_record`, every revision kept,
done by the Rust core."""

from __future__ import annotations

import json
from typing import Iterable

from byobot import byobot_core

from .store import Store

sample_type = byobot_core.sample_type


def record_id(store: Store, source: str, source_type: str, source_id: str) -> str:
    return store._call("record_id", source, source_type, str(source_id))


def ingest(store: Store, source: str, records: Iterable[tuple[str, str, dict]],
           deleted: Iterable[tuple[str, str]] = ()) -> list[dict]:
    """Write what a source gave, all or none: (source_type, source_id, raw) revisions, and the (source_type,
    source_id) it says it deleted."""
    records = [(t, str(i), raw) for t, i, raw in records]
    deleted = [(t, str(i)) for t, i in deleted]
    return [json.loads(e) for e in store._call("ingest", source, json.dumps(records), json.dumps(deleted))]


def ingest_samples(store: Store, samples: list[dict], deleted: Iterable[dict] = ()) -> dict[str, list[dict]]:
    """Samples as a phone reads them from a health store, each its own source's record, and the samples it says
    were deleted. Each source is written all or none."""
    written = store._call("ingest_samples", json.dumps(samples), json.dumps(list(deleted)))
    return {source: [json.loads(e) for e in events] for source, events in written}


def last_start(store: Store, source: str) -> str | None:
    """The latest start among a source's current revisions, where the next import picks up."""
    return store._call("last_start", source)


def history(store: Store, rid: str) -> list[dict]:
    return [json.loads(e) for e in store._call("source_history", rid)]
