//! Stops the hands from any thread, also in the middle of a line.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

#[derive(Clone, Default)]
pub struct Brake(Arc<Pulled>);

#[derive(Default)]
struct Pulled {
    times: Mutex<u64>,
    again: Condvar,
}

/// Holds until the brake is pulled the next time.
#[derive(Clone)]
pub struct Ticket {
    brake: Brake,
    times: u64,
}

impl Brake {
    /// Nothing that was asked for until now goes on.
    pub fn pull(&self) {
        *self.times() += 1;
        self.0.again.notify_all();
    }

    pub fn ticket(&self) -> Ticket {
        Ticket {
            brake: self.clone(),
            times: *self.times(),
        }
    }

    fn times(&self) -> MutexGuard<'_, u64> {
        self.0.times.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Ticket {
    pub fn holds(&self) -> bool {
        *self.brake.times() == self.times
    }

    /// Waits that long. Whether it still holds, as soon as it does not.
    pub fn rest(&self, time: Duration) -> bool {
        let until = Instant::now() + time;
        let mut times = self.brake.times();
        while *times == self.times {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return true;
            }
            let waited = self.brake.0.again.wait_timeout(times, left);
            times = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;

    #[test]
    fn a_pull_ends_what_was_asked_before_and_nothing_after() {
        let brake = Brake::default();
        let before = brake.ticket();
        assert!(before.holds() && before.rest(Duration::from_millis(1)));
        brake.clone().pull();
        assert!(!before.holds() && !before.rest(Duration::from_secs(100)));
        assert!(brake.ticket().holds());
    }

    #[test]
    fn a_pull_ends_a_rest_at_once() {
        let brake = Brake::default();
        let ticket = brake.ticket();
        let resting = thread::spawn(move || {
            let start = Instant::now();
            (ticket.rest(Duration::from_secs(100)), start.elapsed())
        });
        thread::sleep(Duration::from_millis(20));
        brake.pull();
        let (holds, took) = resting.join().unwrap();
        assert!(!holds && took < Duration::from_secs(50));
    }
}
