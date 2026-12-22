//! The newest frames, with readers that wait for one they can use.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::pin::pin;
use std::rc::Rc;
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::{Instant, timeout_at};

use crate::frame::Frame;

/// How long a reader waits for a frame's description after its pixels, when
/// the capture time in it decides whether the frame counts.
const DETAILS_GRACE: Duration = Duration::from_millis(50);

#[derive(Debug)]
pub struct FrameRing {
    frames: RefCell<VecDeque<Rc<Frame>>>,
    size: usize,
    changes: Cell<u64>,
    last_changed_t: Cell<Option<f64>>,
    news: Notify,
}

impl FrameRing {
    pub fn new(size: usize) -> FrameRing {
        FrameRing {
            frames: RefCell::new(VecDeque::with_capacity(size)),
            size: size.max(1),
            changes: Cell::new(0),
            last_changed_t: Cell::new(None),
            news: Notify::new(),
        }
    }

    pub fn push(&self, frame: Frame) -> Rc<Frame> {
        let frame = Rc::new(frame);
        let mut frames = self.frames.borrow_mut();
        if frames.len() == self.size {
            frames.pop_front();
        }
        frames.push_back(frame.clone());
        drop(frames);
        if frame.changed {
            self.changes.set(self.changes.get() + 1);
            self.last_changed_t.set(Some(frame.t));
        }
        self.notify();
        frame
    }

    /// Wake the readers after something a predicate reads changed without a
    /// new frame (a description arrived, a hold ended).
    pub fn notify(&self) {
        self.news.notify_waiters();
    }

    pub fn newest(&self) -> Option<Rc<Frame>> {
        self.frames.borrow().back().cloned()
    }

    /// Up to `n` frames, oldest first.
    pub fn latest(&self, n: usize) -> Vec<Rc<Frame>> {
        let frames = self.frames.borrow();
        frames.iter().skip(frames.len().saturating_sub(n)).cloned().collect()
    }

    /// The first kept frame that matches.
    pub fn find(&self, mut matches: impl FnMut(&Frame) -> bool) -> Option<Rc<Frame>> {
        self.frames.borrow().iter().find(|f| matches(f)).cloned()
    }

    /// How many changed frames were pushed. Unlike `last_changed_t` it never
    /// ties with a clock reading taken just before.
    pub fn changes(&self) -> u64 {
        self.changes.get()
    }

    pub fn last_changed_t(&self) -> Option<f64> {
        self.last_changed_t.get()
    }

    /// The first kept frame that changed after `t`.
    pub fn changed_after(&self, t: f64) -> Option<Rc<Frame>> {
        self.find(|f| f.changed && f.t > t)
    }

    /// Wait for a frame that matches; the ones already here count.
    pub async fn wait_for(&self, matches: impl Fn(&Frame) -> bool, limit: Duration) -> Option<Rc<Frame>> {
        self.wait_until(Instant::now() + limit, |_| (self.find(&matches), None))
            .await
    }

    /// The first changed frame that shows the screen after an action.
    ///
    /// `t` is session time (when the acknowledgement arrived). With
    /// `client_t`, when the client posted the input on its own clock, a frame
    /// that says when it was captured is judged by that: it can reach the
    /// brain before the acknowledgement does, and one captured before the
    /// input never counts, however late it arrives. The pixels come before
    /// their description, so a frame without one waits `DETAILS_GRACE` first.
    pub async fn wait_change_after(&self, t: f64, limit: Duration, client_t: Option<f64>) -> Option<Rc<Frame>> {
        let mut first_seen: HashMap<u64, Instant> = HashMap::new();
        self.wait_until(Instant::now() + limit, |now| {
            let mut wake = None;
            let found = self.find(|f| {
                if !(f.changed && f.shows_after(t, client_t)) {
                    return false;
                }
                if client_t.is_none() || f.details().is_some() {
                    return true;
                }
                let ready = *first_seen.entry(f.seq).or_insert(now) + DETAILS_GRACE;
                if now < ready {
                    wake = Some(wake.map_or(ready, |w: Instant| w.min(ready)));
                }
                now >= ready
            });
            (found, wake)
        })
        .await
    }

