//! The readme banners and the app's turtle, palette and icon, from the mascot's pixel grid in `brand/mascot.json`.

use serde_json::{Value, json};

use crate::{Output, read_json};

const APP: &str = "apps/ios/Byobot";
/// 21 turtle rows span the 11 wordmark rows, so the turtle reaches from b to y.
const TURTLE_CELL: usize = 11;
const WORD_CELL: usize = 21;
const GAP: usize = 66;
const PAD: usize = 64;

type Grid = Vec<Vec<char>>;
/// An animation's frames and how long each holds, in seconds.
type Frames = Vec<(Grid, f64)>;

struct Mascot(Value);

fn grid(rows: &Value) -> Grid {
    rows.as_array().unwrap().iter().map(|r| r.as_str().unwrap().chars().collect()).collect()
}

fn text(grid: &Grid) -> Vec<String> {
    grid.iter().map(|r| r.iter().collect()).collect()
}

fn blank(width: usize, height: usize) -> Grid {
    vec![vec!['.'; width]; height]
}

fn stamp(grid: &mut Grid, x: usize, y: usize, rows: &Grid) {
    for (dy, row) in rows.iter().enumerate() {
        for (dx, &c) in row.iter().enumerate() {
            if c != '.' {
                grid[y + dy][x + dx] = c;
            }
        }
    }
}

fn int(v: &Value) -> usize {
    v.as_u64().unwrap() as usize
}

