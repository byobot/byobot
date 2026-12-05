//! Times as RFC 3339 writes them.

use jiff::Timestamp;
use jiff::civil::DateTime;
use jiff::tz::{AmbiguousOffset, TimeZone};

const SECOND: i64 = 1_000_000;
const MINUTE: i64 = 60 * SECOND;
const DAY: i64 = 86_400 * SECOND;

/// A moment and the UTC offset it's written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    pub micros: i64,
    pub offset_minutes: i32,
}

impl Moment {
    /// This machine's clock, in its own offset.
    pub fn now() -> Moment {
        let now = Timestamp::now();
        Moment { micros: now.as_microsecond(), offset_minutes: minutes(TimeZone::system().to_offset(now).seconds()) }
    }

    pub fn millis(self) -> i64 {
        self.micros.div_euclid(1000)
    }

    /// The day the moment falls on in its own offset, as `YYYY-MM-DD`.
    pub fn date(self) -> String {
        day(self.wall().div_euclid(DAY))
    }

    fn wall(self) -> i64 {
        self.micros + i64::from(self.offset_minutes) * MINUTE
    }

    /// RFC 3339 to the millisecond in the moment's own offset, `Z` for UTC.
    pub fn stamp(self) -> String {
        self.written(3)
    }

    /// As `stamp`, but to the microsecond when the moment falls between milliseconds.
    fn exact(self) -> String {
        self.written(if self.micros % 1000 == 0 { 3 } else { 6 })
    }

    fn written(self, digits: u32) -> String {
        let t = self.wall().rem_euclid(DAY);
        let (s, fraction) = (t / SECOND, t % SECOND / 10_i64.pow(6 - digits));
        let offset = match self.offset_minutes {
            0 => "Z".to_string(),
            o => format!("{}{:02}:{:02}", if o < 0 { '-' } else { '+' }, o.abs() / 60, o.abs() % 60),
        };
        let width = digits as usize;
        format!("{}T{:02}:{:02}:{:02}.{fraction:0width$}{offset}", self.date(), s / 3600, s / 60 % 60, s % 60)
    }
}

/// A time as written: microseconds since 1970-01-01 on its own clock, and its offset in minutes if it gives one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Written {
    pub wall: i64,
    pub offset: Option<i32>,
}

impl Written {
    pub fn moment(self) -> Option<Moment> {
        let offset = self.offset?;
        Some(Moment { micros: self.wall - i64::from(offset) * MINUTE, offset_minutes: offset })
    }
}

/// A timestamp as the contract writes one, `YYYY-MM-DDTHH:MM:SS[.ffffff](Z|±HH:MM)` with at most six fraction
/// digits, on a day the calendar has; its offset may be left off for a local time.
pub fn parse(s: &str) -> Option<Written> {
    let b = s.as_bytes();
    let at = |i: usize, c: u8| b.get(i) == Some(&c);
    if !at(10, b'T') || !at(13, b':') || !at(16, b':') {
        return None;
    }
    let day = date(s.get(..10)?)?;
    let (h, m, sec) = (number(&b[11..13], 23)?, number(&b[14..16], 59)?, number(b.get(17..19)?, 59)?);
    let mut micros = 0;
    let mut i = 19;
    if at(i, b'.') {
        let n = b[i + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
        if !(1..=6).contains(&n) {
            return None;
        }
        micros = number(&b[i + 1..i + 1 + n], i64::MAX)? * 10_i64.pow(6 - n as u32);
        i += 1 + n;
    }
    let offset = match &b[i..] {
        [] => None,
        [b'Z'] => Some(0),
        [sign @ (b'+' | b'-'), oh @ .., b':', _, _] if oh.len() == 2 => {
            let minutes = number(oh, 23)? * 60 + number(&b[b.len() - 2..], 59)?;
            Some((if *sign == b'-' { -minutes } else { minutes }) as i32)
        }
        _ => return None,
    };
    Some(Written { wall: day * DAY + ((h * 60 + m) * 60 + sec) * SECOND + micros, offset })
}

/// A `YYYY-MM-DD` day that exists, as days since 1970-01-01.
pub fn date(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let (y, m, d) = (number(&b[..4], 9999)?, number(&b[5..7], 12)?, number(&b[8..10], 31)?);
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let length = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if m < 1 || d < 1 || d > length[(m - 1) as usize] {
        return None;
    }
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * m + 2) / 5 + d - 1;
    Some(era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468)
}

