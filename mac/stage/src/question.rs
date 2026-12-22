//! A question with a countdown. Nobody answering means no.

use std::time::{Duration, Instant};

/// No yes counts before that: a click or a key already on its way cannot
/// answer a question that just came up.
const SETTLES: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Question {
    /// What the agent wants to do: "Press Send".
    pub about: String,
    pub since: Instant,
    pub lasts: Duration,
    /// How long the pointer was over it before.
    held: Duration,
    /// Since when the pointer is over it. The countdown waits for the user.
    over: Option<Instant>,
}

impl Question {
    pub fn new(about: &str, lasts: Duration, now: Instant) -> Question {
        Question {
            about: about.to_owned(),
            since: now,
            lasts: lasts.max(Duration::from_secs(1)),
            held: Duration::ZERO,
            over: None,
        }
    }

    pub fn point(&mut self, over: bool, now: Instant) {
        match self.over {
            None if over => self.over = Some(now),
            Some(since) if !over => {
                self.held += now.saturating_duration_since(since);
                self.over = None;
            }
            _ => {}
        }
    }

    pub fn left(&self, now: Instant) -> Duration {
        let ran = self.over.unwrap_or(now).saturating_duration_since(self.since);
        self.lasts.saturating_sub(ran.saturating_sub(self.held))
    }

    /// As people count down: the last second is 1.
    pub fn seconds(&self, now: Instant) -> u64 {
        let left = self.left(now);
        left.as_secs() + u64::from(left.subsec_nanos() > 0)
    }

    /// When the seconds are others. `None`: they stand still.
    pub fn changes(&self, now: Instant) -> Option<Instant> {
        let after = self.seconds(now).checked_sub(1).filter(|_| !self.is_held())?;
        Some(now + self.left(now) - Duration::from_secs(after) + Duration::from_millis(1))
    }

    pub fn is_held(&self) -> bool {
        self.over.is_some()
    }

    pub fn takes_yes(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.since) >= SETTLES
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_counts_down_and_waits_while_the_pointer_is_over_it() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut question = Question::new("Press Search", Duration::from_secs(3), start);
        let left = |question: &Question, ms: u64| question.left(at(ms)).as_millis();
        assert_eq!((left(&question, 0), left(&question, 1000)), (3000, 2000));
        question.point(true, at(1000));
        question.point(true, at(1500));
        assert_eq!(left(&question, 60_000), 2000, "as long as they like");
        assert!(question.is_held());
        question.point(false, at(60_000));
        question.point(false, at(60_100));
        assert_eq!(left(&question, 60_500), 1500);
        question.point(true, at(61_000));
        assert_eq!(left(&question, 90_000), 1000, "again");
        question.point(false, at(90_000));
        assert_eq!(left(&question, 95_000), 0);
    }

    #[test]
    fn it_counts_whole_seconds() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut question = Question::new("Press Search", Duration::from_secs(3), start);
        let seconds = [0, 1, 1000, 2001, 3000, 9000].map(|ms| question.seconds(at(ms)));
        assert_eq!(seconds, [3, 3, 2, 1, 0, 0]);
        let next = question.changes(at(300)).unwrap();
        assert!(next > at(1000) && next < at(1010) && question.seconds(next) == 2);
        assert_eq!(question.changes(at(3000)), None);
        question.point(true, at(500));
        assert_eq!((question.seconds(at(9000)), question.changes(at(9000))), (3, None));
    }

    #[test]
    fn a_yes_takes_half_a_second() {
        let start = Instant::now();
        let question = Question::new("Press Send", Duration::from_secs(10), start);
        assert!(!question.takes_yes(start + Duration::from_millis(499)));
        assert!(question.takes_yes(start + Duration::from_millis(500)));
    }

    #[test]
    fn there_is_always_time_to_read_it() {
        let question = Question::new("Press Send", Duration::ZERO, Instant::now());
        assert_eq!(question.lasts, Duration::from_secs(1));
    }
}
