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

/// How wide `terminal` is, or 80 where it doesn't say.
pub fn columns(terminal: impl std::os::fd::AsFd) -> usize {
    match rustix::termios::tcgetwinsize(terminal) {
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
    let color = |c: char| if plain { None } else { m["palette"][c.to_string()]["xterm"].as_u64() };
    let mut lines = half_blocks(&turtle, color);
    let mut side = if beside + wordmark[0].len() <= columns {
        half_blocks(&wordmark, |_| color('w'))
    } else {
        vec![color('w').map_or("byobot".to_string(), |white| format!("\x1b[1;38;5;{white}mbyobot\x1b[0m"))]
    };
    let top = lines.len().saturating_sub(side.len()) / 2;
    let version = format!("version {}", env!("CARGO_PKG_VERSION"));
    side.extend([String::new(), if plain { version } else { format!("\x1b[2m{version}\x1b[0m") }]);
    for (line, text) in lines.iter_mut().skip(top).zip(side) {
        *line = format!("{line}{GAP}{text}");
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: &str = "
      ▄███████▄▄
    ▄████████████▄▄▄▄▄▄▄
  ▄██████████████████████▄
 ▄████████████████████████   ██                   ██             ▄▄
 █████████████████████████   ██▀▀█▄ ██  ██ ▄█▀▀█▄ ██▀▀█▄ ▄█▀▀█▄ ▀██▀
 █████████████████████████   ██  ██ ▀█▄▄██ ██  ██ ██  ██ ██  ██  ██
█████████████████████████▀   ▀▀▀▀▀   ▄▄▄█▀  ▀▀▀▀  ▀▀▀▀▀   ▀▀▀▀    ▀▀▀
▀█████████████████████▀▀
 ██████████████████████      version {VERSION}
 ██████████████████████
 ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀";

    const NARROW: &str = "
      ▄███████▄▄
    ▄████████████▄▄▄▄▄▄▄
  ▄██████████████████████▄
 ▄████████████████████████
 █████████████████████████   byobot
 █████████████████████████
█████████████████████████▀   version {VERSION}
▀█████████████████████▀▀
 ██████████████████████
 ██████████████████████
 ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀";

    fn drawn(plain: bool, columns: usize) -> String {
        banner(plain, columns).lines().map(str::trim_end).collect::<Vec<_>>().join("\n")
    }

    fn expected(art: &str) -> String {
        art.replace("{VERSION}", env!("CARGO_PKG_VERSION"))
    }

    #[test]
    fn the_wordmark_sits_beside_the_turtle_with_the_version_under_it() {
        assert_eq!(drawn(true, 69), expected(WIDE));
        assert_eq!(drawn(true, 200), expected(WIDE));
    }

    #[test]
    fn the_name_is_white_and_the_version_dimmed_where_there_is_color() {
        let version = format!("version {}", env!("CARGO_PKG_VERSION"));
        assert!(banner(false, 80).contains(&format!("{GAP}\x1b[2m{version}\x1b[0m")));
        assert!(banner(false, 68).contains(&format!("{GAP}\x1b[1;38;5;231mbyobot\x1b[0m")));
        let wordmark = cells(banner(false, 80).lines().nth(4).unwrap()).split_off(29);
        assert!(wordmark.iter().any(|&(block, ..)| block != ' '));
        assert!(wordmark.iter().all(|&(block, fg, _)| block == ' ' || fg == Some(231)));
    }

    #[test]
    fn the_server_prompt_is_in_the_turtle_s_lighter_pink() {
        let m: Value = serde_json::from_str(MASCOT).unwrap();
        let pink = m["palette"]["h"]["xterm"].as_u64().unwrap();
        let prompt = include_str!("../../../deploy/shell.bash").lines().find(|l| l.contains("PS1='\\[")).unwrap();
        assert_eq!(prompt.matches(&format!("\\e[38;5;{pink}m")).count(), 2);
        assert_eq!(prompt.matches("\\e[38;5;").count(), 2);
    }

    #[test]
    fn a_narrower_terminal_gets_the_name_written_out() {
        assert_eq!(drawn(true, 68), expected(NARROW));
    }

    /// Each cell of a colored line: its block and its foreground and background colors.
    fn cells(line: &str) -> Vec<(char, Option<u64>, Option<u64>)> {
        let (mut cells, mut fg, mut bg, mut rest) = (vec![], None, None, line);
        while let Some(c) = rest.chars().next() {
            if let Some(code) = rest.strip_prefix("\x1b[") {
                let (code, after) = code.split_once('m').unwrap();
                match code.split(';').collect::<Vec<_>>()[..] {
                    ["0"] => (fg, bg) = (None, None),
                    ["38", "5", n] => fg = n.parse().ok(),
                    ["48", "5", n] => bg = n.parse().ok(),
                    _ => {}
                }
                rest = after;
            } else {
                cells.push((c, fg, bg));
                rest = &rest[c.len_utf8()..];
            }
        }
        cells
    }

    #[test]
    fn the_turtle_is_drawn_in_its_palette_with_its_idle_eyes() {
        let colored = banner(false, 80);
        let lines: Vec<_> = colored.lines().map(cells).collect();
        let (ink, pink) = (Some(234), Some(198));
        assert_eq!(lines[5][18], ('█', pink, None));
        assert_eq!(lines[5][19], ('█', ink, None));
        assert_eq!(lines[5][21], ('█', pink, None));
        assert_eq!(lines[4][18], ('▀', ink, pink));
        for (block, fg, bg) in lines.iter().flatten() {
            assert!(bg.is_none() || (*block == '▀' && fg != bg));
        }
    }

    #[test]
    fn columns_come_from_the_terminal_or_are_80() {
        use rustix::{pty, termios};
        let main = pty::openpt(pty::OpenptFlags::RDWR | pty::OpenptFlags::NOCTTY).unwrap();
        pty::grantpt(&main).unwrap();
        pty::unlockpt(&main).unwrap();
        let path = pty::ptsname(&main, Vec::new()).unwrap();
        let terminal = std::fs::OpenOptions::new().read(true).write(true).open(path.to_str().unwrap()).unwrap();
        let size = |ws_col| termios::Winsize { ws_row: 24, ws_col, ws_xpixel: 0, ws_ypixel: 0 };
        termios::tcsetwinsize(&terminal, size(50)).unwrap();
        assert_eq!(columns(&terminal), 50);
        termios::tcsetwinsize(&terminal, size(0)).unwrap();
        assert_eq!(columns(&terminal), 80);
        assert_eq!(columns(std::fs::File::open("/dev/null").unwrap()), 80);
    }
}