fn hold(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

impl Mascot {
    fn palette(&self) -> Vec<(char, String)> {
        let palette = self.0["palette"].as_object().unwrap();
        palette.iter().map(|(k, v)| (k.chars().next().unwrap(), v["hex"].as_str().unwrap().into())).collect()
    }

    fn color(&self, key: char) -> String {
        self.palette().into_iter().find(|(k, _)| *k == key).unwrap().1
    }

    fn faces(&self) -> Vec<String> {
        self.0["faces"].as_object().unwrap().keys().cloned().collect()
    }

    fn eyes(&self, grid: &mut Grid, eyes: &Grid) {
        let at = &self.0["eyes_at"];
        stamp(grid, int(&at[0]), int(&at[1]), eyes);
    }

    fn face(&self, face: &str) -> Grid {
        grid(&self.0["faces"][face])
    }

    fn pixels(&self, face: &str) -> Grid {
        let mut out = grid(&self.0["grid"]);
        self.eyes(&mut out, &self.face(face));
        if face == "sleeping" {
            stamp(&mut out, 23, 0, &grid(&self.0["zzz"]));
        }
        out
    }

    /// The idle turtle without its empty rows.
    fn turtle(&self) -> Grid {
        self.pixels("idle").into_iter().filter(|r| r.iter().any(|&c| c != '.')).collect()
    }

    /// A walk frame: the raised feet a pixel off the ground and the shell a pixel up.
    fn step(&self, raised: &[Value]) -> Grid {
        let mut out = self.pixels("idle");
        for foot in raised {
            let span = &self.0["feet"][int(foot)];
            let feet = int(&span[0])..int(&span[1]);
            for y in 20..22 {
                let below = out[y + 1][feet.clone()].to_vec();
                out[y][feet.clone()].copy_from_slice(&below);
            }
            out[22][feet].fill('.');
        }
        if raised.is_empty() {
            return out;
        }
        let mut up = out[1..17].to_vec();
        up.push(out[16].clone());
        up.extend_from_slice(&out[17..]);
        up
    }

    /// A squat frame, 28 by 24: the legs `bend` pixels shorter under a barbell, feet on the last row.
    fn squat(&self, bend: usize) -> Grid {
        let barbell = grid(&self.0["squat"]["barbell"]);
        let all = self.pixels("training");
        let dropped = &[2, 1][..bend];
        let mut rows = all[..18].to_vec();
        rows.extend(all[18..22].iter().enumerate().filter(|(i, _)| !dropped.contains(i)).map(|(_, r)| r.clone()));
        rows.extend_from_slice(&all[22..]);
        let mut out = blank(barbell[0].len(), 24);
        stamp(&mut out, 2, 24 - rows.len(), &rows);
        stamp(&mut out, 0, bend, &barbell);
        out
    }

    /// Syncing: happy and full, then the shell grey, filling pink from the bottom row up.
    fn fill(&self) -> Frames {
        let holds = &self.0["fill"];
        let base = grid(&self.0["grid"]);
        let shell: Vec<usize> = (0..base.len()).filter(|&y| base[y].iter().any(|&c| c == 'p' || c == 'h')).collect();
        let mut frames = vec![(self.pixels("happy"), hold(&holds["full"]))];
        for full in 0..shell.len() {
            let grey = &shell[..shell.len() - full];
            let mut out: Grid = base
                .iter()
                .enumerate()
                .map(|(y, row)| {
                    if !grey.contains(&y) {
                        return row.clone();
                    }
                    row.iter()
                        .map(|&c| match c {
                            'p' => 'g',
                            'h' => 'w',
                            c => c,
                        })
                        .collect()
                })
                .collect();
            self.eyes(&mut out, &self.face("idle"));
            frames.push((out, hold(&holds[if full > 0 { "row" } else { "empty" }])));
        }
        frames
    }

    /// Pairing, 35 by 23: eyes to the right and the signal arcs shown.
    fn beacon(&self, shown: &[Value]) -> Grid {
        let beacon = &self.0["beacon"];
        let mut out = grid(&self.0["grid"]);
        for row in &mut out {
            row.extend(['.'; 9]);
        }
        let eyes = grid(&json!([beacon["eyes"], beacon["eyes"], beacon["eyes"]]));
        self.eyes(&mut out, &eyes);
        for arc in shown {
            let arc = &beacon["arcs"][int(arc)];
            let color = arc["color"].as_str().unwrap().chars().next().unwrap();
            for cell in arc["cells"].as_array().unwrap() {
                out[int(&cell[1])][int(&cell[0])] = color;
            }
        }
        out
    }

    /// Dozing, 30 by 29: the sleeping turtle breathing, two z's drifting up and right as they fade.
    fn doze(&self, frame: usize) -> Grid {
        let frames = int(&self.0["doze"]["frames"]);
        let mut body = grid(&self.0["grid"]);
        self.eyes(&mut body, &self.face("sleeping"));
        if frame >= frames / 2 {
            let breath = body[16].clone();
            body.insert(17, breath);
        }
        let mut out = blank(30, 29);
        stamp(&mut out, 0, 29 - body.len(), &body);
        let zzz = grid(&self.0["zzz"]);
        for start in [0, frames / 2] {
            let age = (frame + frames - start) % frames;
            let color = if age < 5 { 'p' } else { 'h' };
            for (dy, row) in zzz.iter().enumerate() {
                for (dx, &c) in row.iter().enumerate() {
                    if c != '.' && 21 + age + dx < 30 {
                        out[7 - age + dy][21 + age + dx] = color;
                    }
                }
            }
        }
        out
    }

    fn swift(&self) -> String {
        let faces = self.faces();
        let mut lines: Vec<String> = vec![
            "// Generated by `cargo xtask gen` from brand/mascot.json. Do not edit.".into(),
            String::new(),
            "import SwiftUI".into(),
            String::new(),
            "enum Mascot {".into(),
            format!("    enum Face {{ case {} }}", faces.join(", ")),
            String::new(),
            "    static let colors: [Character: Color] = [".into(),
        ];
        for (key, hex) in self.palette() {
            let [r, g, b] = rgb(&hex);
            lines.push(format!("        \"{key}\": Color(red: {r} / 255, green: {g} / 255, blue: {b} / 255),"));
        }
        lines.extend(["    ]".into(), String::new(), "    static func grid(_ face: Face) -> [String] {".into()]);
        lines.push("        switch face {".into());
        for face in &faces {
            lines.push(format!("        case .{face}:"));
            lines.push("            return [".into());
            lines.extend(text(&self.pixels(face)).iter().map(|r| format!("                \"{r}\",")));
            lines.push("            ]".into());
        }
        lines.extend(
            [
                "        }",
                "    }",
                "",
                "    /// The walk cycle, a frame per step of two cells.",
                "    static let walk: [[String]] = [",
            ]
            .map(String::from),
        );
        let walk = &self.0["walk"];
        for raised in walk["raised"].as_array().unwrap() {
            lines.push("        [".into());
            lines.extend(text(&self.step(raised.as_array().unwrap())).iter().map(|r| format!("            \"{r}\",")));
            lines.push("        ],".into());
        }
        lines.extend(["    ]".into(), format!("    static let walkStep = {:?}", hold(&walk["hold"]))]);
        let frames = |key: &str| self.0[key]["frames"].as_array().unwrap().clone();
        let doze_hold = hold(&self.0["doze"]["hold"]);
        let timed: [(&str, &str, Frames); 4] = [
            (
                "squat",
                "A squat rep under a barbell",
                frames("squat").iter().map(|f| (self.squat(int(&f["bend"])), hold(&f["hold"]))).collect(),
            ),
            ("fill", "Syncing: the shell fills pink from the bottom", self.fill()),
            (
                "beacon",
                "Pairing: signal arcs pulse out to the right",
                frames("beacon")
                    .iter()
                    .map(|f| (self.beacon(f["arcs"].as_array().unwrap()), hold(&f["hold"])))
                    .collect(),
            ),
            (
                "doze",
                "Asleep, the shell breathing as two z's drift up",
                (0..int(&self.0["doze"]["frames"])).map(|f| (self.doze(f), doze_hold)).collect(),
            ),
        ];
        for (name, doc, frames) in timed {
            lines.extend([
                String::new(),
                format!("    /// {doc}: each frame and how long it holds, in seconds."),
                format!("    static let {name}: [(grid: [String], hold: Double)] = ["),
            ]);
            for (g, hold) in frames {
                lines.push("        ([".into());
                lines.extend(text(&g).iter().map(|r| format!("            \"{r}\",")));
                lines.push(format!("        ], {hold:?}),"));
            }
            lines.push("    ]".into());
        }
        lines.push("}".into());
        lines.join("\n") + "\n"
    }

    fn lockup(&self, word: &str, x0: usize, y0: usize) -> (usize, usize, Vec<String>) {
        let turtle = self.turtle();
        let wordmark = grid(&self.0["wordmark"]);
        let word_x = x0 + turtle[0].len() * TURTLE_CELL + GAP;
        let mut paths = svg_paths(&turtle, x0, y0, TURTLE_CELL, &self.palette());
        paths.extend(svg_paths(&wordmark, word_x, y0, WORD_CELL, &[('#', word.into())]));
        (word_x + wordmark[0].len() * WORD_CELL - x0, wordmark.len() * WORD_CELL, paths)
    }

    fn banner(&self, word: &str) -> String {
        let (w, h, paths) = self.lockup(word, PAD, PAD);
        let (width, height) = (w + 2 * PAD, h + 2 * PAD);
        let head = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {width} {height}\" width=\"{width}\" \
             height=\"{height}\" shape-rendering=\"crispEdges\" role=\"img\" aria-label=\"byobot\">"
        );
        [vec![head], paths, vec!["</svg>".into()]].concat().join("\n") + "\n"
    }

    /// The app icon: the turtle centred on ink.
    fn icon(&self, size: usize, cell: usize) -> Vec<u8> {
        let turtle = self.turtle();
        let ink = rgb(&self.color('#'));
        let colors: Vec<(char, [u8; 3])> = self.palette().iter().map(|(k, h)| (*k, rgb(h))).collect();
        let (w, h) = (turtle[0].len() * cell, turtle.len() * cell);
        let (x0, y0) = ((size - w) / 2, (size - h) / 2);
        let rows = (0..size).map(|y| {
            let row = (y >= y0 && y < y0 + h).then(|| &turtle[(y - y0) / cell]);
            (0..size)
                .flat_map(|x| {
                    let c = row.filter(|_| x >= x0 && x < x0 + w).map(|r| r[(x - x0) / cell]);
                    c.and_then(|c| colors.iter().find(|(k, _)| *k == c)).map_or(ink, |(_, v)| *v)
                })
                .collect::<Vec<u8>>()
        });
        png(size, rows)
    }
}

