//! What Live sees of the screen.

use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::clock::seconds;
use freefall_kernel::job::off_thread;
use freefall_kernel::{Frame, FrameRing, Look, SessionClock};
use freefall_lines::{self as lines, Point};
use freefall_picture::{Area, Gray};
use freefall_planner::{FrameHold, Posted};
use tokio::time::{Instant, sleep, timeout};

/// The screen may stay as it is.
const A_LONG_TIME: Duration = Duration::from_secs(60 * 60);
/// An action that changed nothing by now changes nothing. A picture of before
/// it costs more than the wait: the model does it again.
const REACTS_WITHIN: Duration = Duration::from_secs(1);
/// A button first shows that it was pressed, and then what it does.
const SHOWS_WITHIN: Duration = Duration::from_millis(250);
/// Nothing opens or slides any more when nothing changed for so long.
const STILL: Duration = Duration::from_millis(150);
/// A video never holds still.
const MOVES_FOR: Duration = Duration::from_millis(400);

/// A pixel changed by more levels than a JPEG changes on its own.
pub const VISIBLY: u8 = 24;
/// Another view, not something that moves in the same one.
const MOST_OF_THE_SCREEN: f64 = 0.35;
/// A text cursor, in pixels. A switch that flips is not much larger.
const A_CURSOR: f64 = 60.0;
/// Of the height. Its clock runs, and an icon there shows that somebody talks.
const MENU_BAR: f64 = 0.04;
/// In bytes. No cursor makes as much of a difference.
const ANOTHER_SCREEN: usize = 4096;
const PART_OF_THE_SPOT: f64 = 0.05;
/// Around a point, in pixels to each side.
const SPOT: i64 = 30;

/// Something that was done on the screen.
#[derive(Debug, Clone, Copy)]
pub struct Act {
    pub posted: Posted,
    /// What it opened was there when it ended.
    pub opened: bool,
    /// Something on the screen changes, or it has done nothing.
    pub has_to_show: bool,
}

/// It was done then, and nobody knows what it was.
impl From<Posted> for Act {
    fn from(posted: Posted) -> Act {
        Act {
            posted,
            opened: false,
            has_to_show: false,
        }
    }
}

#[derive(Clone)]
pub struct Eyes {
    ring: Rc<FrameRing>,
    hold: Rc<FrameHold>,
    clock: SessionClock,
}

impl Eyes {
    pub fn new(ring: Rc<FrameRing>, hold: Rc<FrameHold>, clock: SessionClock) -> Eyes {
        Eyes { ring, hold, clock }
    }

    /// Something was done at that moment. The app did not say when it was.
    pub fn at(&self, moment: Instant) -> Posted {
        Posted {
            at: self.clock.at(moment),
            client_at: None,
        }
    }

    /// The newest screenshot, unless the app hides something on the screen.
    pub fn look(&self) -> Option<Rc<Frame>> {
        self.ring.newest().filter(|frame| !self.hold.covers(frame))
    }

    /// The same as soon as it is from after `t`.
    pub async fn newer_than(&self, t: f64) -> Rc<Frame> {
        let fresh = |frame: &Frame| frame.t > t && !self.hold.covers(frame);
        loop {
            if self.ring.wait_for(fresh, A_LONG_TIME).await.is_some()
                && let Some(frame) = self.look()
            {
                return frame;
            }
        }
    }

    /// Why there is nothing to see.
    pub fn why_not(&self) -> String {
        self.hold.why()
    }

    /// Whether `act` did nothing, as far as anybody can see. If it did, that is
    /// known as soon as the first of it shows.
    pub async fn did_nothing(&self, act: Act) -> bool {
        act.has_to_show && self.reaction(act.posted, REACTS_WITHIN).await.is_none()
    }

    /// Wait until the screen shows what `act` did. The answer is how it did.
    pub async fn settled(&self, act: Act) -> Look {
        let reacts_within = if act.opened { SHOWS_WITHIN } else { REACTS_WITHIN };
        self.settle(act.posted, reacts_within).await
    }

