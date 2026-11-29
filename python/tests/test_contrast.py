"""WCAG AA for the iOS accent and the semantic colors.

Normal text needs 4.5:1 and a control needs 3:1, in light and dark. Light text sits on white.
Dark text sits on the list cell, the tertiary grouped background, and black. A fill keeps a
white label at 4.5:1 and stays 3:1 off the surface behind it.
"""

from __future__ import annotations

import json
import re

from helpers import REPO

WHITE = (255, 255, 255)
CELL = (0x1C, 0x1C, 0x1E)
TERTIARY = (0x2C, 0x2C, 0x2E)
BLACK = (0, 0, 0)
APP = REPO / "apps" / "ios" / "Byobot"
TEXT = 4.5
UI = 3.0


def _channel(value: int) -> float:
    c = value / 255
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


def _luminance(rgb: tuple[int, int, int]) -> float:
    return 0.2126 * _channel(rgb[0]) + 0.7152 * _channel(rgb[1]) + 0.0722 * _channel(rgb[2])


def contrast(a: tuple[int, int, int], b: tuple[int, int, int]) -> float:
    hi, lo = sorted((_luminance(a), _luminance(b)), reverse=True)
    return (hi + 0.05) / (lo + 0.05)


def _hex(text: str) -> tuple[int, int, int]:
    return tuple(int(text[i:i + 2], 16) for i in (0, 2, 4))


def _colorset(name: str) -> dict[str, tuple[int, int, int]]:
    data = json.loads((APP / "Assets.xcassets" / name / "Contents.json").read_text())
    colors = {}
    for entry in data["colors"]:
        comp = entry["color"]["components"]
        rgb = _hex(comp["red"][2:] + comp["green"][2:] + comp["blue"][2:])
        dark = any(item.get("value") == "dark" for item in entry.get("appearances", []))
        colors["dark" if dark else "light"] = rgb
    return colors


def _adaptive() -> dict[str, tuple[tuple[int, int, int], tuple[int, int, int]]]:
    text = (APP / "Style.swift").read_text()
    found = {}
    for name, light, dark in re.findall(r"static let (\w+) = adaptive\(0x([0-9A-Fa-f]{6}), 0x([0-9A-Fa-f]{6})\)", text):
        found[name] = (_hex(light), _hex(dark))
    return found


def test_accent_pairs_clear_aa():
    accent, fill = _colorset("AccentColor.colorset"), _colorset("AccentFill.colorset")
    assert fill == {"light": accent["light"]}
    assert contrast(accent["light"], WHITE) >= TEXT
    assert contrast(WHITE, accent["light"]) >= TEXT
    for background in (CELL, TERTIARY, BLACK):
        assert contrast(accent["light"], background) >= UI
        assert contrast(accent["dark"], background) >= TEXT


def test_semantic_text_clears_aa():
    colors = _adaptive()
    for name in ("success", "warning", "danger"):
        light, dark = colors[name]
        assert contrast(light, WHITE) >= TEXT
        for background in (CELL, TERTIARY, BLACK):
            assert contrast(dark, background) >= TEXT
    fill, same = colors["dangerFill"]
    assert same == fill
    assert contrast(WHITE, fill) >= TEXT
    for background in (CELL, TERTIARY, BLACK):
        assert contrast(fill, background) >= UI


# `.accentColor` covers `Color.accentColor` and `.tint(.accentColor)`. The call form covers
# `.foregroundStyle(.red)`, `.foregroundColor(.red)`, `.tint(.green)`, and a space before the dot.
_RAW_COLOR = re.compile(
    r"\.(foregroundStyle|foregroundColor|tint|background)\(\s*\.(red|orange|green)\b"
)
_ACCENT = re.compile(r"\.accentColor\b")
_RAW_TOKENS = re.compile(r"Color\.(red|orange|green)\b")


def _banned(text: str) -> str | None:
    if match := _ACCENT.search(text):
        return match.group(0)
    if match := _RAW_COLOR.search(text):
        return match.group(0)
    if match := _RAW_TOKENS.search(text):
        return match.group(0)
    return None


def test_bans_stop_at_a_word_boundary():
    assert _banned(".accentColor") == ".accentColor"
    assert _banned(".accentColorFill") is None
    assert _banned("Color.red") == "Color.red"
    assert _banned("Color.redAlert") is None


def _sources() -> dict[str, str]:
    return {path.name: path.read_text() for path in APP.glob("*.swift")}


def _after(text: str, marker: str, span: int = 320) -> str:
    index = text.find(marker)
    assert index >= 0, marker
    return text[index:index + span]


def test_views_use_semantic_colors():
    sources = _sources()
    for name, text in sources.items():
        assert (found := _banned(text)) is None, f"{name} contains {found}"
        lines = text.splitlines()
        for index, line in enumerate(lines):
            if ".buttonStyle(.borderedProminent)" not in line:
                continue
            window = "\n".join(lines[index:index + 3])
            assert "Style.accentFill" in window or "Style.dangerFill" in window, name

    workout = sources["WorkoutView.swift"]
    assert "Style.success" in _after(workout, "Every planned set is done")
    assert "Style.success" in _after(workout, "phase.kind == .work")
    assert "Style.warning" in _after(workout, "phase.kind == .work")
    assert "Style.warning" in _after(workout, "lastTime.elsewhere")
    assert "Style.success" in _after(workout, "checkmark.circle.fill")
    assert workout.count("foregroundStyle(Style.danger)") == 2
    stop = _after(workout, 'Button("Stop"')
    assert ".buttonStyle(.borderedProminent)" in stop and "Style.dangerFill" in stop
    add = _after(workout, 'Button("+30 s"')
    assert ".buttonStyle(.borderedProminent)" in add and "Style.accentFill" in add

    assert "Style.warning" in _after(sources["ExerciseSheet.swift"], "missingEquipment")
    for name in ("LogEffortView.swift", "PairView.swift", "RootView.swift"):
        assert "foregroundStyle(Style.danger)" in _after(sources[name], "Text(error)")
    settings = sources["SettingsView.swift"]
    assert ".foregroundStyle(Style.danger)" in _after(settings, "Leave the demo")
    assert ".foregroundStyle(Style.danger)" in _after(settings, 'Button("Forget this laptop"')
