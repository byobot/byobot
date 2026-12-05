//! RFC 3339 timestamps, read and written without any library.

/// A moment and the UTC offset it was written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Written {
    pub micros: i64,
    pub offset_minutes: i32,
}

/// `YYYY-MM-DDTHH:MM:SS[.ffffff](Z|±HH:MM)`, at most six fraction digits; anything else, or no offset, is not a
/// moment.
pub fn parse(text: &str) -> Option<Written> {
    let b = text.as_bytes();
    let digits = |from: usize, n: usize| -> Option<i64> {
        let part = b.get(from..from + n)?;
        part.iter().all(u8::is_ascii_digit).then(|| part.iter().fold(0, |acc, d| acc * 10 + i64::from(d - b'0')))
    };
    let sep = |at: usize, c: u8| b.get(at) == Some(&c);
    if !(sep(4, b'-') && sep(7, b'-') && sep(10, b'T') && sep(13, b':') && sep(16, b':')) {
        return None;
    }
    let (y, m, d) = (digits(0, 4)?, digits(5, 2)?, digits(8, 2)?);
    let (h, mi, s) = (digits(11, 2)?, digits(14, 2)?, digits(17, 2)?);
    if !(1..=12).contains(&m) || d < 1 || d > month_days(y, m) || h > 23 || mi > 59 || s > 59 {
        return None;
    }
    let mut at = 19;
    let mut micros = 0;
    if sep(at, b'.') {
        let n = b[at + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
        if !(1..=6).contains(&n) {
            return None;
        }
        micros = digits(at + 1, n)? * 10_i64.pow(6 - n as u32);
        at += 1 + n;
    }
    let offset_minutes = match b.get(at..)? {
        [b'Z'] => 0,
        [sign @ (b'+' | b'-'), _, _, b':', _, _] => {
            let (oh, om) = (digits(at + 1, 2)?, digits(at + 4, 2)?);
            if oh > 23 || om > 59 {
                return None;
            }
            let minutes = (oh * 60 + om) as i32;
            if *sign == b'-' { -minutes } else { minutes }
        }
        _ => return None,
    };
    let local = ((days(y, m, d) * 24 + h) * 60 + mi) * 60 + s;
    Some(Written { micros: (local - i64::from(offset_minutes) * 60) * 1_000_000 + micros, offset_minutes })
}

/// The time as written in a zone `offset_minutes` from UTC: one without an offset is read there, and one in UTC
/// (`Z`) is the same moment written there. Anything else stays as it is: `None`.
pub fn in_zone(text: &str, offset_minutes: i32) -> Option<String> {
    if let Some(t) = parse(text) {
        return text.ends_with(['Z', 'z']).then(|| format(t.micros, offset_minutes));
    }
    let wall = parse(&format!("{text}Z"))?.micros;
    Some(format(wall - i64::from(offset_minutes) * 60_000_000, offset_minutes))
}

pub fn millis(text: &str) -> Option<i64> {
    parse(text).map(|t| t.micros.div_euclid(1000))
}

/// The moment as written in `offset_minutes`, to the millisecond, `Z` for UTC.
pub fn format(micros: i64, offset_minutes: i32) -> String {
    let local = micros + i64::from(offset_minutes) * 60_000_000;
    let (date, of_day) = (local.div_euclid(86_400_000_000), local.rem_euclid(86_400_000_000));
    let (y, m, d) = civil(date);
    let (s, ms) = (of_day / 1_000_000, of_day / 1000 % 1000);
    let offset = match offset_minutes {
        0 => "Z".to_string(),
        o => format!("{}{:02}:{:02}", if o < 0 { '-' } else { '+' }, o.abs() / 60, o.abs() % 60),
    };
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{ms:03}{offset}", s / 3600, s / 60 % 60, s % 60)
}

fn leap(y: i64) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn month_days(y: i64, m: i64) -> i64 {
    match m {
        2 if leap(y) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Days from 1970-01-01, counted month by month.
fn days(y: i64, m: i64, d: i64) -> i64 {
    let years: i64 = if y >= 1970 {
        (1970..y).map(|y| if leap(y) { 366 } else { 365 }).sum()
    } else {
        -(y..1970).map(|y| if leap(y) { 366 } else { 365 }).sum::<i64>()
    };
    years + (1..m).map(|m| month_days(y, m)).sum::<i64>() + d - 1
}

fn civil(mut days: i64) -> (i64, i64, i64) {
    let mut y = 1970;
    while days < 0 {
        y -= 1;
        days += if leap(y) { 366 } else { 365 };
    }
    while days >= if leap(y) { 366 } else { 365 } {
        days -= if leap(y) { 366 } else { 365 };
        y += 1;
    }
    let mut m = 1;
    while days >= month_days(y, m) {
        days -= month_days(y, m);
        m += 1;
    }
    (y, m, days + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_moments() {
        let t = parse("2026-03-02T23:30:00.5-05:00").unwrap();
        assert_eq!(format(t.micros, 0), "2026-03-03T04:30:00.500Z");
        assert_eq!(format(t.micros, t.offset_minutes), "2026-03-02T23:30:00.500-05:00");
        assert_eq!(parse("2024-02-29T00:00:00Z").map(|t| format(t.micros, 0)).unwrap(), "2024-02-29T00:00:00.000Z");
        assert_eq!(format(-1000, 0), "1969-12-31T23:59:59.999Z");
        assert_eq!(in_zone("2026-03-02T23:30:00", 540).unwrap(), "2026-03-02T23:30:00.000+09:00");
        assert_eq!(in_zone("2026-03-02T23:30:00Z", 540).unwrap(), "2026-03-03T08:30:00.000+09:00");
        assert_eq!(in_zone("2026-03-02T23:30:00-05:00", 540), None);
        for bad in ["2026-02-29T00:00:00Z", "2026-03-02T10:00:00", "2026-03-02 10:00Z", "2026-03-02T24:00:00Z"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }
}