/// `#RRGGBB` or `RRGGBB` as red, green and blue.
pub fn rgb(hex: &str) -> [u8; 3] {
    let hex = hex.trim_start_matches('#');
    [0, 2, 4].map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
}

fn svg_paths(grid: &Grid, x0: usize, y0: usize, size: usize, colors: &[(char, String)]) -> Vec<String> {
    let mut runs: Vec<(char, String)> = vec![];
    for (y, row) in grid.iter().enumerate() {
        let mut x = 0;
        while x < row.len() {
            let (c, start) = (row[x], x);
            while x < row.len() && row[x] == c {
                x += 1;
            }
            if !colors.iter().any(|(k, _)| *k == c) {
                continue;
            }
            let n = (x - start) * size;
            let d = format!("M{} {}h{n}v{size}h-{n}z", x0 + start * size, y0 + y * size);
            match runs.iter_mut().find(|(k, _)| *k == c) {
                Some((_, path)) => path.push_str(&d),
                None => runs.push((c, d)),
            }
        }
    }
    runs.iter()
        .map(|(c, d)| format!("<path fill=\"{}\" d=\"{d}\"/>", colors.iter().find(|(k, _)| k == c).unwrap().1))
        .collect()
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// A square 8-bit RGB PNG.
fn png(size: usize, rows: impl Iterator<Item = Vec<u8>>) -> Vec<u8> {
    let chunk = |kind: &[u8], data: &[u8]| {
        let body = [kind, data].concat();
        [&(data.len() as u32).to_be_bytes()[..], &body, &crc32(&body).to_be_bytes()].concat()
    };
    let raw: Vec<u8> = rows.flat_map(|r| std::iter::once(0).chain(r)).collect();
    let side = (size as u32).to_be_bytes();
    let header = [&side[..], &side, &[8, 2, 0, 0, 0]].concat();
    [
        &b"\x89PNG\r\n\x1a\n"[..],
        &chunk(b"IHDR", &header),
        &chunk(b"IDAT", &miniz_oxide::deflate::compress_to_vec_zlib(&raw, 9)),
        &chunk(b"IEND", &[]),
    ]
    .concat()
}

fn asset(mut contents: Value) -> String {
    contents["info"] = json!({"author": "xcode", "version": 1});
    serde_json::to_string_pretty(&contents).unwrap() + "\n"
}

fn srgb(hex: &str, dark: bool) -> Value {
    let [r, g, b] = rgb(hex).map(|c| format!("0x{c:02X}"));
    let color = json!({"color-space": "srgb", "components": {"red": r, "green": g, "blue": b, "alpha": "1.000"}});
    if dark {
        json!({"appearances": [{"appearance": "luminosity", "value": "dark"}], "idiom": "universal", "color": color})
    } else {
        json!({"idiom": "universal", "color": color})
    }
}

pub fn outputs() -> Vec<Output> {
    let m = Mascot(read_json("brand/mascot.json"));
    let assets = format!("{APP}/Assets.xcassets");
    let accent = &m.0["accent"];
    let (light, dark) = (accent["light"].as_str().unwrap(), accent["dark"].as_str().unwrap());
    vec![
        Output::text("brand/byobot_banner_light.svg", m.banner(&m.color('#'))),
        Output::text("brand/byobot_banner_dark.svg", m.banner(&m.color('w'))),
        Output::text(&format!("{APP}/Generated/Mascot.swift"), m.swift()),
        Output::text(&format!("{assets}/Contents.json"), asset(json!({}))),
        Output::text(
            &format!("{assets}/AppIcon.appiconset/Contents.json"),
            asset(
                json!({"images": [{"filename": "AppIcon.png", "idiom": "universal", "platform": "ios", "size": "1024x1024"}]}),
            ),
        ),
        Output { path: format!("{assets}/AppIcon.appiconset/AppIcon.png"), bytes: m.icon(1024, 30) },
        Output::text(
            &format!("{assets}/AccentColor.colorset/Contents.json"),
            asset(json!({"colors": [srgb(light, false), srgb(dark, true)]})),
        ),
        Output::text(
            &format!("{assets}/AccentFill.colorset/Contents.json"),
            asset(json!({"colors": [srgb(light, false)]})),
        ),
    ]
}
