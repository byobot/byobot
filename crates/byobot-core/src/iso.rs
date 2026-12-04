//! Times as Python's `datetime.fromisoformat` reads them, so a command takes every time the Python core took.

use jiff::Timestamp;
use jiff::civil::{DateTime, ISOWeekDate, Weekday};
use jiff::tz::{AmbiguousOffset, TimeZone};

use crate::wall::civil;

const SECOND: i64 = 1_000_000;
const DAY: i64 = 86_400 * SECOND;

/// A time as written: microseconds since 1970-01-01 on its own clock, and its UTC offset if it gives one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Written {
    pub wall: i64,
    pub offset: Option<i64>,
}

impl Written {
    /// Microseconds since the Unix epoch, for a time with an offset.
    pub fn instant(self) -> Option<i64> {
        self.offset.map(|o| self.wall - o)
    }
}

/// The time is outside years 1 to 9999.
#[derive(Debug, PartialEq, Eq)]
pub struct OutOfRange;

/// `YYYY-MM-DD`, `YYYYMMDD` or an ISO week date, then any one character and a time, read as CPython 3.13's C
/// `datetime.fromisoformat` reads them, which takes more than its pure Python twin: the UTF-8 bytes, ended by a NUL.
pub fn parse(s: &str) -> Option<Written> {
    if s.chars().count() < 7 {
        return None;
    }
    let b = Bytes(s.as_bytes());
    let len = s.len();
    let at = separator(b, len)?;
    let days = date(b, at)?;
    let (time, offset) =
        if len > at { time(b, at + (b.at(at).leading_ones() as usize).max(1), len)? } else { (0, None) };
    Some(Written { wall: days * DAY + time, offset })
}

/// A date as CPython 3.13's C `date.fromisoformat` reads it, in days since 1970-01-01.
pub fn date_of(s: &str) -> Option<i64> {
    matches!(s.len(), 7 | 8 | 10).then(|| date(Bytes(s.as_bytes()), s.len())).flatten()
}

/// The text with the NUL C reads past its end, and nothing beyond.
#[derive(Clone, Copy)]
struct Bytes<'a>(&'a [u8]);

impl Bytes<'_> {
    fn at(self, i: usize) -> u8 {
        self.0.get(i).copied().unwrap_or(0)
    }

    /// `n` digits from `i`, as `parse_digits` reads them.
    fn digits(self, i: usize, n: usize) -> Option<i64> {
        (i..i + n).try_fold(0, |v, j| self.at(j).is_ascii_digit().then(|| v * 10 + i64::from(self.at(j) - b'0')))
    }
}

/// Where the date ends, as `_find_isoformat_datetime_separator` decides it.
fn separator(b: Bytes, len: usize) -> Option<usize> {
    if len == 7 {
        return Some(7);
    }
    let digit = |i: usize| b.at(i).is_ascii_digit();
    Some(match (b.at(4), b.at(5)) {
        (b'-', b'W') if len > 8 && b.at(8) == b'-' => match len {
            9 => return None,
            _ if len > 10 && digit(10) => 8,
            _ => 10,
        },
        (b'-', b'W') => 8,
        (b'-', _) => 10,
        (b'W', _) => match (7..len).find(|&i| !digit(i)).unwrap_or(len) {
            end if end < 9 => end,
            end if end % 2 == 0 => 7,
            _ => 8,
        },
        _ => 8,
    })
}

/// The date before `len`, as days since 1970-01-01.
fn date(b: Bytes, len: usize) -> Option<i64> {
    let year = b.digits(0, 4)?;
    let sep = b.at(4) == b'-';
    let mut i = 4 + usize::from(sep);
    if b.at(i) == b'W' {
        let week = b.digits(i + 1, 2)?;
        i += 3;
        let mut day = 1;
        if i < len {
            if sep && b.at(i) != b'-' {
                return None;
            }
            day = b.digits(i + usize::from(sep), 1)?;
        }
        if !(1..=9999).contains(&year) {
            return None;
        }
        let weekday = Weekday::from_monday_one_offset(i8::try_from(day).ok()?).ok()?;
        let d = ISOWeekDate::new(i16::try_from(year).ok()?, i8::try_from(week).ok()?, weekday).ok()?.date();
        return days(d.year().into(), d.month().into(), d.day().into());
    }
    let month = b.digits(i, 2)?;
    i += 2;
    if sep && b.at(i) != b'-' {
        return None;
    }
    days(year, month, b.digits(i + usize::from(sep), 2)?)
}