    /// The same, for so long at most when nothing changes.
    pub async fn settle(&self, posted: Posted, reacts_within: Duration) -> Look {
        let first = self.reaction(posted, reacts_within).await;
        let look = || Look::after(posted.at, first.as_ref(), &self.ring, self.clock.now());
        if first.is_none() {
            return look();
        }
        sleep(self.left(posted, SHOWS_WITHIN.min(reacts_within))).await;
        let holds_still = async {
            loop {
                let rest = self.moves_for();
                if rest.is_zero() {
                    break;
                }
                self.wait_change(self.changes(), rest).await;
            }
        };
        // One that never does is looked at as it is.
        let _ = timeout(MOVES_FOR, holds_still).await;
        look()
    }

    /// The first picture that shows it, within so long. That can be there before
    /// the app has said that it did it.
    async fn reaction(&self, posted: Posted, within: Duration) -> Option<Rc<Frame>> {
        let limit = self.left(posted, within);
        self.ring.wait_change_after(posted.at, limit, posted.client_at).await
    }

    /// Of a time that began with that.
    fn left(&self, posted: Posted, time: Duration) -> Duration {
        time.saturating_sub(seconds(self.clock.now() - posted.at))
    }

    /// The screen is still when nothing changes for so much longer.
    fn moves_for(&self) -> Duration {
        STILL.saturating_sub(self.still_for())
    }

    /// Since when nothing on the screen changed.
    pub fn still_for(&self) -> Duration {
        let changed = self.ring.last_changed_t();
        changed.map_or(Duration::MAX, |t| seconds(self.clock.now() - t))
    }

    /// How many times the screen changed so far.
    pub fn changes(&self) -> u64 {
        self.ring.changes()
    }

    /// Wait for one more change than the `seen` ones.
    pub async fn wait_change(&self, seen: u64, limit: Duration) {
        self.ring.wait_for(|_| self.changes() > seen, limit).await;
    }

    /// Whether a screenshot shows what an earlier one did. A cursor may blink.
    pub async fn is_same(&self, before: &Rc<Frame>, after: &Rc<Frame>) -> bool {
        let (before, after) = (before.jpeg.clone(), after.jpeg.clone());
        if before == after {
            return true;
        }
        if before.len().abs_diff(after.len()) > ANOTHER_SCREEN {
            return false;
        }
        off_thread(move || match (Gray::from_jpeg(&before), Gray::from_jpeg(&after)) {
            (Ok(before), Ok(after)) => is_same(&before, &after),
            _ => false,
        })
        .await
    }

    /// What is on the screen now, beside the screenshot that was `shown`.
    pub async fn since(&self, shown: &Rc<Frame>) -> Option<Since> {
        let (before, after) = (shown.jpeg.clone(), self.look()?.jpeg.clone());
        off_thread(move || {
            Some(Since {
                before: Gray::from_jpeg(&before).ok()?,
                after: Gray::from_jpeg(&after).ok()?,
            })
        })
        .await
    }

    /// Whether what a model points at changed since the screenshot it was
    /// shown, or most of the screen did. A clock or a cursor somewhere else
    /// does not count: asking the model again takes a whole step.
    pub async fn moved(&self, shown: &Rc<Frame>, points: Vec<Point>) -> bool {
        let Some(now) = self.look().filter(|now| now.jpeg != shown.jpeg) else {
            return false;
        };
        let (before, after) = (shown.jpeg.clone(), now.jpeg.clone());
        off_thread(move || match (Gray::from_jpeg(&before), Gray::from_jpeg(&after)) {
            (Ok(before), Ok(after)) => changed_at(&before, &after, &points),
            // They cannot be compared: look again.
            _ => true,
        })
        .await
    }
}

/// A screenshot, and what the screen showed later.
pub struct Since {
    before: Gray,
    after: Gray,
}

impl Since {
    /// What can be seen in `area` was there before. An empty page can also have
    /// come over another empty one: that is a no.
    pub fn was_there(&self, area: lines::Area) -> bool {
        let (width, height) = (self.after.width, self.after.height);
        (self.before.width, self.before.height) == (width, height)
            && Area::within(area.x, area.y, area.w, area.h, width, height).is_some_and(|area| {
                self.after.has_marks(area, VISIBLY)
                    && self.before.changed(&self.after, area, VISIBLY) <= PART_OF_THE_SPOT
            })
    }
}

