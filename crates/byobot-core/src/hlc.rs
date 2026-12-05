//! Hybrid logical clocks: `ms-counter` readings that only move forward and never fall behind a seen event.

use std::fmt;

const MS_LIMIT: u64 = 10_000_000_000_000;
const COUNTER_LIMIT: u32 = 1_000_000;
/// A device more than a day ahead of this one is flagged.
pub const RUNAWAY_MS: u64 = 24 * 3600 * 1000;
/// 2200-01-01: refused, so the clock stays far from overflow whatever the walls say.
pub const CEILING_MS: u64 = 7_258_118_400_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Reading {
    pub ms: u64,
    pub counter: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HlcError {
    Malformed(String),
    OutOfRange(Reading),
}

impl fmt::Display for HlcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HlcError::Malformed(text) => write!(f, "not an hlc reading: {text}"),
            HlcError::OutOfRange(r) => write!(f, "hlc out of range: ({}, {})", r.ms, r.counter),
        }
    }
}

impl std::error::Error for HlcError {}

impl Reading {
    pub fn new(ms: u64, counter: u32) -> Self {
        Reading { ms, counter }
    }

    pub fn parse(text: &str) -> Result<Self, HlcError> {
        let malformed = || HlcError::Malformed(text.to_string());
        let (ms, counter) = text.split_once('-').ok_or_else(malformed)?;
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        if !digits(ms) || !digits(counter) {
            return Err(malformed());
        }
        Ok(Reading { ms: ms.parse().map_err(|_| malformed())?, counter: counter.parse().map_err(|_| malformed())? })
    }

    pub fn format(self) -> Result<String, HlcError> {
        if self.ms >= MS_LIMIT || self.counter >= COUNTER_LIMIT {
            return Err(HlcError::OutOfRange(self));
        }
        Ok(format!("{:013}-{:06}", self.ms, self.counter))
    }

    /// The next reading after this one at wall time `wall_ms`.
    pub fn tick(self, wall_ms: u64) -> Self {
        if wall_ms > self.ms {
            Reading::new(wall_ms, 0)
        } else if self.counter + 1 < COUNTER_LIMIT {
            Reading::new(self.ms, self.counter + 1)
        } else {
            Reading::new(self.ms + 1, 0)
        }
    }

    pub fn runaway(self, wall_ms: u64) -> bool {
        self.ms.saturating_sub(wall_ms) > RUNAWAY_MS
    }

    pub fn out_of_range(self) -> bool {
        self.ms >= CEILING_MS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readings_compare_as_text_and_round_trip() {
        let (a, b) = (Reading::new(1_795_100_000_000, 9), Reading::new(1_795_100_000_000, 10));
        assert!(a.format().unwrap() < b.format().unwrap());
        assert_eq!(Reading::parse(&b.format().unwrap()), Ok(b));
    }

    #[test]
    fn tick_follows_the_wall_clock_and_never_goes_back() {
        assert_eq!(Reading::new(100, 4).tick(200), Reading::new(200, 0));
        assert_eq!(Reading::new(100, 4).tick(100), Reading::new(100, 5));
        assert_eq!(Reading::new(100, 4).tick(50), Reading::new(100, 5));
        assert_eq!(Reading::new(100, 999_999).tick(50), Reading::new(101, 0));
    }

    #[test]
    fn a_day_ahead_is_a_runaway_clock() {
        let wall = 1_795_100_000_000;
        assert!(!Reading::new(wall + 86_400_000, 0).runaway(wall));
        assert!(Reading::new(wall + 86_400_001, 0).runaway(wall));
        assert!(!Reading::new(wall - 86_400_001, 0).runaway(wall));
    }

    #[test]
    fn refuses_readings_that_dont_fit() {
        assert_eq!(
            Reading::new(MS_LIMIT, 0).format().unwrap_err().to_string(),
            "hlc out of range: (10000000000000, 0)"
        );
        assert_eq!(Reading::parse("12-x").unwrap_err().to_string(), "not an hlc reading: 12-x");
        assert!(Reading::parse("+1-2").is_err());
    }
}
