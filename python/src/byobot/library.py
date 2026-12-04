"""The activity library that ships with byobot.

``library/`` at the repository root holds one ``activities/<id>.json`` per
activity, its payload named by its id, and ``vocabulary.json``, the muscle, load type, equipment and movement
type names library files use. The Rust core carries a copy. ``BYOBOT_LIBRARY`` points at another library directory.
"""

from __future__ import annotations

import hashlib
import json
import os
from functools import lru_cache
from pathlib import Path

from byobot import byobot_core

from byobot.util import canonical_json


@lru_cache(maxsize=8)
def _read(root: Path | None) -> tuple[tuple[dict, ...], dict]:
    if root is None:
        activities, vocabulary = byobot_core.library()
        return tuple(json.loads(activities)), json.loads(vocabulary)
    files = sorted((root / "activities").glob("*.json")) if (root / "activities").is_dir() else []
    activities = tuple({"id": f.stem, **json.loads(f.read_text(encoding="utf-8"))} for f in files)
    vocab_file = root / "vocabulary.json"
    vocabulary = json.loads(vocab_file.read_text(encoding="utf-8")) if vocab_file.is_file() else {}
    return activities, vocabulary


def _root(root: Path | None) -> Path | None:
    override = os.environ.get("BYOBOT_LIBRARY")
    return root or (Path(override).expanduser() if override else None)


def activities(root: Path | None = None) -> list[dict]:
    """Every library activity, sorted by id."""
    return sorted(_read(_root(root))[0], key=lambda a: a["id"])


def by_id(root: Path | None = None) -> dict[str, dict]:
    """Every library activity's payload, by id."""
    return _by_id(_root(root))


@lru_cache(maxsize=8)
def _by_id(root: Path | None) -> dict[str, dict]:
    return {a["id"]: {k: v for k, v in a.items() if k != "id"} for a in activities(root)}


def vocabulary(root: Path | None = None) -> dict:
    """The muscle, load type, equipment and movement type names library activities use."""
    return _read(_root(root))[1]


def fingerprint(root: Path | None = None) -> str:
    """Changes whenever any library activity changes."""
    return hashlib.sha256(canonical_json(activities(root)).encode()).hexdigest()