/// Days since 1970-01-01 of a day that exists in years 1 to 9999.
fn days(y: i64, m: i64, d: i64) -> Option<i64> {
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let length = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if !(1..=9999).contains(&y) || !(1..=12).contains(&m) || d < 1 || d > length[(m - 1) as usize] {
        return None;
    }
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * m + 2) / 5 + d - 1;
    Some(era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468)
}

/// The time from `start` to `end` and its offset, both in microseconds.
fn time(b: Bytes, start: usize, end: usize) -> Option<(i64, Option<i64>)> {
    let tz = (start..end).find(|&i| matches!(b.at(i), b'Z' | b'+' | b'-')).unwrap_or(end);
    let ([h, m, s, us], rest) = clock(b, start, tz)?;
    if h > 23 || m > 59 || s > 59 {
        return None;
    }
    let at = ((h * 60 + m) * 60 + s) * SECOND + us;
    if tz == end {
        return (!rest).then_some((at, None));
    }
    if b.at(tz) == b'Z' {
        return (b.at(tz + 1) == 0).then_some((at, Some(0)));
    }
    let ([oh, om, os, ous], rest) = clock(b, tz + 1, end)?;
    let size = ((oh * 60 + om) * 60 + os) * SECOND + ous;
    if rest || size >= DAY {
        return None;
    }
    Some((at, Some(if b.at(tz) == b'-' { -size } else { size })))
}

/// `HH[:?MM[:?SS[{.,}fff[fff]]]]` from `start` to `end`, unchecked, as `parse_hh_mm_ss_ff` reads it: hours,
/// minutes, seconds and microseconds, and whether anything is left over.
fn clock(b: Bytes, start: usize, end: usize) -> Option<([i64; 4], bool)> {
    let mut out = [0; 4];
    let mut p = start;
    let mut sep = true;
    for i in 0..3 {
        out[i] = b.digits(p, 2)?;
        let c = b.at(p + 2);
        p += 3;
        if i == 0 {
            sep = c == b':';
        }
        if c == b'.' || c == b',' {
            break;
        } else if p >= end {
            return Some((out, c != 0));
        } else if sep && c == b':' {
            continue;
        } else if !sep {
            p -= 1;
        } else {
            return None;
        }
    }
    let n = end.checked_sub(p).filter(|&n| n > 0)?.min(6);
    out[3] = b.digits(p, n)? * 10_i64.pow(6 - n as u32);
    p += n;
    while b.at(p).is_ascii_digit() {
        p += 1;
    }
    Some((out, b.at(p) != 0))
}

/// A time as the Python core's `instant` reads it, every `Z` taken as `+00:00`.
pub fn instant(ts: &str) -> Option<Written> {
    parse(&ts.replace('Z', "+00:00"))
}

/// ISO 8601 to the millisecond, as Python's `isoformat(timespec="milliseconds")` writes it, `Z` for UTC.
pub fn stamp(wall: i64, offset: i64) -> String {
    let (y, m, d) = civil(wall.div_euclid(DAY));
    let t = wall.rem_euclid(DAY);
    let (sign, o) = if offset < 0 { ('-', -offset) } else { ('+', offset) };
    let mut out = format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}{sign}{:02}:{:02}",
        t / 3600 / SECOND,
        t / 60 / SECOND % 60,
        t / SECOND % 60,
        t / 1000 % 1000,
        o / 3600 / SECOND,
        o / 60 / SECOND % 60
    );
    if o % (60 * SECOND) != 0 {
        out += &format!(":{:02}", o / SECOND % 60);
        if o % SECOND != 0 {
            out += &format!(".{:06}", o % SECOND);
        }
    }
    out.replace("+00:00", "Z")
}

/// A time zone by its IANA name, looked up as it's spelled, as Python's zoneinfo looks one up where file names are.
pub fn zone(name: &str) -> Option<TimeZone> {
    TimeZone::get(name).ok().filter(|z| z.iana_name() == Some(name))
}

/// The offset `zone` gives a wall-clock time, as Python's `zoneinfo` does: in a gap or an overlap, the one in force
/// before the change.
fn offset_at_wall(zone: &TimeZone, wall: i64) -> Option<i64> {
    let (y, m, d) = civil(wall.div_euclid(DAY));
    let t = wall.rem_euclid(DAY);
    let at = DateTime::new(
        i16::try_from(y).ok()?,
        m as i8,
        d as i8,
        (t / 3600 / SECOND) as i8,
        (t / 60 / SECOND % 60) as i8,
        (t / SECOND % 60) as i8,
        (t % SECOND * 1000) as i32,
    )
    .ok()?;
    let offset = match zone.to_ambiguous_timestamp(at).offset() {
        AmbiguousOffset::Unambiguous { offset } => offset,
        AmbiguousOffset::Gap { before, .. } | AmbiguousOffset::Fold { before, .. } => before,
    };
    Some(i64::from(offset.seconds()) * SECOND)
}

