"""The byobot mascot: a robot turtle drawn on one pixel grid.

GRID is the only drawing; every image of the mascot comes from it (`python tools/gen_mascot.py`). The terminal
draws it with half blocks, two pixel rows per text row. Banners go to stderr, never stdout, so piping ``byobot``
output stays clean. ``NO_COLOR`` gives a mono silhouette and ``BYOBOT_ASCII=1`` (or ``TERM=dumb``) plain ASCII.
"""

from __future__ import annotations

import os

GRID = [
    "..........................",
    "..........................",
    ".......#######............",
    "......#hhhhhhh##..........",
    ".....#pppppppphh#.........",
    "....#h#pppppp###########..",
    "...#hpp#pppp#gggwwwwwwww#.",
    "..#hpppp####gggww######ww#",
    "..#hppp#ppp#gggw########w#",
    ".#h#pp#pppp###gw########w#",
    ".#hp##ppppp####w########w#",
    ".#hpp#ppppp####w########w#",
    ".#hpp#ppppp###gw########w#",
    ".#hpp#ppppp#gggw########w#",
    "##ppp#pppp##gggwwwwwwwwww#",
    "#p########pp#ggggggggggg#.",
    "#pppppppppp#############..",
    ".##############ggwww##....",
    ".#gggg#gggg#ggg#ggg#gw#...",
    ".#ggww######ggww###gww#...",
    ".#ggww#ggg##ggww##ggww#...",
    ".#gggw#gggg#gggw##gggw#...",
    ".######################...",
]
# Eyes, drawn on the screen's rows 9-11 from column 16.
FACES = {
    "idle": ("..p..p..", "..p..p..", "..p..p.."),
    "happy": ("........", ".p....p.", "p.p..p.p"),
    "sleeping": ("........", ".pp..pp.", "........"),
    "training": (".p....p.", "..p..p..", ".p....p."),
}
ZZZ = ("ppp", ".p.", "p..", "ppp")  # above the head while sleeping
ASCII_EYES = {"idle": "| |", "happy": "^ ^", "sleeping": "- -", "training": "> <"}
PALETTE = {  # hex, xterm-256 index
    "#": ("#18191E", 234),  # ink
    "p": ("#EE2784", 198),  # pink
    "h": ("#EE5AA8", 205),  # shell highlight
    "g": ("#CFD5E1", 252),  # light grey
    "w": ("#FFFFFF", 231),  # white
}


def pixels(face: str = "idle") -> list[str]:
    grid = [list(row) for row in GRID]
    stamps = [(16, 9, FACES[face])] + ([(23, 0, ZZZ)] if face == "sleeping" else [])
    for x, y, rows in stamps:
        for dy, row in enumerate(rows):
            for dx, c in enumerate(row):
                if c != ".":
                    grid[y + dy][x + dx] = c
    return ["".join(row) for row in grid]


def tier() -> str:
    if os.environ.get("BYOBOT_ASCII") or os.environ.get("TERM") == "dumb":
        return "ascii"
    if os.environ.get("NO_COLOR"):
        return "mono"
    if os.environ.get("COLORTERM") in ("truecolor", "24bit"):
        return "truecolor"
    return "256"


def _sgr(fg: str | None, bg: str | None, t: str) -> str:
    codes = []
    for prefix, color in (("38", fg), ("48", bg)):
        if color is None:
            continue
        hex_, idx = PALETTE[color]
        r, g, b = (int(hex_[i:i + 2], 16) for i in (1, 3, 5))
        codes.append(f"{prefix};2;{r};{g};{b}" if t == "truecolor" else f"{prefix};5;{idx}")
    return f"\x1b[{';'.join(codes)}m" if codes else ""


def render(t: str | None = None, face: str = "idle") -> list[str]:
    t = t or tier()
    if t == "ascii":
        return ["  ____  _____", f" /____\\[ {ASCII_EYES[face]} ]"]
    grid = pixels(face)
    while not grid[0].strip("."):
        grid.pop(0)
    if len(grid) % 2:
        grid.append("." * len(grid[0]))
    lines = []
    for y in range(0, len(grid), 2):
        out = []
        for top, bot in zip(grid[y], grid[y + 1]):
            if t == "mono":  # ink reads as background, as on a dark screen
                top, bot = ("." if c == "#" else c for c in (top, bot))
                out.append({(False, False): " ", (True, True): "█", (True, False): "▀", (False, True): "▄"}[
                    (top != ".", bot != ".")])
            elif top == "." and bot == ".":
                out.append(" ")
            elif top == bot:
                out.append(_sgr(top, None, t) + "█\x1b[0m")
            elif bot == ".":
                out.append(_sgr(top, None, t) + "▀\x1b[0m")
            elif top == ".":
                out.append(_sgr(bot, None, t) + "▄\x1b[0m")
            else:
                out.append(_sgr(top, bot, t) + "▀\x1b[0m")
        lines.append("".join(out))
    return lines


def _visible_len(s: str) -> int:
    n, skip = 0, False
    for ch in s:
        if ch == "\x1b":
            skip = True
        elif skip and ch == "m":
            skip = False
        elif not skip:
            n += 1
    return n


def beside(art: list[str], info: list[str], gap: int = 4) -> list[str]:
    width = max(_visible_len(a) for a in art)
    top = max(0, (len(art) - len(info)) // 2)
    rows = []
    for i, a in enumerate(art):
        j = i - top
        rows.append(a + " " * (width - _visible_len(a) + gap) + (info[j] if 0 <= j < len(info) else ""))
    return rows
