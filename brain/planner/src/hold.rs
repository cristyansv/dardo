//! Whether the frames in the ring can still be trusted.
//!
//! The client stops sending the screen while it cannot hide something on it,
//! such as a password field. What arrived before that is old, and stays old
//! until a frame arrives after the client resumed. The same holds after the
//! user stopped a run: the next one waits for a newer frame.

use std::cell::{Cell, RefCell};

use freefall_kernel::Frame;

#[derive(Debug, Default)]
pub struct FrameHold {
    /// Why the client holds frames now.
    reason: RefCell<Option<String>>,
    /// Counts the holds. Client sequence numbers and clock readings cannot
    /// tell frames before and after one apart: a capture can restart, and
    /// frames can share a clock tick.
    generation: Cell<i64>,
    /// Frames up to this time are from before a stop.
    stopped_at: Cell<Option<f64>>,
}

impl FrameHold {
    /// What the client says now: a reason while it holds frames.
    pub fn report(&self, reason: Option<String>) {
        if reason.is_some() && self.reason.borrow().is_none() {
            self.generation.set(self.generation.get() + 1);
        }
        self.reason.replace(reason);
    }

    /// The mark of a frame that arrives now ([`Frame::hold_generation`]).
    pub fn mark(&self) -> i64 {
        if self.reason.borrow().is_some() {
            -1
        } else {
            self.generation.get()
        }
    }

    /// A run was stopped at `t`: what the screen showed then no longer counts.
    pub fn stopped(&self, t: f64) {
        self.stopped_at.set(Some(t));
    }

    /// The client holds frames now.
    pub fn is_on(&self) -> bool {
        self.reason.borrow().is_some()
    }

    /// The frame came before a hold, or during one.
    pub fn covers(&self, frame: &Frame) -> bool {
        self.is_on() || frame.hold_generation != self.generation.get()
    }

    /// A new plan may be made from this frame.
    pub fn trusts(&self, frame: &Frame) -> bool {
        !self.covers(frame) && self.stopped_at.get().is_none_or(|t| frame.t > t)
    }

    /// What to say about a line that would act on a covered frame.
    pub fn message(&self) -> String {
        match &*self.reason.borrow() {
            Some(why) => format!("held: the app is not sending the screen ({why}); wait until it does"),
            None => "held: waiting for a fresh frame after the app resumed sending the screen".into(),
        }
    }

    /// Why no frame can be trusted, in a few words.
    pub fn why(&self) -> String {
        self.reason
            .borrow()
            .clone()
            .unwrap_or_else(|| "waiting for a fresh frame after capture resumed".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::frame_at;

    fn frame(hold: &FrameHold, t: f64) -> Frame {
        let mut frame = frame_at(1, t);
        frame.hold_generation = hold.mark();
        frame
    }

    #[test]
    fn frames_from_before_or_during_a_hold_stay_old() {
        let hold = FrameHold::default();
        let before = frame(&hold, 1.0);
        assert!(hold.trusts(&before) && !hold.is_on());
        hold.report(Some("a password field".into()));
        hold.report(Some("a password field".into()));
        let during = frame(&hold, 2.0);
        assert!(hold.covers(&before) && hold.covers(&during));
        assert!(hold.message().contains("a password field"));
        hold.report(None);
        assert!(hold.covers(&before) && hold.covers(&during));
        assert!(hold.message().contains("fresh frame"));
        // The same clock tick, but after the hold.
        assert!(hold.trusts(&frame(&hold, 2.0)));
    }

    #[test]
    fn after_a_stop_only_newer_frames_count() {
        let hold = FrameHold::default();
        hold.stopped(5.0);
        assert!(!hold.trusts(&frame(&hold, 5.0)) && hold.trusts(&frame(&hold, 5.1)));
        assert!(!hold.covers(&frame(&hold, 5.0)));
    }
}
