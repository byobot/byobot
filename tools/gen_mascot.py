#!/usr/bin/env python3
"""Generate the readme banners from the mascot's pixel grid.

    python tools/gen_mascot.py            # write docs/assets/byobot_banner_{light,dark}.svg
    python tools/gen_mascot.py --check    # fail if a committed banner is out of date (CI runs this)

python/src/byobot/mascot.py is the source of truth; the banners are never edited by hand.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "python" / "src"))

from byobot import mascot

WORDMARK = [
    "##......................##....................",
    "##......................##....................",
    "##......................##................##..",
    "#####...##...##..#####..#####....#####..#####.",
    "##...##.##...##.##...##.##...##.##...##...##..",
    "##...##.##...##.##...##.##...##.##...##...##..",
    "##...##..##.##..##...##.##...##.##...##...##..",
    "##...##...###...##...##.##...##.##...##...##..",
    "#####.....##.....#####..#####....#####....####",
    ".........##...................................",
    "........##....................................",
]
TURTLE_CELL, WORD_CELL = 11, 21  # 21 turtle rows = 11 wordmark rows, so the turtle spans b to y
GAP, PAD = 66, 64


def svg_paths(grid: list[str], x0: int, y0: int, size: int, colors: dict[str, str]) -> list[str]:
    runs: dict[str, list[str]] = {}
    for y, row in enumerate(grid):
        x = 0
        while x < len(row):
            c, start = row[x], x
            while x < len(row) and row[x] == c:
                x += 1
            if c in colors:
                runs.setdefault(c, []).append(f"M{x0 + start * size} {y0 + y * size}h{(x - start) * size}v{size}"
                                              f"h-{(x - start) * size}z")
    return [f'<path fill="{colors[c]}" d="{"".join(d)}"/>' for c, d in runs.items()]


def lockup(word_color: str, x0: int = 0, y0: int = 0) -> tuple[int, int, list[str]]:
    turtle = [row for row in mascot.pixels("idle") if row.strip(".")]
    colors = {k: hex_ for k, (hex_, _) in mascot.PALETTE.items()}
    word_x = x0 + len(turtle[0]) * TURTLE_CELL + GAP
    paths = [*svg_paths(turtle, x0, y0, TURTLE_CELL, colors),
             *svg_paths(WORDMARK, word_x, y0, WORD_CELL, {"#": word_color})]
    return word_x + len(WORDMARK[0]) * WORD_CELL - x0, len(WORDMARK) * WORD_CELL, paths


def banner(word_color: str) -> str:
    w, h, paths = lockup(word_color, PAD, PAD)
    width, height = w + 2 * PAD, h + 2 * PAD
    head = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" '
            f'height="{height}" shape-rendering="crispEdges" role="img" aria-label="byobot">')
    return "\n".join([head, *paths, "</svg>"]) + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    stale = False
    for name, word in (("light", mascot.PALETTE["#"][0]), ("dark", mascot.PALETTE["w"][0])):
        out = ROOT / "docs" / "assets" / f"byobot_banner_{name}.svg"
        text = banner(word)
        if args.check:
            if not out.exists() or out.read_text() != text:
                sys.stderr.write(f"{out.relative_to(ROOT)} is out of date; run `python tools/gen_mascot.py`\n")
                stale = True
        else:
            out.write_text(text)
    return 1 if stale else 0


if __name__ == "__main__":
    sys.exit(main())
