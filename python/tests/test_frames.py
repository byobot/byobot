"""The loop frame index, the same rule as FrameClock in TurtleMoves.swift.

A cumulative boundary, and a sample 0.0004 s before it, is the new frame. The wake at the end of
the frame now showing is the following frame.
"""

from __future__ import annotations

import math
import re

from byobot import mascot

from helpers import REPO

SWIFT = REPO / "apps" / "ios" / "Byobot" / "TurtleMoves.swift"


def _clock() -> tuple[str, float]:
    text = SWIFT.read_text()
    match = re.search(r"static let tolerance = ([0-9.]+)", text)
    # Defined once, used by the schedule and by the view.
    assert match and text.count("index(at:") >= 3
    assert "paused || cycle <= 0 || mode == .lowFrequency" in text
    return text, float(match.group(1))


def frame_index(seconds: float, holds: list[float], tolerance: float) -> int:
    cycle = sum(holds)
    elapsed = math.fmod(seconds, cycle)
    if elapsed < 0:
        elapsed += cycle
    t = elapsed + tolerance
    if t >= cycle:
        return 0
    for i, hold in enumerate(holds):
        if t < hold:
            return i
        t -= hold
    return 0


def _boundary(seconds: float, holds: list[float], tolerance: float) -> float:
    cycle = sum(holds)
    i = frame_index(seconds, holds, tolerance)
    end = sum(holds[:i + 1])
    elapsed = math.fmod(seconds, cycle)
    if elapsed < 0:
        elapsed += cycle
    if end <= elapsed:
        end += cycle
    return seconds + max(end - elapsed, 0.001)


def _sequences() -> list[list[float]]:
    return [
        [hold for _, hold in mascot.SQUAT],
        [hold for _, hold in mascot.BEACON],
        [hold for _, hold in mascot.fill()],
        [mascot.DOZE[1]] * mascot.DOZE[0],
    ]


def test_index_at_each_boundary_is_the_new_frame():
    _, tolerance = _clock()
    # From the epoch, and from the cycle that holds a time near Date's reference (~8.17e8 s).
    for origin in (0.0, 8.17e8):
        for holds in _sequences():
            base = origin
            if origin:
                elapsed = math.fmod(origin, sum(holds))
                base = origin - (elapsed + sum(holds) if elapsed < 0 else elapsed)
            covered = 0.0
            for i, hold in enumerate(holds):
                covered += hold
                at = base + covered
                new = (i + 1) % len(holds)
                assert frame_index(at, holds, tolerance) == new
                assert frame_index(at - 0.0004, holds, tolerance) == new
                assert frame_index(at - 0.01, holds, tolerance) == i


def test_wake_draws_the_following_frame():
    _, tolerance = _clock()
    for holds in _sequences():
        t = 0.0
        for _ in range(40):
            shown = frame_index(t, holds, tolerance)
            wake = _boundary(t, holds, tolerance)
            assert wake > t
            assert frame_index(wake, holds, tolerance) == (shown + 1) % len(holds)
            t = wake