/// The day `days` after 1970-01-01, as `YYYY-MM-DD`.
pub fn day(days: i64) -> String {
    let (y, m, d) = civil(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Decimal digits, at most `max`.
fn number(b: &[u8], max: i64) -> Option<i64> {
    let n = b.iter().try_fold(0_i64, |n, c| c.is_ascii_digit().then(|| n * 10 + i64::from(c - b'0')))?;
    (n <= max).then_some(n)
}

/// The date `days` after 1970-01-01, in the proleptic Gregorian calendar.
pub(crate) fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// The time falls outside years 0000 to 9999.
#[derive(Debug, PartialEq, Eq)]
pub struct OutOfRange;

/// A time zone by its exact IANA name.
pub fn zone(name: &str) -> Option<TimeZone> {
    TimeZone::get(name).ok().filter(|z| z.iana_name() == Some(name))
}

/// A time without an offset is local: in `zone`, else this machine's, written with the offset in force then (in a
/// gap or an overlap, the one before the change). A time in UTC (`Z`) is the same instant in `zone`, if there is
/// one. Anything else stays as it is. The microseconds given are kept.
pub fn local(ts: &str, zone: Option<&TimeZone>) -> Result<Option<String>, OutOfRange> {
    let Some(at) = parse(ts) else { return Ok(None) };
    let moment = match (at.offset, zone) {
        (Some(0), Some(zone)) if ts.ends_with('Z') => {
            let instant = Timestamp::from_microsecond(at.wall).map_err(|_| OutOfRange)?;
            Moment { micros: at.wall, offset_minutes: minutes(zone.to_offset(instant).seconds()) }
        }
        (Some(_), _) => return Ok(None),
        (None, zone) => {
            let zone = zone.cloned().unwrap_or_else(TimeZone::system);
            let offset = minutes(offset_at_wall(&zone, at.wall).ok_or(OutOfRange)?);
            Moment { micros: at.wall - i64::from(offset) * MINUTE, offset_minutes: offset }
        }
    };
    let year = civil(moment.wall().div_euclid(DAY)).0;
    if (0..=9999).contains(&year) { Ok(Some(moment.exact())) } else { Err(OutOfRange) }
}

/// An offset in whole minutes, as RFC 3339 writes one.
fn minutes(seconds: i32) -> i32 {
    seconds / 60
}

/// The offset in seconds that `zone` gives a wall-clock time: in a gap or an overlap, the one before the change.
fn offset_at_wall(zone: &TimeZone, wall: i64) -> Option<i32> {
    let (y, m, d) = civil(wall.div_euclid(DAY));
    let t = wall.rem_euclid(DAY);
    let at = DateTime::new(
        i16::try_from(y).ok()?,
        m as i8,
        d as i8,
        (t / 3600 / SECOND) as i8,
        (t / MINUTE % 60) as i8,
        (t / SECOND % 60) as i8,
        0, // zones change on whole seconds
    )
    .ok()?;
    let offset = match zone.to_ambiguous_timestamp(at).offset() {
        AmbiguousOffset::Unambiguous { offset } => offset,
        AmbiguousOffset::Gap { before, .. } | AmbiguousOffset::Fold { before, .. } => before,
    };
    Some(offset.seconds())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rfc_3339() {
        let at = |s: &str| parse(s).map(|w| w.moment().map_or_else(|| format!("{} local", w.wall), Moment::stamp));
        let cases = [
            ("2026-03-02T10:00:00Z", Some("2026-03-02T10:00:00.000Z")),
            ("2026-03-02T10:00:00.5Z", Some("2026-03-02T10:00:00.500Z")),
            ("2026-03-02T10:00:00.123456+05:30", Some("2026-03-02T10:00:00.123+05:30")),
            ("2026-03-02T10:00:00-00:00", Some("2026-03-02T10:00:00.000Z")),
            ("2026-03-02T10:00:00", Some("1772445600000000 local")),
            ("0000-02-29T00:00:00Z", Some("0000-02-29T00:00:00.000Z")),
        ];
        for (s, out) in cases {
            assert_eq!(at(s).as_deref(), out, "{s}");
        }
        for bad in [
            "2026-03-02",
            "2026-03-02T10:00",
            "2026-03-02 10:00:00Z",
            "2026-03-02T24:00:00Z",
            "2026-03-02T10:00:60Z",
            "2026-02-29T10:00:00Z",
            "2026-03-02T10:00:00.Z",
            "2026-03-02T10:00:00.1234567Z",
            "2026-03-02t10:00:00Z",
            "2026-03-02T10:00:00z",
            "2026-03-02T10:00:00+0530",
            "2026-03-02T10:00:00+24:00",
            "2026-03-02T10:00:00Zjunk",
            "2026-03-02T10x00:00Z",
            "2026-03-02T10:00x00Z",
            "2026-03-02x10:00:00Z",
            "２026-03-02T10:00:00Z",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn days_count_from_1970() {
        assert_eq!(date("1970-01-01"), Some(0));
        assert_eq!(date("2024-02-29"), Some(19_782));
        assert_eq!(date("0000-01-01"), Some(-719_528));
        assert_eq!(date("2026-02-29"), None);
        assert_eq!(date("1900-02-29"), None);
        assert!(date("2000-02-29").is_some());
        for bad in ["2026x03-02", "2026-03x02", "2026-03-02x", "2026-00-02", "2026-03-00", "2026-04-31"] {
            assert_eq!(date(bad), None, "{bad}");
        }
        let whole_cycle = date("1600-01-01").unwrap()..=date("2001-01-01").unwrap();
        for d in [-719_528, -1, 2_932_896].into_iter().chain(whole_cycle) {
            let (y, m, dd) = civil(d);
            assert_eq!(date(&format!("{y:04}-{m:02}-{dd:02}")), Some(d));
        }
    }

    #[test]
    fn stamps_to_the_millisecond() {
        let t0 = Moment { micros: 1_772_463_600_123_456, offset_minutes: -300 };
        assert_eq!(t0.stamp(), "2026-03-02T10:00:00.123-05:00");
        assert_eq!(Moment { offset_minutes: 0, ..t0 }.stamp(), "2026-03-02T15:00:00.123Z");
        assert_eq!(Moment { micros: 0, offset_minutes: 330 }.stamp(), "1970-01-01T05:30:00.000+05:30");
        assert_eq!(Moment { micros: -1, offset_minutes: 0 }.stamp(), "1969-12-31T23:59:59.999Z");
        assert_eq!(Moment { micros: -1, offset_minutes: 0 }.millis(), -1);
    }

    #[test]
    fn local_times_take_the_zone() {
        let ny = zone("America/New_York").unwrap();
        let local = |s| local(s, Some(&ny)).unwrap();
        assert_eq!(local("2026-03-02T10:00:00").as_deref(), Some("2026-03-02T10:00:00.000-05:00"));
        assert_eq!(local("2026-03-02T15:00:00Z").as_deref(), Some("2026-03-02T10:00:00.000-05:00"));
        assert_eq!(local("2026-03-02T15:00:00.123456Z").as_deref(), Some("2026-03-02T10:00:00.123456-05:00"));
        assert_eq!(local("2026-03-02T10:00:00.12").as_deref(), Some("2026-03-02T10:00:00.120-05:00"));
        assert_eq!(local("2026-03-08T02:30:00").as_deref(), Some("2026-03-08T02:30:00.000-05:00"));
        assert_eq!(local("2026-11-01T01:30:00").as_deref(), Some("2026-11-01T01:30:00.000-04:00"));
        assert_eq!(local("1850-01-01T00:00:00").as_deref(), Some("1850-01-01T00:00:00.000-04:56"));
        assert_eq!(local("2026-03-02T10:00:00-08:00"), None);
        assert_eq!(local("2026-03-02T15:00:00+00:00"), None, "only Z is UTC; +00:00 is an offset someone wrote");
        assert_eq!(local("soon"), None);
        assert_eq!(local("1883-11-18T12:03:57").as_deref(), Some("1883-11-18T12:03:57.000-04:56"), "to the second");
        assert_eq!(local("1883-11-18T12:03:59").as_deref(), Some("1883-11-18T12:03:59.000-05:00"));
        let howe = zone("Australia/Lord_Howe").unwrap();
        let at_howe = |s| super::local(s, Some(&howe)).unwrap();
        assert_eq!(at_howe("2026-10-04T02:15:00").as_deref(), Some("2026-10-04T02:15:00.000+10:30"), "in the gap");
        assert_eq!(at_howe("2026-10-04T02:45:00").as_deref(), Some("2026-10-04T02:45:00.000+11:00"), "after it");
        assert_eq!(super::local("0000-01-01T00:00:00Z", Some(&ny)), Err(OutOfRange));
        assert_eq!(zone("america/new_york"), None);
    }
}
