//! The robot turtle, drawn from its pixel grid in `brand/mascot.json` with half blocks, two pixel rows per line.

use serde_json::Value;

const MASCOT: &str = include_str!("../../../brand/mascot.json");

/// The idle turtle beside the version, for a terminal; `plain` draws it in one color.
pub fn banner(plain: bool) -> String {
    let Ok(m) = serde_json::from_str::<Value>(MASCOT) else { return String::new() };
    let mut grid: Vec<Vec<char>> =
        m["grid"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|r| r.chars().collect()).collect();
    let (x, y) = (m["eyes_at"][0].as_u64().unwrap_or(0) as usize, m["eyes_at"][1].as_u64().unwrap_or(0) as usize);
    for (dy, row) in m["faces"]["idle"].as_array().into_iter().flatten().filter_map(Value::as_str).enumerate() {
        for (dx, c) in row.chars().enumerate() {
            if let Some(cell) = grid.get_mut(y + dy).and_then(|r| r.get_mut(x + dx))
                && c != '.'
            {
                *cell = c;
            }
        }
    }
    let color = |c: char| m["palette"][c.to_string()]["xterm"].as_u64();
    let mut lines = vec![];
    for pair in grid.chunks(2) {
        let mut line = String::new();
        for (i, &top) in pair[0].iter().enumerate() {
            let bottom = pair.get(1).and_then(|r| r.get(i)).copied().unwrap_or('.');
            line += &match (top != '.', bottom != '.', plain) {
                (false, false, _) => " ".to_string(),
                (true, true, true) => "█".to_string(),
                (true, false, true) => "▀".to_string(),
                (false, true, true) => "▄".to_string(),
                (true, true, false) => {
                    format!("\x1b[38;5;{}m\x1b[48;5;{}m▀\x1b[0m", color(top).unwrap_or(0), color(bottom).unwrap_or(0))
                }
                (true, false, false) => format!("\x1b[38;5;{}m▀\x1b[0m", color(top).unwrap_or(0)),
                (false, true, false) => format!("\x1b[38;5;{}m▄\x1b[0m", color(bottom).unwrap_or(0)),
            };
        }
        lines.push(line);
    }
    let at = lines.len() / 2;
    lines[at] += &format!("   byobot {}", env!("CARGO_PKG_VERSION"));
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_is_as_wide_as_the_grid() {
        let m: Value = serde_json::from_str(MASCOT).unwrap();
        let width = m["grid"][0].as_str().unwrap().chars().count();
        let plain = banner(true);
        let lines: Vec<&str> = plain.lines().collect();
        assert_eq!(lines.len(), m["grid"].as_array().unwrap().len().div_ceil(2));
        for line in &lines {
            assert!(line.chars().count() == width || line.ends_with(&format!("byobot {}", env!("CARGO_PKG_VERSION"))));
        }
        assert!(banner(false).contains("\x1b[38;5;"));
    }
}
