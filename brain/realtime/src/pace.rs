//! How often a service sees the screen.

use std::cell::Cell;
use std::time::Duration;

use freefall_kernel::clock::seconds;
use freefall_kernel::job::unless;
use freefall_speech::level;
use tokio::sync::Notify;
use tokio::time::{Instant, sleep_until};

use crate::service::Facts;

/// Between two screenshots while nothing happens.
const REST: Duration = Duration::from_secs(3);
/// What an action changes on the screen shows for this long after it, and the
/// next step depends on it.
const AFTER_AN_ACTION: Duration = Duration::from_secs(2);
const AFTER_WORK: Duration = Duration::from_secs(4);
const AFTER_A_VOICE: Duration = Duration::from_secs(1);
/// Somebody talks when it is louder than this, in dBFS.
const VOICE: f64 = -40.0;

/// What the model's calls are doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work {
    Nothing,
    Something,
    Acting,
}

pub struct Pace {
    burst: Duration,
    steady: Duration,
    rest: Duration,
    work: Cell<Work>,
    /// When each of these last ended.
    voice: Cell<Option<Instant>>,
    worked: Cell<Option<Instant>>,
    acted: Cell<Option<Instant>>,
    news: Notify,
}

impl Pace {
    pub fn new(facts: &Facts) -> Pace {
        let steady = seconds(1.0 / facts.fps);
        Pace {
            burst: steady.min(seconds(1.0 / facts.burst_fps)),
            steady,
            rest: steady.max(REST),
            work: Cell::new(Work::Nothing),
            voice: Cell::default(),
            worked: Cell::default(),
            acted: Cell::default(),
            news: Notify::new(),
        }
    }

    pub fn hears(&self, samples: &[i16]) {
        if level(samples) > VOICE {
            self.voice.set(Some(Instant::now()));
            self.news.notify_one();
        }
    }

    pub fn works(&self, work: Work) {
        let before = self.work.replace(work);
        if before == work {
            return;
        }
        let now = Some(Instant::now());
        if before != Work::Nothing {
            self.worked.set(now);
        }
        if before == Work::Acting {
            self.acted.set(now);
        }
        self.news.notify_one();
    }

    /// When the last action ended.
    pub fn acted(&self) -> Option<Instant> {
        self.acted.get()
    }

    /// Wait until the service may see the screen again, which it `last` did
    /// then.
    pub async fn due(&self, last: Option<Instant>) {
        let Some(last) = last else {
            return;
        };
        loop {
            let at = self.next(last);
            if at <= Instant::now() {
                return;
            }
            let _ = unless(self.news.notified(), sleep_until(at)).await;
        }
    }

    /// When the next one is due if nothing happens until then.
    fn next(&self, last: Instant) -> Instant {
        let now = Instant::now();
        let after = |gap| now.max(last + gap);
        let burst = after(self.burst);
        if self.work.get() == Work::Acting || within(&self.acted, AFTER_AN_ACTION, burst) {
            return burst;
        }
        let steady = after(self.steady);
        let busy = self.work.get() != Work::Nothing
            || within(&self.worked, AFTER_WORK, steady)
            || within(&self.voice, AFTER_A_VOICE, steady);
        if busy { steady } else { after(self.rest) }
    }
}

fn within(ended: &Cell<Option<Instant>>, limit: Duration, at: Instant) -> bool {
    ended.get().is_some_and(|ended| at < ended + limit)
}

#[cfg(test)]
mod tests {
    use freefall_kernel::job::unless;
    use tokio::time::{advance, sleep};

    use super::*;
    use crate::testing::facts;

    const LOUD: [i16; 960] = [2000; 960];
    const NOISE: [i16; 960] = [200; 960];

    fn pace() -> Pace {
        Pace::new(&Facts {
            burst_fps: 4.0,
            ..facts()
        })
    }

    /// How long after a screenshot the next one is due, in milliseconds.
    async fn gap(pace: &Pace) -> u128 {
        let start = Instant::now();
        pace.due(Some(start)).await;
        start.elapsed().as_millis()
    }

    async fn after(ms: u64) {
        advance(Duration::from_millis(ms)).await;
    }

    #[tokio::test(start_paused = true)]
    async fn seldom_at_rest_and_never_waits_for_the_first() {
        let pace = pace();
        pace.due(None).await;
        assert_eq!(gap(&pace).await, 3000);
        pace.hears(&NOISE);
        assert_eq!(gap(&pace).await, 3000);
        // Long ago is not a reason to wait.
        let last = Instant::now();
        after(10_000).await;
        let start = Instant::now();
        pace.due(Some(last)).await;
        assert!(start.elapsed().is_zero());
    }

    #[tokio::test(start_paused = true)]
    async fn as_often_as_the_service_takes_it_while_somebody_talks_or_works() {
        let pace = pace();
        pace.hears(&LOUD);
        // It is due when the last second of the voice is over.
        after(1).await;
        assert_eq!(gap(&pace).await, 3000);
        pace.hears(&LOUD);
        let last = Instant::now() - Duration::from_millis(500);
        pace.due(Some(last)).await;
        assert_eq!(last.elapsed().as_millis(), 1000);
        pace.works(Work::Something);
        after(60_000).await;
        assert_eq!(gap(&pace).await, 1000);
        pace.works(Work::Nothing);
        for gap_now in [1000, 1000, 1000, 3000] {
            assert_eq!(gap(&pace).await, gap_now);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn faster_while_an_action_shows_its_effect() {
        let pace = pace();
        pace.works(Work::Acting);
        after(60_000).await;
        assert_eq!(gap(&pace).await, 250);
        // More of the same is no end of it.
        pace.works(Work::Acting);
        pace.works(Work::Nothing);
        let start = Instant::now();
        let mut gaps = vec![];
        while start.elapsed().as_millis() < 5000 {
            gaps.push(gap(&pace).await);
        }
        assert_eq!(gaps, [250, 250, 250, 250, 250, 250, 250, 1000, 1000, 3000]);
    }

    #[tokio::test(start_paused = true)]
    async fn wakes_early_when_something_happens() {
        let pace = pace();
        for (happens, due) in [(500, 1000), (1700, 1700)] {
            let last = Instant::now();
            let voice = async {
                sleep(Duration::from_millis(happens)).await;
                pace.hears(&LOUD);
                std::future::pending::<()>().await
            };
            let _ = unless(pace.due(Some(last)), voice).await;
            assert_eq!(last.elapsed().as_millis(), due);
            after(5000).await;
        }
    }
}
