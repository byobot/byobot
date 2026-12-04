//! WCAG AA for the app's accent and semantic colors, and the rule that views use them.
//!
//! Text needs 4.5:1 and a control 3:1. Light text sits on white; dark text on the list cell, the tertiary grouped
//! background and black. A fill keeps a white label at 4.5:1 and stays 3:1 off the surface behind it.

use regex::Regex;

use crate::{read_json, root};

type Rgb = [u8; 3];

const WHITE: Rgb = [255, 255, 255];
const DARK: [Rgb; 3] = [[0x1C, 0x1C, 0x1E], [0x2C, 0x2C, 0x2E], [0, 0, 0]];
const TEXT: f64 = 4.5;
const UI: f64 = 3.0;

fn luminance(c: Rgb) -> f64 {
    let channel = |v: u8| {
        let c = f64::from(v) / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * channel(c[0]) + 0.7152 * channel(c[1]) + 0.0722 * channel(c[2])
}

fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn rgb(hex: &str) -> Rgb {
    let hex = hex.trim_start_matches('#');
    [0, 2, 4].map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
}

fn app() -> Vec<(String, String)> {
    let dir = root().join("apps/ios/Byobot");
    let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
    files.retain(|p| p.extension().is_some_and(|e| e == "swift"));
    files.sort();
    files
        .into_iter()
        .map(|p| (p.file_name().unwrap().to_string_lossy().into(), std::fs::read_to_string(p).unwrap()))
        .collect()
}

#[test]
fn the_accent_clears_aa() {
    let accent = &read_json("brand/mascot.json")["accent"];
    let (light, dark) = (rgb(accent["light"].as_str().unwrap()), rgb(accent["dark"].as_str().unwrap()));
    assert!(contrast(light, WHITE) >= TEXT);
    for background in DARK {
        assert!(contrast(light, background) >= UI);
        assert!(contrast(dark, background) >= TEXT);
    }
}

#[test]
fn the_semantic_colors_clear_aa() {
    let style = std::fs::read_to_string(root().join("apps/ios/Byobot/Style.swift")).unwrap();
    let adaptive = Regex::new(r"static let (\w+) = adaptive\(0x([0-9A-Fa-f]{6}), 0x([0-9A-Fa-f]{6})\)").unwrap();
    let colors: std::collections::BTreeMap<_, _> =
        adaptive.captures_iter(&style).map(|c| (c[1].to_string(), (rgb(&c[2]), rgb(&c[3])))).collect();
    for name in ["success", "warning", "danger"] {
        let (light, dark) = colors[name];
        assert!(contrast(light, WHITE) >= TEXT, "{name}");
        assert!(DARK.iter().all(|&b| contrast(dark, b) >= TEXT), "{name}");
    }
    let (fill, dark) = colors["dangerFill"];
    assert_eq!(fill, dark, "a fill is the same in light and dark");
    assert!(contrast(WHITE, fill) >= TEXT);
    assert!(DARK.iter().all(|&b| contrast(fill, b) >= UI));
}

#[test]
fn views_use_the_semantic_colors() {
    // `.accentColor` covers `Color.accentColor` and `.tint(.accentColor)`.
    let banned = Regex::new(
        r"\.accentColor\b|\.(foregroundStyle|foregroundColor|tint|background)\(\s*\.(red|orange|green)\b|Color\.(red|orange|green)\b",
    )
    .unwrap();
    for case in [".accentColor", "Color.red", ".tint( .green)"] {
        assert!(banned.is_match(case), "{case}");
    }
    for case in [".accentColorFill", "Color.redAlert"] {
        assert!(!banned.is_match(case), "{case}");
    }
    for (name, text) in app() {
        assert!(!banned.is_match(&text), "{name} uses {}", banned.find(&text).unwrap().as_str());
        let lines: Vec<_> = text.lines().collect();
        for (i, line) in lines.iter().enumerate().filter(|(_, l)| l.contains(".buttonStyle(.borderedProminent)")) {
            let window = lines[i..lines.len().min(i + 3)].join("\n");
            assert!(window.contains("Style.accentFill") || window.contains("Style.dangerFill"), "{name}: {line}");
        }
    }
}
