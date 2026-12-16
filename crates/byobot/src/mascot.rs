//! The robot turtle and the wordmark, drawn from their pixel grids in `brand/mascot.json` with half blocks, two
//! pixel rows per line.

use serde_json::Value;

const MASCOT: &str = include_str!("../../../brand/mascot.json");
const GAP: &str = "   ";

type Grid = Vec<Vec<char>>;

fn grid(rows: &Value) -> Grid {
    rows.as_array().into_iter().flatten().filter_map(Value::as_str).map(|r| r.chars().collect()).collect()
}

/// Each line of `grid` in half blocks, each pixel in its `color`, or the terminal's own where that is `None`.
fn half_blocks(grid: &Grid, color: impl Fn(char) -> Option<u64>) -> Vec<String> {
    let paint = |block: &str, fg: Option<u64>, bg: Option<u64>| match (fg, bg) {
        (None, None) => block.to_string(),
        (Some(f), None) => format!("\x1b[38;5;{f}m{block}\x1b[0m"),
        (fg, Some(b)) => format!("\x1b[38;5;{}m\x1b[48;5;{b}m{block}\x1b[0m", fg.unwrap_or(0)),
    };
    let mut lines = vec![];
    for pair in grid.chunks(2) {
        let mut line = String::new();
        for (i, &top) in pair[0].iter().enumerate() {
            let bottom = pair.get(1).and_then(|r| r.get(i)).copied().unwrap_or('.');
            line += &match (top != '.', bottom != '.') {
                (false, false) => " ".to_string(),
                (true, false) => paint("▀", color(top), None),
                (false, true) => paint("▄", color(bottom), None),
                (true, true) if color(top) == color(bottom) => paint("█", color(top), None),
                (true, true) => paint("▀", color(top), color(bottom)),
            };
        }
        lines.push(line);
    }
    lines
}

/// How wide stderr's terminal is, or 80 where it doesn't say.
pub fn columns() -> usize {
    match rustix::termios::tcgetwinsize(std::io::stderr()) {
        Ok(w) if w.ws_col > 0 => w.ws_col.into(),
        _ => 80,
    }
}

/// The idle turtle with the wordmark beside it and the version under the wordmark, for a terminal `columns` wide;
/// where the wordmark doesn't fit, the name is written out. `plain` draws it all in the terminal's own color.
pub fn banner(plain: bool, columns: usize) -> String {
    let Ok(m) = serde_json::from_str::<Value>(MASCOT) else { return String::new() };
    let mut turtle = grid(&m["grid"]);
    let (x, y) = (m["eyes_at"][0].as_u64().unwrap_or(0) as usize, m["eyes_at"][1].as_u64().unwrap_or(0) as usize);
    for (dy, row) in grid(&m["faces"]["idle"]).iter().enumerate() {
        for (dx, &c) in row.iter().enumerate() {
            if let Some(cell) = turtle.get_mut(y + dy).and_then(|r| r.get_mut(x + dx))
                && c != '.'
            {
                *cell = c;
            }
        }
    }
    let wordmark = grid(&m["wordmark"]);
    let beside = turtle[0].len() + GAP.len();
    let mut lines = half_blocks(&turtle, |c| if plain { None } else { m["palette"][c.to_string()]["xterm"].as_u64() });
    let mut side = if beside + wordmark[0].len() <= columns {
        half_blocks(&wordmark, |_| None)
    } else if plain {
        vec!["byobot".to_string()]
    } else {
        vec!["\x1b[1mbyobot\x1b[0m".to_string()]
    };
    let version = format!("version {}", env!("CARGO_PKG_VERSION"));
    side.push(if plain { version } else { format!("\x1b[2m{version}\x1b[0m") });
    let top = (lines.len() + 1).saturating_sub(side.len()) / 2;
    for (line, text) in lines.iter_mut().skip(top).zip(side) {
        *line = format!("{line}{GAP}{text}");
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn width(line: &str) -> usize {
        line.chars().count()
    }

    #[test]
    fn the_wordmark_sits_beside_the_turtle_with_the_version_under_it() {
        let m: Value = serde_json::from_str(MASCOT).unwrap();
        let (turtle, word) = (grid(&m["grid"]), grid(&m["wordmark"]));
        let wide = turtle[0].len() + GAP.len() + word[0].len();
        let plain = banner(true, wide);
        let lines: Vec<&str> = plain.lines().collect();
        assert_eq!(lines.len(), turtle.len().div_ceil(2));
        assert!(lines.iter().all(|l| width(l) <= wide));
        assert_eq!(lines.iter().filter(|l| width(l) == wide).count(), word.len().div_ceil(2));
        let version = lines.iter().position(|l| l.ends_with(&format!("version {}", env!("CARGO_PKG_VERSION"))));
        let last_word = lines.iter().rposition(|l| width(l) == wide);
        assert_eq!(version, last_word.map(|i| i + 1));
        assert!(banner(false, wide).contains("\x1b[38;5;"));
    }

    #[test]
    fn a_narrower_terminal_gets_the_name_written_out() {
        let m: Value = serde_json::from_str(MASCOT).unwrap();
        let wide = grid(&m["grid"])[0].len() + GAP.len() + grid(&m["wordmark"])[0].len();
        let plain = banner(true, wide - 1);
        assert!(plain.lines().all(|l| width(l) < wide));
        assert!(plain.lines().any(|l| l.ends_with("   byobot")));
        assert!(plain.contains(&format!("version {}", env!("CARGO_PKG_VERSION"))));
    }
}