/// An instant written in `zone`, if that falls in years 1 to 9999.
fn in_zone(zone: &TimeZone, instant: i64) -> Result<String, OutOfRange> {
    let (min, max) = (Timestamp::MIN.as_microsecond(), Timestamp::MAX.as_microsecond());
    let offset = i64::from(zone.to_offset(Timestamp::from_microsecond(instant.clamp(min, max)).unwrap()).seconds());
    let wall = instant + offset * SECOND;
    let year = civil(wall.div_euclid(DAY)).0;
    if !(1..=9999).contains(&year) {
        return Err(OutOfRange);
    }
    Ok(stamp(wall, offset * SECOND))
}

/// A time without an offset is local: in `zone`, else this machine's, and the offset in force then is written with
/// it. A time in UTC ("Z") is the same instant in `zone`, if there is one. Anything else stays as it is.
pub fn local(ts: &str, zone: Option<&TimeZone>) -> Result<Option<String>, OutOfRange> {
    let utc = ts.ends_with(['Z', 'z']);
    let read = if utc { parse(&format!("{}+00:00", &ts[..ts.len() - 1])) } else { parse(ts) };
    let Some(at) = read else { return Ok(None) };
    match (at.instant(), zone) {
        (Some(instant), Some(zone)) if utc => in_zone(zone, instant).map(Some),
        (Some(_), _) => Ok(None),
        (None, Some(zone)) => Ok(offset_at_wall(zone, at.wall).map(|o| stamp(at.wall, o))),
        (None, None) => {
            let system = TimeZone::system();
            let offset = offset_at_wall(&system, at.wall).ok_or(OutOfRange)?;
            in_zone(&system, at.wall - offset).map(Some)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> Option<String> {
        parse(s).map(|w| match w.offset {
            Some(o) => stamp(w.wall, o),
            None => stamp(w.wall, 0).replace('Z', ""),
        })
    }

    #[test]
    fn reads_what_python_reads() {
        let cases = [
            ("2026-03-02", Some("2026-03-02T00:00:00.000")),
            ("20260302T1000", Some("2026-03-02T10:00:00.000")),
            ("2026-03-02 10:00:05,5", Some("2026-03-02T10:00:05.500")),
            ("2026-03-02T10:00+05:30", Some("2026-03-02T10:00:00.000+05:30")),
            ("2026-03-02T10:00:00+0530", Some("2026-03-02T10:00:00.000+05:30")),
            ("2026-03-02T10Z", Some("2026-03-02T10:00:00.000Z")),
            ("2026-W10-1T10:00", Some("2026-03-02T10:00:00.000")),
            ("2026W101", Some("2026-03-02T00:00:00.000")),
            ("2026-03-02T10:00+05:99", Some("2026-03-02T10:00:00.000+06:39")),
            ("2026-03-02T24:00", None),
            ("2026-02-29", None),
            ("2026-0302", None),
            ("2026-03-02T10:00+24:00", None),
        ];
        for (s, out) in cases {
            assert_eq!(at(s).as_deref(), out, "{s}");
        }
    }

    #[test]
    fn local_times_take_the_zone() {
        let ny = TimeZone::get("America/New_York").unwrap();
        let local = |s| local(s, Some(&ny)).unwrap();
        assert_eq!(local("2026-03-02T10:00").as_deref(), Some("2026-03-02T10:00:00.000-05:00"));
        assert_eq!(local("2026-03-02T15:00Z").as_deref(), Some("2026-03-02T10:00:00.000-05:00"));
        assert_eq!(local("2026-03-08T02:30").as_deref(), Some("2026-03-08T02:30:00.000-05:00"));
        assert_eq!(local("2026-11-01T01:30").as_deref(), Some("2026-11-01T01:30:00.000-04:00"));
        assert_eq!(local("1850-01-01T00:00").as_deref(), Some("1850-01-01T00:00:00.000-04:56:02"));
        assert_eq!(local("2026-03-02T10:00-08:00"), None);
        assert_eq!(super::local("0001-01-01T00:00Z", Some(&ny)), Err(OutOfRange));
    }
}
