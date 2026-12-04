//! Wall-clock moments, as the store stamps what it writes.

/// A moment and the UTC offset it's written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    pub micros: i64,
    pub offset_minutes: i32,
}

impl Moment {
    pub fn millis(self) -> i64 {
        self.micros.div_euclid(1000)
    }

    /// Seconds since the epoch, as Python's `timestamp()` gives them: the nearest float.
    pub fn timestamp(self) -> f64 {
        // Past 2^53 a count of microseconds isn't a float, but there the whole seconds and the rest add exactly.
        if self.micros.unsigned_abs() < 1 << 53 {
            self.micros as f64 / 1e6
        } else {
            (self.micros / 1_000_000) as f64 + (self.micros % 1_000_000) as f64 / 1e6
        }
    }

    /// The day the moment falls on in its own offset, as `YYYY-MM-DD`.
    pub fn date(self) -> String {
        let (y, m, d) = civil(self.local().div_euclid(86_400_000_000));
        format!("{y:04}-{m:02}-{d:02}")
    }

    fn local(self) -> i64 {
        self.micros + i64::from(self.offset_minutes) * 60_000_000
    }

    /// ISO 8601 to the millisecond in the moment's own offset, `Z` for UTC.
    pub fn stamp(self) -> String {
        let micros = self.local().rem_euclid(86_400_000_000);
        let (s, ms) = (micros / 1_000_000, micros / 1000 % 1000);
        let offset = match self.offset_minutes {
            0 => "Z".to_string(),
            o => format!("{}{:02}:{:02}", if o < 0 { '-' } else { '+' }, o.abs() / 60, o.abs() % 60),
        };
        format!("{}T{:02}:{:02}:{:02}.{ms:03}{offset}", self.date(), s / 3600, s / 60 % 60, s % 60)
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_read_as_python_writes_them() {
        let t0 = Moment { micros: 1_772_463_600_123_456, offset_minutes: -300 };
        assert_eq!(t0.stamp(), "2026-03-02T10:00:00.123-05:00");
        assert_eq!(Moment { offset_minutes: 0, ..t0 }.stamp(), "2026-03-02T15:00:00.123Z");
        assert_eq!(Moment { micros: 0, offset_minutes: 330 }.stamp(), "1970-01-01T05:30:00.000+05:30");
        assert_eq!(Moment { micros: -1, offset_minutes: 0 }.stamp(), "1969-12-31T23:59:59.999Z");
        assert_eq!(t0.millis(), 1_772_463_600_123);
        assert_eq!(Moment { micros: -1, offset_minutes: 0 }.timestamp(), -0.000001);
        assert_eq!(Moment { micros: -62_135_596_799_999_999, offset_minutes: 0 }.timestamp(), -62_135_596_799.999_999);
    }
}