    /// Scan now, then after every notification and at the time a scan asks
    /// to be repeated, until it finds a frame or `deadline` passes.
    async fn wait_until(
        &self,
        deadline: Instant,
        mut scan: impl FnMut(Instant) -> (Option<Rc<Frame>>, Option<Instant>),
    ) -> Option<Rc<Frame>> {
        loop {
            // Listen before scanning, so a frame cannot arrive in the gap.
            let mut news = pin!(self.news.notified());
            news.as_mut().enable();
            let now = Instant::now();
            let (found, wake) = scan(now);
            if found.is_some() || now >= deadline {
                return found;
            }
            let _ = timeout_at(wake.map_or(deadline, |w| w.min(deadline)), news).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use freefall_protocol::brain::FrameMeta;

    fn frame(seq: u64, t: f64, changed: bool) -> Frame {
        let mut frame = Frame::new([seq as u8], 10, 10, t);
        (frame.seq, frame.changed, frame.client_ts) = (seq, changed, Some(100.0 + t));
        frame
    }

    fn captured(at: f64) -> FrameMeta {
        FrameMeta {
            captured: Some(at),
            ..FrameMeta::default()
        }
    }

    const LIMIT: Duration = Duration::from_secs(1);

    #[test]
    fn keeps_the_newest_and_counts_changes() {
        let ring = FrameRing::new(2);
        for (seq, changed) in [(1, true), (2, false), (3, true)] {
            ring.push(frame(seq, seq as f64, changed));
        }
        assert_eq!(ring.latest(8).iter().map(|f| f.seq).collect::<Vec<_>>(), [2, 3]);
        assert_eq!(ring.latest(1)[0].seq, 3);
        assert!(ring.latest(0).is_empty());
        assert_eq!((ring.changes(), ring.last_changed_t()), (2, Some(3.0)));
        assert_eq!(ring.changed_after(2.0).unwrap().seq, 3);
        assert!(ring.changed_after(3.0).is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn a_reader_wakes_for_a_new_frame() {
        let ring = FrameRing::new(4);
        ring.push(frame(1, 1.0, true));
        let (found, ()) = tokio::join!(ring.wait_for(|f| f.seq == 2, LIMIT), async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            ring.push(frame(2, 1.2, true));
        });
        assert_eq!(found.unwrap().seq, 2);
    }

    #[tokio::test(start_paused = true)]
    async fn a_reader_gives_up_at_its_limit() {
        let ring = FrameRing::new(4);
        let start = Instant::now();
        assert!(ring.wait_for(|_| true, LIMIT).await.is_none());
        assert_eq!(start.elapsed(), LIMIT);
    }

    #[tokio::test(start_paused = true)]
    async fn waits_for_the_description_before_trusting_arrival_time() {
        let ring = FrameRing::new(4);
        // It arrived after the acknowledgement, but its pixels are older than the input.
        let late = ring.push(frame(1, 2.0, true));
        let (found, ()) = tokio::join!(ring.wait_change_after(1.0, LIMIT, Some(101.5)), async {
            tokio::time::sleep(Duration::from_millis(20)).await;
            late.describe(captured(101.0));
            ring.notify();
            tokio::time::sleep(Duration::from_millis(100)).await;
            let shown = ring.push(frame(2, 2.2, true));
            shown.describe(captured(102.0));
            ring.notify();
        });
        assert_eq!(found.unwrap().seq, 2);
    }

    #[tokio::test(start_paused = true)]
    async fn a_client_without_descriptions_costs_only_the_grace() {
        let ring = FrameRing::new(4);
        ring.push(frame(1, 2.0, true));
        let start = Instant::now();
        assert_eq!(ring.wait_change_after(1.0, LIMIT, Some(101.5)).await.unwrap().seq, 1);
        assert_eq!(start.elapsed(), DETAILS_GRACE);
        assert_eq!(ring.wait_change_after(1.0, LIMIT, None).await.unwrap().seq, 1);
    }
}
