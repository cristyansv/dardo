//! A while that runs out, and stands still for as long as somebody holds it.

use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Wait {
    pub since: Instant,
    pub lasts: Duration,
    /// How long it was held before.
    held: Duration,
    /// Since when it is held.
    holds: Option<Instant>,
}

/// Whoever has just talked has so long to see that it goes on.
const AFTER_TALK: Duration = Duration::from_secs(1);
/// Whoever begins to talk is heard so much later, at the most.
const HEARD_WITHIN: Duration = Duration::from_millis(300);

impl Wait {
    pub fn new(lasts: Duration, now: Instant) -> Wait {
        Wait {
            since: now,
            // There is always time to read what it is about.
            lasts: lasts.max(Duration::from_secs(1)),
            held: Duration::ZERO,
            holds: None,
        }
    }

    pub fn hold(&mut self, is_held: bool, now: Instant) {
        match self.holds {
            None if is_held => self.holds = Some(now),
            Some(since) if !is_held => {
                self.held += now.saturating_duration_since(since);
                self.holds = None;
                self.lasts = self.lasts.max(self.ran(now) + AFTER_TALK);
            }
            _ => {}
        }
    }

    fn ran(&self, now: Instant) -> Duration {
        let ran = self.holds.unwrap_or(now).saturating_duration_since(self.since);
        ran.saturating_sub(self.held)
    }

    pub fn left(&self, now: Instant) -> Duration {
        self.lasts.saturating_sub(self.ran(now))
    }

    /// Until everybody is heard who began to talk before it ran out.
    pub fn left_to_talk(&self, now: Instant) -> Duration {
        (self.lasts + HEARD_WITHIN).saturating_sub(self.ran(now))
    }

    /// Where somebody who counts down is, 3, 2, 1, and when the next one comes.
    pub fn counts(&self, now: Instant) -> (u64, Option<Instant>) {
        let left = self.left(now);
        let at = (left.as_millis().div_ceil(1000) as u64).max(1);
        let next = || now + left - Duration::from_secs(at - 1);
        (at, (at > 1 && !self.is_held()).then(next))
    }

    pub fn is_held(&self) -> bool {
        self.holds.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_runs_out_but_not_while_somebody_holds_it() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut wait = Wait::new(Duration::from_secs(3), start);
        let left = |wait: &Wait, ms: u64| wait.left(at(ms)).as_millis();
        assert_eq!((left(&wait, 0), left(&wait, 1000)), (3000, 2000));
        wait.hold(true, at(1000));
        wait.hold(true, at(1500));
        assert_eq!(left(&wait, 60_000), 2000, "as long as they like");
        assert!(wait.is_held());
        wait.hold(false, at(60_000));
        wait.hold(false, at(60_100));
        assert_eq!(left(&wait, 60_500), 1500);
        wait.hold(true, at(61_000));
        assert_eq!(left(&wait, 90_000), 1000, "again");
        wait.hold(false, at(90_000));
        assert_eq!(left(&wait, 95_000), 0);
    }

    #[test]
    fn it_counts_down() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut wait = Wait::new(Duration::from_secs(3), start);
        let counts = |wait: &Wait, ms: u64| {
            let (count, next) = wait.counts(at(ms));
            (count, next.map(|next| (next - start).as_millis()))
        };
        assert_eq!(counts(&wait, 0), (3, Some(1000)));
        assert_eq!(counts(&wait, 999), (3, Some(1000)));
        assert_eq!(counts(&wait, 1000), (2, Some(2000)));
        assert_eq!(counts(&wait, 2500), (1, None));
        assert_eq!(counts(&wait, 3500), (1, None), "nobody says zero");
        wait.hold(true, at(1500));
        assert_eq!(counts(&wait, 9000), (2, None), "it stands still");
        wait.hold(false, at(9000));
        assert_eq!(counts(&wait, 9000), (2, Some(9500)));
    }

    #[test]
    fn who_has_just_talked_has_a_moment_left() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut wait = Wait::new(Duration::from_secs(3), start);
        wait.hold(true, at(2_900));
        assert_eq!(wait.left(at(10_000)).as_millis(), 100);
        wait.hold(false, at(10_000));
        assert_eq!(wait.left(at(10_000)).as_millis(), 1000);
        assert_eq!(wait.left(at(10_600)).as_millis(), 400);
        // Also when they began after its end.
        wait.hold(true, at(11_200));
        wait.hold(false, at(12_000));
        assert_eq!(wait.left(at(12_000)).as_millis(), 1000);
    }

    #[test]
    fn there_is_always_time_to_read_it() {
        assert_eq!(Wait::new(Duration::ZERO, Instant::now()).lasts, Duration::from_secs(1));
    }
}
