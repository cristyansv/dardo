//! What failed is tried again by itself: soon at first, then less and less
//! often.

use std::time::Duration;

use tokio::time::Instant;

const SHORTEST: Duration = Duration::from_secs(1);

/// What went well for so long had worked: the next failure is a first one.
const WORKED: Duration = Duration::from_secs(60);

#[derive(Debug, Default)]
pub struct Patience {
    /// In a row.
    failures: u32,
    /// When it was tried last.
    tried: Option<Instant>,
}

impl Patience {
    /// The answer is how long to wait before the next try, `longest` at most.
    pub fn failed(&mut self, now: Instant, longest: Duration) -> Duration {
        let had_worked = self.tried.is_none_or(|tried| now >= tried + WORKED);
        self.failures = if had_worked { 1 } else { self.failures + 1 };
        let pause = longest.min(SHORTEST * 2_u32.saturating_pow(self.failures - 1));
        self.tried = Some(now + pause);
        pause
    }

    /// With the last one.
    pub fn failures(&self) -> u32 {
        self.failures
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LONGEST: Duration = Duration::from_secs(10);

    #[test]
    fn it_waits_longer_each_time() {
        let mut patience = Patience::default();
        let mut now = Instant::now();
        for (failures, pause) in [(1, 1), (2, 2), (3, 4), (4, 8), (5, 10), (6, 10)] {
            let next = patience.failed(now, LONGEST);
            assert_eq!((patience.failures(), next), (failures, Duration::from_secs(pause)));
            now += next;
        }
        for _ in 0..100 {
            now += patience.failed(now, LONGEST);
        }
        assert_eq!(patience.failures(), 106);
    }

    #[test]
    fn what_had_worked_fails_for_the_first_time() {
        let mut patience = Patience::default();
        let start = Instant::now();
        let first = patience.failed(start, LONGEST);
        let second = start + first + Duration::from_secs(59);
        assert_eq!(
            patience.failed(second, LONGEST).as_secs(),
            2,
            "it went on for a moment only"
        );
        let third = second + Duration::from_secs(2 + 60);
        assert_eq!((patience.failed(third, LONGEST), patience.failures()), (first, 1));
    }
}
