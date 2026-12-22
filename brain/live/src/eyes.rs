//! What Live sees of the screen.

use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::job::off_thread;
use freefall_kernel::{Frame, FrameRing};
use freefall_lines::Point;
use freefall_picture::{Area, Gray};
use freefall_planner::FrameHold;

/// The screen seldom reacts to an action sooner than this, in seconds: a
/// change that comes earlier is from before it.
const REACTS_AFTER: f64 = 0.1;
/// The screen may stay as it is.
const A_LONG_TIME: Duration = Duration::from_secs(60 * 60);
/// An action that changed nothing by now changes nothing.
const REACTS_WITHIN: Duration = Duration::from_millis(450);

/// A pixel changed by more levels than a JPEG changes on its own.
pub const VISIBLY: u8 = 24;
/// Another view, not something that moves in the same one.
const MOST_OF_THE_SCREEN: f64 = 0.35;
const PART_OF_THE_SPOT: f64 = 0.05;
/// Around a point, in pixels to each side.
const SPOT: i64 = 30;

#[derive(Clone)]
pub struct Eyes {
    ring: Rc<FrameRing>,
    hold: Rc<FrameHold>,
}

impl Eyes {
    pub fn new(ring: Rc<FrameRing>, hold: Rc<FrameHold>) -> Eyes {
        Eyes { ring, hold }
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

    /// The screen after an action that ended at `t`, as soon as it reacts.
    pub async fn look_after(&self, t: f64) -> Option<Rc<Frame>> {
        let reacted = |frame: &Frame| frame.changed && frame.t > t + REACTS_AFTER;
        self.ring.wait_for(reacted, REACTS_WITHIN).await;
        self.look()
    }

    /// How many times the screen changed so far.
    pub fn changes(&self) -> u64 {
        self.ring.changes()
    }

    /// Wait for one more change than the `seen` ones.
    pub async fn wait_change(&self, seen: u64, limit: Duration) {
        self.ring.wait_for(|_| self.changes() > seen, limit).await;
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
    use futures_util::future::join;
    use tokio::time::{Instant, sleep};

    fn eyes() -> (Rc<FrameRing>, Rc<FrameHold>, Eyes) {
        let (ring, hold) = (Rc::new(FrameRing::new(8)), Rc::new(FrameHold::default()));
        (ring.clone(), hold.clone(), Eyes::new(ring, hold))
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

    #[tokio::test(start_paused = true)]
    async fn waits_for_the_screen_to_react_but_not_for_long() {
        let (ring, _, eyes) = eyes();
        ring.push(screen(5.0, None));
        let start = Instant::now();
        assert_eq!(eyes.look_after(5.0).await.unwrap().t, 5.0);
        assert_eq!(start.elapsed(), REACTS_WITHIN);
        // One from right after the action does not show its effect; one from
        // later does.
        ring.push(screen(5.05, Some((0, 0))));
        ring.push(screen(5.2, Some((40, 40))));
        let start = Instant::now();
        assert_eq!(eyes.look_after(5.0).await.unwrap().t, 5.2);
        assert!(start.elapsed().is_zero());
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
