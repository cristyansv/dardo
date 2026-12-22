//! Notice, while the model writes, that the screen is no longer the one it
//! is writing for: a dialog, an error, another app.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::pending;
use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::decider::needs_replan;
use freefall_kernel::{Decider, Frame};
use freefall_lines::ElementTable;

use crate::planner::Planner;
use crate::runner::Parts;

/// A change right after a line ran is its effect.
const OURS_S: f64 = 1.0;
/// A smaller share of the screen makes no plan stale: a caret, a counter.
const SMALL: f64 = 0.02;
const STALE: f64 = 0.6;
/// How long the description of a frame may take after its pixels, and the
/// table the client reads for it.
const DESCRIPTION: Duration = Duration::from_millis(100);
const TABLE: Duration = Duration::from_millis(200);
/// Pixels by which an area that keeps changing may grow.
const MARGIN: i64 = 8;
const AREAS: usize = 16;

/// The areas that changed on their own during a run: a video, a ticker.
#[derive(Debug, Default)]
pub struct Restless(RefCell<VecDeque<[i64; 4]>>);

impl Restless {
    /// The area was changing before. It is remembered either way.
    fn knows(&self, area: [i64; 4]) -> bool {
        let [x, y, w, h] = area;
        let mut known = self.0.borrow_mut();
        let inside = |&[l, t, kw, kh]: &[i64; 4]| {
            x >= l - MARGIN && y >= t - MARGIN && x + w <= l + kw + MARGIN && y + h <= t + kh + MARGIN
        };
        if known.iter().any(inside) {
            return true;
        }
        if known.len() == AREAS {
            known.pop_front();
        }
        known.push_back(area);
        false
    }
}

impl Planner {
    /// End the turn when its plan is stale. Returns only then.
    pub(crate) async fn watch(&self, base: &Rc<Frame>, asked: f64) {
        let Parts { settings, ring, .. } = self.parts();
        let Some(judge) = self.minds.decider.as_deref() else {
            return pending().await;
        };
        if settings.dry_run() || settings.guide() {
            return pending().await;
        }
        let mut seen = base.seq;
        loop {
            let news = |f: &Frame| {
                let ours = self.runner.reaction.last_sent_at().is_some_and(|t| f.t - t < OURS_S);
                f.changed && f.t > asked && f.seq > seen && !ours
            };
            let Some(first) = ring.wait_for(news, Duration::from_secs(60)).await else {
                continue;
            };
            let frame = ring.newest().filter(|f| news(f)).unwrap_or(first);
            seen = frame.seq;
            if self.is_stale(judge, &frame, base).await {
                self.runner
                    .story
                    .tell("The screen changed unexpectedly; re-plan from the new screenshot.");
                return self.runner.halt.end_turn();
            }
        }
    }

    async fn is_stale(&self, judge: &dyn Decider, frame: &Rc<Frame>, base: &Frame) -> bool {
        let described = |f: &Frame| f.seq == frame.seq && f.details().is_some();
        self.parts().ring.wait_for(described, DESCRIPTION).await;
        if let Some(area) = changed_area(frame).filter(|_| same_windows(frame, base)) {
            let [_, _, w, h] = area;
            if ((w * h) as f64) < SMALL * f64::from(frame.width) * f64::from(frame.height) {
                return false;
            }
            // A video goes on, and accessibility sees nothing new. A change in
            // a new area is always asked about: a dialog drawn only in pixels
            // leaves the table as it was.
            if self.restless.knows(area) && self.same_elements(frame).await {
                return false;
            }
        }
        let story = self.runner.story.recent(6);
        let plan = if story.is_empty() { self.runner.task() } else { &story };
        let text = format!("Task: {}\nPlan so far: {plan}", self.runner.task());
        self.probability(judge, needs_replan(), &text, frame)
            .await
            .is_some_and(|p| p >= STALE)
    }

    /// The table read for this frame is the one the turn was planned on.
    async fn same_elements(&self, frame: &Frame) -> bool {
        let Some(planned) = self.runner.table() else {
            return false;
        };
        let now = self.parts().elements.wait_for(frame, TABLE).await;
        let planned = &planned.elements;
        let same =
            |ElementTable { elements: now, .. }: &ElementTable| now.list == planned.list || now.rows == planned.rows;
        now.is_some_and(|now| now.frame_seq >= frame.seq && same(&now))
    }
}

/// Where the frame changed, if the client said so. Nothing changed: no size.
fn changed_area(frame: &Frame) -> Option<[i64; 4]> {
    let details = frame.details();
    match details.as_ref()?.changed_rect.as_deref()? {
        [] => Some([0; 4]),
        rect => rect.try_into().ok(),
    }
}

/// No window opened or closed, and the capture kept its size. A dialog
/// matters however few pixels it covers.
fn same_windows(frame: &Frame, base: &Frame) -> bool {
    let windows = |f: &Frame| f.details().as_ref().and_then(|d| d.windows);
    frame.same_size(base) && windows(frame) == windows(base)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::frame_at;
    use freefall_protocol::brain::FrameMeta;

    #[test]
    fn an_area_that_keeps_changing_is_known() {
        let restless = Restless::default();
        assert!(!restless.knows([100, 100, 50, 50]));
        assert!(restless.knows([95, 95, 60, 60]) && restless.knows([110, 110, 5, 5]));
        assert!(!restless.knows([100, 100, 80, 50]));
        for i in 0..AREAS as i64 {
            restless.knows([1_000 * i, 500, 10, 10]);
        }
        assert!(
            !restless.knows([100, 100, 50, 50]),
            "forgotten after {AREAS} newer ones"
        );
    }

    #[test]
    fn a_window_or_a_new_size_is_never_a_small_change() {
        let with = |windows, rect: Option<Vec<i64>>| {
            let frame = frame_at(1, 0.0);
            frame.describe(FrameMeta {
                windows,
                changed_rect: rect,
                ..FrameMeta::default()
            });
            frame
        };
        let base = with(Some(1), None);
        assert!(same_windows(&with(Some(1), None), &base) && !same_windows(&with(Some(2), None), &base));
        assert_eq!(changed_area(&with(None, Some(vec![1, 2, 3, 4]))), Some([1, 2, 3, 4]));
        assert_eq!(changed_area(&with(None, Some(vec![]))), Some([0; 4]));
        assert_eq!(
            (changed_area(&with(None, None)), changed_area(&frame_at(1, 0.0))),
            (None, None)
        );
    }
}
