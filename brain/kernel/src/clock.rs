//! The session clock: seconds since the session started.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use tokio::time::Instant;

/// Seconds since the session started, on the monotonic clock. It reads
/// tokio's clock, so a test can pause and advance it.
#[derive(Clone, Copy, Debug)]
pub struct SessionClock {
    start: Instant,
    started_at: SystemTime,
}

impl SessionClock {
    pub fn start() -> SessionClock {
        SessionClock {
            start: Instant::now(),
            started_at: SystemTime::now(),
        }
    }

    pub fn now(&self) -> f64 {
        self.at(Instant::now())
    }

    /// A moment of the monotonic clock as session seconds (0 before the start).
    pub fn at(&self, moment: Instant) -> f64 {
        moment.saturating_duration_since(self.start).as_secs_f64()
    }

    /// Session seconds as Unix time, for logs.
    pub fn unix(&self, t: f64) -> f64 {
        self.started_at
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64())
            + t
    }
}

/// Milliseconds from `a` to `b` with one decimal, when both are known.
pub fn ms(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    Some(((b? - a?) * 10_000.0).round_ties_even() / 10.0)
}

/// Seconds as a `Duration`; negative and non-finite values are no time at all.
pub fn seconds(s: f64) -> Duration {
    Duration::try_from_secs_f64(s).unwrap_or(Duration::ZERO)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn counts_seconds_from_the_start() {
        let clock = SessionClock::start();
        assert_eq!(clock.now(), 0.0);
        tokio::time::advance(Duration::from_millis(1500)).await;
        assert_eq!(clock.now(), 1.5);
        assert!(clock.unix(1.5) > 1_700_000_000.0);
    }

    #[test]
    fn milliseconds_need_both_marks() {
        assert_eq!(ms(Some(1.0), Some(1.25)), Some(250.0));
        assert_eq!(ms(None, Some(1.0)), None);
        assert_eq!(ms(Some(1.0), None), None);
    }

    #[test]
    fn odd_durations_are_zero() {
        assert_eq!(seconds(-1.0), Duration::ZERO);
        assert_eq!(seconds(f64::NAN), Duration::ZERO);
        assert_eq!(seconds(0.25), Duration::from_millis(250));
    }
}
