//! The readme banners, the server pages' mark, an invite's picture, and the app's turtle, palette and icon, from the mascot's pixel grid
//! in `brand/mascot.json`.

use serde_json::{Value, json};

use crate::{Output, banner, read_json};

const APP: &str = "apps/ios/Byobot";
/// The turtle's pixel is sized so the turtle spans the wordmark's rows, b to y.
const WORD_CELL: usize = 21;
const GAP: usize = 66;
/// The pages' mark sits smaller on screen, so its turtle stands further from the wordmark.
const MARK_GAP: usize = 132;
const PAD: usize = 64;

type Grid = Vec<Vec<char>>;
/// An animation's frames and how long each holds, in seconds.
type Frames = Vec<(Grid, f64)>;

struct Mascot(Value);

fn grid(rows: &Value) -> Result<Grid, String> {
    let rows = rows.as_array().ok_or("a mascot grid is a list")?;
    rows.iter().map(|r| Ok(r.as_str().ok_or("a mascot row is text")?.chars().collect())).collect()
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

fn int(v: &Value) -> Result<usize, String> {
    Ok(v.as_u64().ok_or("a mascot count isn't a number")? as usize)
}

fn hold(v: &Value) -> Result<f64, String> {
    v.as_f64().ok_or_else(|| "a mascot hold isn't a number".into())
}

impl Mascot {
    fn palette(&self) -> Result<Vec<(char, String)>, String> {
        let palette = self.0["palette"].as_object().ok_or("the mascot palette is an object")?;
        palette
            .iter()
            .map(|(k, v)| {
                let key = k.chars().next().ok_or_else(|| format!("palette key {k} is empty"))?;
                let hex = v["hex"].as_str().ok_or_else(|| format!("palette {k} has no hex"))?;
                Ok((key, hex.into()))
            })
            .collect()
    }

    fn color(&self, key: char) -> Result<String, String> {
        self.palette()?
            .into_iter()
            .find(|(k, _)| *k == key)
            .map(|(_, hex)| hex)
            .ok_or_else(|| format!("the mascot has no color {key}"))
    }

    fn faces(&self) -> Result<Vec<String>, String> {
        Ok(self.0["faces"].as_object().ok_or("the mascot faces are an object")?.keys().cloned().collect())
    }

    fn eyes(&self, grid: &mut Grid, eyes: &Grid) -> Result<(), String> {
        let at = &self.0["eyes_at"];
        stamp(grid, int(&at[0])?, int(&at[1])?, eyes);
        Ok(())
    }

    fn face(&self, face: &str) -> Result<Grid, String> {
        grid(&self.0["faces"][face])
    }

    fn pixels(&self, face: &str) -> Result<Grid, String> {
        let mut out = grid(&self.0["grid"])?;
        self.eyes(&mut out, &self.face(face)?)?;
        if face == "sleeping" {
            stamp(&mut out, 23, 0, &grid(&self.0["zzz"])?);
        }
        Ok(out)
    }

    /// The idle turtle without its empty rows.
    fn turtle(&self) -> Result<Grid, String> {
        Ok(self.pixels("idle")?.into_iter().filter(|r| r.iter().any(|&c| c != '.')).collect())
    }

    /// A walk frame: the raised feet a pixel off the ground and the shell a pixel up.
    fn step(&self, raised: &[Value]) -> Result<Grid, String> {
        let mut out = self.pixels("idle")?;
        for foot in raised {
            let span = &self.0["feet"][int(foot)?];
            let feet = int(&span[0])?..int(&span[1])?;
            for y in 20..22 {
                let below = out[y + 1][feet.clone()].to_vec();
                out[y][feet.clone()].copy_from_slice(&below);
            }
            out[22][feet].fill('.');
        }
        if raised.is_empty() {
            return Ok(out);
        }
        let mut up = out[1..17].to_vec();
        up.push(out[16].clone());
        up.extend_from_slice(&out[17..]);
        Ok(up)
    }

    /// A squat frame, 28 by 24: the legs `bend` pixels shorter under a barbell, feet on the last row.
    fn squat(&self, bend: usize) -> Result<Grid, String> {
        let barbell = grid(&self.0["squat"]["barbell"])?;
        let all = self.pixels("training")?;
        let dropped = &[2, 1][..bend];
        let mut rows = all[..18].to_vec();
        rows.extend(all[18..22].iter().enumerate().filter(|(i, _)| !dropped.contains(i)).map(|(_, r)| r.clone()));
        rows.extend_from_slice(&all[22..]);
        let mut out = blank(barbell[0].len(), 24);
        stamp(&mut out, 2, 24 - rows.len(), &rows);
        stamp(&mut out, 0, bend, &barbell);
        Ok(out)
    }

    /// Dozing, 30 by 29: the sleeping turtle breathing, two z's drifting up and right as they fade.
    fn doze(&self, frame: usize) -> Result<Grid, String> {
        let frames = int(&self.0["doze"]["frames"])?;
        let mut body = grid(&self.0["grid"])?;
        self.eyes(&mut body, &self.face("sleeping")?)?;
        if frame >= frames / 2 {
            let breath = body[16].clone();
            body.insert(17, breath);
        }
        let mut out = blank(30, 29);
        stamp(&mut out, 0, 29 - body.len(), &body);
        let zzz = grid(&self.0["zzz"])?;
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
        Ok(out)
    }

    fn swift(&self) -> Result<String, String> {
        let faces = self.faces()?;
        let mut lines = banner("brand/mascot.json", "the mascot");
        lines.extend([
            "import SwiftUI".into(),
            String::new(),
            "enum Mascot {".into(),
            format!("    enum Face {{ case {} }}", faces.join(", ")),
            String::new(),
            "    static let colors: [Character: Color] = [".into(),
        ]);
        for (key, hex) in self.palette()? {
            let [r, g, b] = rgb(&hex)?;
            lines.push(format!("        \"{key}\": Color(red: {r} / 255, green: {g} / 255, blue: {b} / 255),"));
        }
        lines.extend(["    ]".into(), String::new(), "    static func grid(_ face: Face) -> [String] {".into()]);
        lines.push("        switch face {".into());
        for face in &faces {
            lines.push(format!("        case .{face}:"));
            lines.push("            return [".into());
            lines.extend(text(&self.pixels(face)?).iter().map(|r| format!("                \"{r}\",")));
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
        let raised = walk["raised"].as_array().ok_or("the walk has no raised frames")?;
        for raised in raised {
            lines.push("        [".into());
            let frame = raised.as_array().ok_or("a walk frame isn't a list")?;
            lines.extend(text(&self.step(frame)?).iter().map(|r| format!("            \"{r}\",")));
            lines.push("        ],".into());
        }
        lines.extend(["    ]".into(), format!("    static let walkStep = {:?}", hold(&walk["hold"])?)]);
        let frames =
            |key: &str| self.0[key]["frames"].as_array().cloned().ok_or_else(|| format!("{key} has no frames"));
        let doze_hold = hold(&self.0["doze"]["hold"])?;
        let timed: [(&str, &str, Frames); 2] = [
            (
                "squat",
                "A squat rep under a barbell",
                frames("squat")?
                    .iter()
                    .map(|f| Ok((self.squat(int(&f["bend"])?)?, hold(&f["hold"])?)))
                    .collect::<Result<_, String>>()?,
            ),
            (
                "doze",
                "Asleep, the shell breathing as two z's drift up",
                (0..int(&self.0["doze"]["frames"])?)
                    .map(|f| Ok((self.doze(f)?, doze_hold)))
                    .collect::<Result<_, String>>()?,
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
        lines.extend([
            String::new(),
            "    /// The wordmark, in any one color.".into(),
            "    static let wordmark: [String] = [".into(),
        ]);
        lines.extend(text(&grid(&self.0["wordmark"])?).iter().map(|r| format!("        \"{r}\",")));
        lines.extend(["    ]".into(), "}".into()]);
        Ok(lines.join("\n") + "\n")
    }

    fn lockup(&self, word: &str, x0: usize, y0: usize, gap: usize) -> Result<(usize, usize, Vec<String>), String> {
        let turtle = self.turtle()?;
        let wordmark = grid(&self.0["wordmark"])?;
        let height = wordmark.len() * WORD_CELL;
        if !height.is_multiple_of(turtle.len()) {
            return Err(format!("{} turtle rows don't evenly span the wordmark's {height}", turtle.len()));
        }
        let cell = height / turtle.len();
        let word_x = x0 + turtle[0].len() * cell + gap;
        let mut paths = svg_paths(&turtle, x0, y0, cell, &self.palette()?)?;
        paths.extend(svg_paths(&wordmark, word_x, y0, WORD_CELL, &[('#', word.into())])?);
        Ok((word_x + wordmark[0].len() * WORD_CELL - x0, height, paths))
    }

    fn banner(&self, word: &str) -> Result<String, String> {
        let (w, h, paths) = self.lockup(word, PAD, PAD, GAP)?;
        let (width, height) = (w + 2 * PAD, h + 2 * PAD);
        Ok(svg(&format!("viewBox=\"0 0 {width} {height}\" width=\"{width}\" height=\"{height}\""), paths))
    }

    /// The lockup for the server's pages: unpadded, sized by the page, the wordmark in the text's color.
    fn mark(&self) -> Result<String, String> {
        let (w, h, paths) = self.lockup("currentColor", 0, 0, MARK_GAP)?;
        Ok(svg(&format!("viewBox=\"0 0 {w} {h}\""), paths))
    }

    /// The turtle alone, a unit a pixel, for the docs' header.
    fn turtle_svg(&self) -> Result<String, String> {
        let turtle = self.turtle()?;
        let paths = svg_paths(&turtle, 0, 0, 1, &self.palette()?)?;
        Ok(svg(&format!("viewBox=\"0 0 {} {}\"", turtle[0].len(), turtle.len()), paths))
    }

    /// Happy, looking up at the invite that comes out of its open shell.
    fn invited(&self) -> Result<Grid, String> {
        let invite = &self.0["invite"];
        let up = int(&invite["up"])?;
        let mut out = grid(&self.0["grid"])?;
        let at = &self.0["eyes_at"];
        stamp(&mut out, int(&at[0])?, int(&at[1])? - int(&invite["eyes_up"])?, &self.face("happy")?);
        out.splice(0..0, blank(out[0].len(), up));
        stamp(&mut out, 0, 0, &grid(&invite["over"])?);
        Ok(out)
    }

    /// A picture of `size`: the drawing centred on ink, `cell` pixels to one of its own.
    fn on_ink(&self, drawing: &Grid, size: (usize, usize), cell: usize) -> Result<Vec<u8>, String> {
        let ink = rgb(&self.color('#')?)?;
        let colors: Vec<(char, [u8; 3])> =
            self.palette()?.iter().map(|(k, h)| Ok((*k, rgb(h)?))).collect::<Result<_, String>>()?;
        let (w, h) = (drawing[0].len() * cell, drawing.len() * cell);
        let (x0, y0) = ((size.0 - w) / 2, (size.1 - h) / 2);
        let rows = (0..size.1).map(|y| {
            let row = (y >= y0 && y < y0 + h).then(|| &drawing[(y - y0) / cell]);
            (0..size.0)
                .flat_map(|x| {
                    let c = row.filter(|_| x >= x0 && x < x0 + w).map(|r| r[(x - x0) / cell]);
                    c.and_then(|c| colors.iter().find(|(k, _)| *k == c)).map_or(ink, |(_, v)| *v)
                })
                .collect::<Vec<u8>>()
        });
        Ok(png(size, rows))
    }
}

/// `#RRGGBB` or `RRGGBB` as red, green and blue.
pub fn rgb(hex: &str) -> Result<[u8; 3], String> {
    let hex = hex.trim_start_matches('#');
    let byte = |i: usize| {
        let digits = hex.get(i..i + 2).ok_or_else(|| format!("{hex} isn't a color"))?;
        u8::from_str_radix(digits, 16).map_err(|e| format!("{hex}: {e}"))
    };
    Ok([byte(0)?, byte(2)?, byte(4)?])
}

fn svg(size: &str, paths: Vec<String>) -> String {
    let head = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" {size} shape-rendering=\"crispEdges\" role=\"img\" \
         aria-label=\"byobot\">"
    );
    [vec![head], paths, vec!["</svg>".into()]].concat().join("\n") + "\n"
}

fn svg_paths(grid: &Grid, x0: usize, y0: usize, size: usize, colors: &[(char, String)]) -> Result<Vec<String>, String> {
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
        .map(|(c, d)| {
            let fill = colors
                .iter()
                .find(|(k, _)| k == c)
                .map(|(_, hex)| hex.as_str())
                .ok_or_else(|| format!("the mascot has no color {c}"))?;
            Ok(format!("<path fill=\"{fill}\" d=\"{d}\"/>"))
        })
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

/// An 8-bit RGB PNG, `size` its width and height.
fn png(size: (usize, usize), rows: impl Iterator<Item = Vec<u8>>) -> Vec<u8> {
    let chunk = |kind: &[u8], data: &[u8]| {
        let body = [kind, data].concat();
        [&(data.len() as u32).to_be_bytes()[..], &body, &crc32(&body).to_be_bytes()].concat()
    };
    let raw: Vec<u8> = rows.flat_map(|r| std::iter::once(0).chain(r)).collect();
    let [width, height] = [size.0, size.1].map(|n| (n as u32).to_be_bytes());
    let header = [&width[..], &height, &[8, 2, 0, 0, 0]].concat();
    [
        &b"\x89PNG\r\n\x1a\n"[..],
        &chunk(b"IHDR", &header),
        &chunk(b"IDAT", &miniz_oxide::deflate::compress_to_vec_zlib(&raw, 9)),
        &chunk(b"IEND", &[]),
    ]
    .concat()
}

fn asset(mut contents: Value) -> Result<String, String> {
    contents["info"] = json!({"author": "xcode", "version": 1});
    Ok(serde_json::to_string_pretty(&contents).map_err(|e| e.to_string())? + "\n")
}

fn srgb(hex: &str, dark: bool) -> Result<Value, String> {
    let [r, g, b] = rgb(hex)?.map(|c| format!("0x{c:02X}"));
    let color = json!({"color-space": "srgb", "components": {"red": r, "green": g, "blue": b, "alpha": "1.000"}});
    Ok(if dark {
        json!({"appearances": [{"appearance": "luminosity", "value": "dark"}], "idiom": "universal", "color": color})
    } else {
        json!({"idiom": "universal", "color": color})
    })
}

pub fn outputs() -> Result<Vec<Output>, String> {
    let m = Mascot(read_json("brand/mascot.json")?);
    let assets = format!("{APP}/Assets.xcassets");
    let accent = &m.0["accent"];
    let light = accent["light"].as_str().ok_or("the accent has no light color")?;
    let dark = accent["dark"].as_str().ok_or("the accent has no dark color")?;
    Ok(vec![
        Output::text("brand/byobot_banner_light.svg", m.banner(&m.color('#')?)?),
        Output::text("brand/byobot_banner_dark.svg", m.banner(&m.color('w')?)?),
        Output::text("brand/byobot_mark.svg", m.mark()?),
        Output::text("brand/byobot_turtle.svg", m.turtle_svg()?),
        Output::text(&format!("{APP}/Generated/Mascot.swift"), m.swift()?),
        Output::text(&format!("{assets}/Contents.json"), asset(json!({}))?),
        Output::text(
            &format!("{assets}/AppIcon.appiconset/Contents.json"),
            asset(json!({
                "images": [{
                    "filename": "AppIcon.png",
                    "idiom": "universal",
                    "platform": "ios",
                    "size": "1024x1024"
                }]
            }))?,
        ),
        Output {
            path: format!("{assets}/AppIcon.appiconset/AppIcon.png"),
            bytes: m.on_ink(&m.turtle()?, (1024, 1024), 35)?,
        },
        Output { path: "crates/byobot/src/host/invite.png".into(), bytes: m.on_ink(&m.invited()?, (1140, 800), 20)? },
        Output::text(
            &format!("{assets}/AccentColor.colorset/Contents.json"),
            asset(json!({"colors": [srgb(light, false)?, srgb(dark, true)?]}))?,
        ),
        Output::text(
            &format!("{assets}/AccentFill.colorset/Contents.json"),
            asset(json!({"colors": [srgb(light, false)?]}))?,
        ),
    ])
}

#[cfg(test)]
mod tests {
    use regex::Regex;

    use super::*;

    /// The dark background in the docs' theme or the server pages' style.
    fn dark_background(text: &str) -> Option<String> {
        let re = Regex::new(
            r"(?s)(?:\.coal, \.navy, \.ayu \{[^}]*?--bg: |prefers-color-scheme:dark\)\{:root\{--bg:)(#[0-9A-Fa-f]{6})",
        )
        .unwrap();
        re.captures(text).map(|c| c[1].to_uppercase())
    }

    #[test]
    fn dark_pages_sit_on_the_turtles_ink() {
        let ink = Mascot(read_json("brand/mascot.json").unwrap()).color('#').unwrap();
        for path in ["docs/theme/byobot.css", "crates/byobot/src/host/pages.rs"] {
            let text = std::fs::read_to_string(crate::root().unwrap().join(path)).unwrap();
            assert_eq!(dark_background(&text), Some(ink.clone()), "{path}");
        }
        assert_eq!(
            dark_background(".coal, .navy, .ayu {\n    --surface: #1F2026;\n    --bg: #120d16;"),
            Some("#120D16".into())
        );
    }

    #[test]
    fn the_turtle_spans_the_wordmark_or_the_lockup_is_refused() {
        let mut m = Mascot(read_json("brand/mascot.json").unwrap());
        let (_, height, _) = m.lockup("#000", 0, 0, 0).unwrap();
        assert_eq!(height, grid(&m.0["wordmark"]).unwrap().len() * WORD_CELL);
        assert_eq!(height % m.turtle().unwrap().len(), 0);
        let rows = m.0["grid"].as_array_mut().unwrap();
        let foot = rows.iter().rev().find(|r| r.as_str().unwrap().contains(|c| c != '.')).unwrap().clone();
        rows.push(foot);
        assert!(m.lockup("#000", 0, 0, 0).is_err());
    }
}