fn is_same(before: &Gray, after: &Gray) -> bool {
    let whole = after.whole();
    let area = Area {
        top: (whole.bottom as f64 * MENU_BAR) as usize,
        ..whole
    };
    (before.width, before.height) == (after.width, after.height)
        && before.changed(after, area, VISIBLY) * (area.width() * area.height()) as f64 <= A_CURSOR
}

fn changed_at(before: &Gray, after: &Gray, points: &[Point]) -> bool {
    let (width, height) = (before.width, before.height);
    if (after.width, after.height) != (width, height) {
        return true;
    }
    let spots = points
        .iter()
        .filter_map(|(x, y)| Area::within(x - SPOT, y - SPOT, 2 * SPOT, 2 * SPOT, width, height));
    before.changed(after, before.whole(), VISIBLY) > MOST_OF_THE_SCREEN
        || spots
            .into_iter()
            .any(|spot| before.changed(after, spot, VISIBLY) > PART_OF_THE_SPOT)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::screen;
    use freefall_protocol::brain::FrameMeta;
    use futures_util::future::join;
    use std::future::pending;
    use tokio::time::{Instant, sleep, sleep_until};

    fn eyes() -> (Rc<FrameRing>, Rc<FrameHold>, Eyes) {
        let (ring, hold) = (Rc::new(FrameRing::new(8)), Rc::new(FrameHold::default()));
        let clock = SessionClock::start();
        (ring.clone(), hold.clone(), Eyes::new(ring, hold, clock))
    }

    #[test]
    fn sees_nothing_while_the_app_hides_something() {
        let (ring, hold, eyes) = eyes();
        assert!(eyes.look().is_none());
        ring.push(screen(0.0, None));
        assert_eq!(eyes.look().unwrap().t, 0.0);
        hold.report(Some("a password field".into()));
        assert!(eyes.look().is_none());
        assert_eq!(eyes.why_not(), "a password field");
        // What it showed before is old, until a new frame arrives.
        hold.report(None);
        assert!(eyes.look().is_none());
    }

    fn at_the_start(opened: bool) -> Act {
        let posted = Posted {
            at: 0.0,
            client_at: None,
        };
        Act {
            opened,
            ..posted.into()
        }
    }

    /// An action ended at the start, and the screen changes after so many
    /// milliseconds each time. When what is seen changed, and when it is seen,
    /// by somebody who looks from `from` on.
    async fn seen_after(changes: impl IntoIterator<Item = u64>, from: u64) -> (u64, u64) {
        let (ring, _, eyes) = eyes();
        ring.push(screen(0.0, None));
        let start = Instant::now();
        let changing = async {
            for ms in changes {
                sleep_until(start + Duration::from_millis(ms)).await;
                ring.push(screen(ms as f64 / 1000.0, Some((ms as usize % 200, 0))));
            }
            pending::<()>().await;
        };
        let looking = async {
            sleep(Duration::from_millis(from)).await;
            eyes.settled(at_the_start(false)).await;
            let seen = eyes.look().unwrap();
            ((seen.t * 1000.0).round() as u64, start.elapsed().as_millis() as u64)
        };
        tokio::select! { seen = looking => seen, () = changing => unreachable!() }
    }

    #[tokio::test(start_paused = true)]
    async fn looks_once_the_screen_has_reacted_and_settled() {
        assert_eq!(seen_after([200], 0).await, (200, 350));
        assert_eq!(seen_after([20], 0).await, (20, 250), "something was typed");
        assert_eq!(
            seen_after([20, 180], 0).await,
            (180, 330),
            "a button, and what it opens"
        );
        assert_eq!(seen_after([700], 0).await, (700, 850), "a slow app");
        assert_eq!(seen_after([200, 260, 320, 380], 0).await, (380, 530), "a window opened");
        assert_eq!(
            seen_after([200, 260], 1000).await,
            (260, 1000),
            "it has been still for long"
        );
        assert_eq!(seen_after([], 0).await, (0, 1000), "it changed nothing");
        assert_eq!(
            seen_after((1..50).map(|i| 90 * i), 0).await,
            (630, 650),
            "a video plays"
        );
    }

    /// A button that shows that it was pressed, and the window that it opens.
    #[tokio::test(start_paused = true)]
    async fn says_how_the_screen_took_it() {
        let (ring, _, eyes) = eyes();
        let changing = async {
            for (at, area) in [(20, [0, 0, 32, 24]), (160, [0, 0, 160, 120])] {
                sleep(Duration::from_millis(at)).await;
                let frame = screen(at as f64 / 1000.0, None);
                frame.describe(FrameMeta {
                    changed_rect: Some(area.into()),
                    ..FrameMeta::default()
                });
                ring.push(frame);
            }
        };
        let (look, ()) = join(eyes.settled(at_the_start(false)), changing).await;
        let expected = Look {
            first: Some(20),
            last: Some(160),
            look: 310,
            then: Some(0.25),
        };
        assert_eq!(look, expected);
    }

    #[tokio::test(start_paused = true)]
    async fn what_was_opened_is_not_waited_for() {
        let (_, _, eyes) = eyes();
        let start = Instant::now();
        eyes.settled(at_the_start(true)).await;
        assert_eq!(start.elapsed(), SHOWS_WITHIN);
    }

    #[tokio::test(start_paused = true)]
    async fn a_picture_counts_from_when_the_app_acted_and_not_from_when_it_said_so() {
        // The clock of the app is 100 seconds ahead of this one.
        for (captured, took) in [(100.21, 400), (100.19, 1000)] {
            let (ring, _, eyes) = eyes();
            let start = Instant::now();
            let mut frame = screen(0.25, Some((40, 40)));
            frame.client_ts = Some(100.24);
            frame.describe(FrameMeta {
                captured: Some(captured),
                ..FrameMeta::default()
            });
            ring.push(frame);
            let posted = Posted {
                at: 0.0,
                client_at: Some(100.2),
            };
            eyes.settled(posted.into()).await;
            assert_eq!(start.elapsed().as_millis(), took, "{captured}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn waits_for_a_newer_frame_that_may_be_seen() {
        let (ring, hold, eyes) = eyes();
        ring.push(screen(1.0, None));
        ring.push(screen(2.0, None));
        assert_eq!(eyes.newer_than(0.5).await.t, 2.0);
        let hidden = async {
            sleep(Duration::from_secs(5000)).await;
            hold.report(Some("a password field".into()));
            ring.push(screen(3.0, None));
            sleep(Duration::from_secs(1)).await;
            hold.report(None);
            ring.notify();
            sleep(Duration::from_secs(1)).await;
            let mut fresh = screen(4.0, None);
            fresh.hold_generation = hold.mark();
            ring.push(fresh);
        };
        let start = Instant::now();
        let (seen, ()) = join(eyes.newer_than(2.0), hidden).await;
        assert_eq!((seen.t, start.elapsed().as_secs()), (4.0, 5002));
    }

    #[tokio::test]
    async fn only_a_change_where_the_model_points_matters() {
        for (spot, points, moved) in [
            (Some((100, 100)), &[(110, 110)][..], true),
            (Some((100, 100)), &[(110, 200)], false),
            (Some((100, 100)), &[(110, 200), (95, 95)], true),
            (Some((100, 100)), &[], false),
            (None, &[(110, 110)], false),
        ] {
            let (ring, _, eyes) = eyes();
            let shown = ring.push(screen(0.0, None));
            ring.push(screen(1.0, spot));
            assert_eq!(eyes.moved(&shown, points.to_vec()).await, moved, "{spot:?} {points:?}");
        }
    }

    #[tokio::test]
    async fn another_view_or_another_size_is_a_change_anywhere() {
        let (ring, _, eyes) = eyes();
        let shown = ring.push(screen(0.0, None));
        assert!(!eyes.moved(&shown, vec![(1, 1)]).await);
        ring.push(crate::testing::view(1.0, 320, 240, 250));
        assert!(eyes.moved(&shown, vec![]).await);
        ring.push(crate::testing::view(2.0, 400, 240, 90));
        assert!(eyes.moved(&shown, vec![]).await);
    }
}
