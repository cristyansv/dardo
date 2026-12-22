//! When to look for a newer version.

use std::time::Duration;

/// How often to see whether it is time. A timer stands still while the Mac
/// sleeps, so it has to be a short one: nobody has to say that the Mac woke up.
pub const TICK: Duration = Duration::from_secs(10);
/// After the start, and after the Mac wakes: there is more to do in that
/// moment, and the network is not back yet.
const SOON: Duration = Duration::from_secs(30);
/// It is one small request without an answer to read.
const EVERY: Duration = Duration::from_secs(2 * 60);
/// What was found so short a time ago still holds.
const FRESH: Duration = Duration::from_secs(20);
/// A Mac that has a lot to do is not so late with a tick. One that slept is.
const SLEPT: Duration = Duration::from_secs(70);

pub struct Rhythm {
    /// Until the next look.
    left: Duration,
}

impl Rhythm {
    pub fn new() -> Rhythm {
        Rhythm { left: SOON }
    }

    /// Whether to look now. `passed`: how long the last tick was on a clock
    /// that goes on while the Mac sleeps.
    pub fn is_time(&mut self, passed: Duration) -> bool {
        self.left = match passed < SLEPT {
            true => self.left.saturating_sub(passed),
            false => SOON,
        };
        let is_time = self.left.is_zero();
        if is_time {
            self.left = EVERY;
        }
        is_time
    }

    /// Whether to look now for somebody who wants to know. If so, the next tick
    /// begins now too.
    pub fn is_wanted(&mut self) -> bool {
        let is_old = self.left <= EVERY - FRESH;
        if is_old {
            self.left = EVERY;
        }
        is_old
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// When it looks, in seconds after the start. Every tick takes ten, but
    /// for the odd one.
    fn looks(ticks: usize, odd: Option<(usize, u64)>) -> Vec<u64> {
        let (mut rhythm, mut now, mut looks) = (Rhythm::new(), 0, vec![]);
        for tick in 1..=ticks {
            let passed = odd.filter(|(which, _)| *which == tick).map_or(10, |(_, secs)| secs);
            now += passed;
            if rhythm.is_time(Duration::from_secs(passed)) {
                looks.push(now);
            }
        }
        looks
    }

    #[test]
    fn it_looks_soon_after_the_start_and_then_every_two_minutes() {
        assert_eq!(looks(2, None), [0_u64; 0]);
        assert_eq!(looks(30, None), [30, 150, 270]);
    }

    #[test]
    fn it_looks_at_once_for_whoever_wants_to_know_and_not_twice() {
        let mut rhythm = Rhythm::new();
        assert!(rhythm.is_wanted(), "also before it ever looked");
        assert!(!rhythm.is_wanted());
        assert!(
            !rhythm.is_time(TICK) && !rhythm.is_wanted(),
            "it knows since ten seconds"
        );
        assert!(!rhythm.is_time(TICK) && rhythm.is_wanted());
        let next = (1..).find(|_| rhythm.is_time(TICK));
        assert_eq!(next, Some(12), "by itself it looks two minutes later");
    }

    #[test]
    fn it_looks_soon_after_the_mac_wakes_and_not_at_once() {
        assert_eq!(looks(20, Some((9, 3600))), [30, 80 + 3600 + 30]);
        assert_eq!(looks(14, Some((3, 3600))), [20 + 3600 + 30], "before it ever looked");
        assert_eq!(looks(20, Some((9, 50))), [30, 150], "it only had a lot to do");
    }
}
