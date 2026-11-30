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
    "s": ("#BAC1CE", 250),  # silver
    "w": ("#FFFFFF", 231),  # white
}


# Animations, frame by frame. The walk steps two pixels per frame, the feet of each pair lifting in turn.
FEET = ((1, 6), (6, 11), (11, 16), (16, 23))  # column spans of the four feet
WALK = ((0, 2), (), (1, 3), ())  # feet raised on each frame; the shell rises a pixel with them
WALK_STEP = 0.11  # seconds per frame
SQUAT = ((0, 0.35), (1, 0.09), (2, 0.3), (1, 0.09))  # a rep: knee bend in pixels, seconds held
FILL = (0.65, 0.3, 0.09)  # seconds held: full and happy, empty, each shell row as it fills
DOZE = (8, 0.22)  # frames, seconds each
BEACON = (((), 0.35), ((0,), 0.14), ((0, 1), 0.14), ((0, 1, 2), 0.14), ((1, 2), 0.14), ((2,), 0.14), ((), 0.3))
ARCS = (  # pairing's signal arcs right of the screen, nearest first: a color and its cells
    ("p", ((27, 9), (27, 10), (27, 11))),
    ("p", ((29, 7), (29, 13), *((30, y) for y in range(8, 13)))),
    ("h", ((31, 5), (32, 6), (32, 14), (31, 15), *((33, y) for y in range(7, 14)))),
)
BARBELL = (  # across the shell, its silver bar on the row above it
    "hp........................ph",
    "hps......................sph",
    "hpssssssssssssssssssssssssph",
    "hps......................sph",
    "hp........................ph",
)


def _stamp(grid: list[list[str]], x: int, y: int, rows) -> None:
    for dy, row in enumerate(rows):
        for dx, c in enumerate(row):
            if c != ".":
                grid[y + dy][x + dx] = c


def pixels(face: str = "idle") -> list[str]:
    grid = [list(row) for row in GRID]
    _stamp(grid, 16, 9, FACES[face])
    if face == "sleeping":
        _stamp(grid, 23, 0, ZZZ)
    return ["".join(row) for row in grid]


def step(raised: tuple[int, ...]) -> list[str]:
    """A walk frame, the size of GRID: the raised feet a pixel off the ground and the shell a pixel up."""
    grid = [list(row) for row in pixels()]
    for foot in raised:
        for x in range(*FEET[foot]):
            for y, c in zip(range(18, 23), [grid[y][x] for y in (18, 19, 21, 22)] + ["."]):
                grid[y][x] = c
    rows = ["".join(row) for row in grid]
    return rows[1:17] + [rows[16]] + rows[17:] if raised else rows


def squat(bend: int) -> list[str]:
    """A squat frame, 28 by 24: the legs `bend` pixels shorter under a barbell, feet on the last row."""
    rows = pixels("training")
    rows = rows[:18] + [r for i, r in enumerate(rows[18:22]) if i not in (2, 1)[:bend]] + rows[22:]
    grid = [["."] * len(BARBELL[0]) for _ in range(24)]
    _stamp(grid, 2, 24 - len(rows), rows)
    _stamp(grid, 0, bend, BARBELL)
    return ["".join(row) for row in grid]



def fill() -> list[tuple[list[str], float]]:
    """Syncing, frame by frame with holds: happy and full, then the shell grey, filling pink from the bottom row up."""
    shell = [y for y, row in enumerate(GRID) if "p" in row or "h" in row]
    frames = [(pixels("happy"), FILL[0])]
    for full in range(len(shell)):
        grey = set(shell[:len(shell) - full])
        grid = [list(row.translate(str.maketrans("ph", "gw")) if y in grey else row) for y, row in enumerate(GRID)]
        _stamp(grid, 16, 9, FACES["idle"])
        frames.append((["".join(row) for row in grid], FILL[2] if full else FILL[1]))
    return frames


def beacon(shown: tuple[int, ...]) -> list[str]:
    """A pairing frame, 35 by 23: eyes to the right and the signal arcs `shown`."""
    grid = [list(row) + ["."] * 9 for row in GRID]
    _stamp(grid, 16, 9, ("...p..p.",) * 3)
    for arc in shown:
        color, cells = ARCS[arc]
        for x, y in cells:
            grid[y][x] = color
    return ["".join(row) for row in grid]


def doze(frame: int) -> list[str]:
    """A dozing frame, 30 by 29: the sleeping turtle breathing, two z's drifting up and right as they fade."""
    rows = [list(row) for row in GRID]
    _stamp(rows, 16, 9, FACES["sleeping"])
    body = ["".join(row) for row in rows]
    if frame >= DOZE[0] // 2:
        body = body[:17] + [body[16]] + body[17:]
    grid = [["."] * 30 for _ in range(29)]
    _stamp(grid, 0, 29 - len(body), body)
    for start in (0, DOZE[0] // 2):
        age = (frame - start) % DOZE[0]
        color = "p" if age < 5 else "h"
        for dy, row in enumerate(ZZZ):
            for dx, c in enumerate(row):
                if c != "." and 21 + age + dx < 30:
                    grid[7 - age + dy][21 + age + dx] = color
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
