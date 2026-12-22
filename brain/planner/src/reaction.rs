//! Did the screen react to what was just done?

use std::cell::RefCell;

use freefall_kernel::clock::seconds;
use freefall_kernel::ring::FrameRing;
use freefall_lines::Command;

/// When a line was posted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Posted {
    /// On the session clock.
    pub at: f64,
    /// On the client's own clock, the one its frames' capture times use.
    pub client_at: Option<f64>,
}

/// What the ring held just before a line was sent.
#[derive(Debug, Clone, Copy, Default)]
pub struct Before {
    changes: u64,
    seq: Option<u64>,
}

impl Before {
    pub fn now(ring: &FrameRing) -> Before {
        Before {
            changes: ring.changes(),
            seq: ring.newest().map(|f| f.seq),
        }
    }
}

struct Ran {
    cmd: Command,
    posted: Posted,
    before: Before,
}

/// The last action sent since the last wait, and the last one that worked.
#[derive(Default)]
pub struct Reaction {
    sent: RefCell<Option<Posted>>,
    ran: RefCell<Option<Ran>>,
}

impl Reaction {
    /// A line went out, and maybe nothing came of it.
    pub fn sent(&self, posted: Posted) {
        self.sent.replace(Some(posted));
    }

    /// A line went out and the client ran it.
    pub fn ran(&self, cmd: &Command, posted: Posted, before: Before) {
        self.sent(posted);
        self.ran.replace(Some(Ran {
            cmd: cmd.clone(),
            posted,
            before,
        }));
    }

    pub fn last_sent_at(&self) -> Option<f64> {
        self.sent.borrow().map(|p| p.at)
    }

    /// Wait, up to `limit` seconds, until the screen shows a reaction to the
    /// last action. When a click or a Return changed nothing, returns what to
    /// tell the model.
    pub async fn settle(&self, ring: &FrameRing, limit: f64) -> Option<String> {
        let ran = self.ran.take();
        let sent = self.sent.take()?; // nothing was sent: nothing to wait for
        if ring
            .wait_change_after(sent.at, seconds(limit), sent.client_at)
            .await
            .is_some()
        {
            return None;
        }
        let ran = ran.filter(|r| !r.moved(ring))?;
        no_change_advice(&ran.cmd)
    }
}

impl Ran {
    /// The ring counted a changed frame since the line was sent. Counted, not
    /// timed: a coarse clock can stamp the frame that shows the change with
    /// the input's own time, and a frame can arrive before the
    /// acknowledgement. With the client's post time, a frame captured before
    /// the input does not count.
    fn moved(&self, ring: &FrameRing) -> bool {
        let new = ring.changes() - self.before.changes;
        let (Some(client_at), Some(seq)) = (self.posted.client_at, self.before.seq) else {
            return new > 0;
        };
        let kept: Vec<_> = ring
            .latest(usize::MAX)
            .into_iter()
            .filter(|f| f.changed && f.seq > seq)
            .collect();
        // Some fell out of the ring: their capture time is unknown.
        (kept.len() as u64) < new || kept.iter().any(|f| f.captured().is_none_or(|t| t >= client_at))
    }
}

fn no_change_advice(cmd: &Command) -> Option<String> {
    let advice = match cmd.verb.as_str() {
        "press" if cmd.keys().any(|k| k == "return") => {
            "In web browsers or background mode, Return may not submit the form: try clicking the Search or Submit \
             button or focusing the field first."
        }
        "click" | "double" | "el_press" => "Verify the target position or try a different control.",
        _ => return None,
    };
    Some(format!("No visible screen change after {}. {advice}", cmd.as_written()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{frame_at, line_in, table};
    use freefall_protocol::brain::FrameMeta;
    use serde_json::json;
    use tokio::time::Instant;

    const AT: Posted = Posted {
        at: 1.0,
        client_at: None,
    };

    /// Send `text` at 1 s on an empty screen, then let `frames` arrive.
    async fn after(text: &str, posted: Posted, frames: &[(f64, bool, Option<f64>)]) -> Option<String> {
        let ring = FrameRing::new(3);
        ring.push(frame_at(1, 0.0));
        let reaction = Reaction::default();
        let before = Before::now(&ring);
        for (i, &(t, changed, captured)) in frames.iter().enumerate() {
            let mut frame = frame_at(2 + i as u64, t);
            frame.changed = changed;
            if captured.is_some() {
                frame.client_ts = captured;
                frame.describe(FrameMeta {
                    captured,
                    ..FrameMeta::default()
                });
            }
            ring.push(frame);
        }
        let ok = table(json!([{"n": 1, "role": "AXButton", "title": "OK", "x": 0, "y": 0, "w": 9, "h": 9}]));
        reaction.ran(&line_in(text, &ok), posted, before);
        reaction.settle(&ring, 1.5).await
    }

    #[tokio::test(start_paused = true)]
    async fn advises_after_a_click_or_return_that_changed_nothing() {
        for (text, advice) in [
            ("click 1 1", "target position"),
            ("press return", "Search or Submit"),
            ("press #1", "control"),
        ] {
            assert!(
                after(text, AT, &[(1.1, false, None)]).await.unwrap().contains(advice),
                "{text}"
            );
        }
        for quiet in ["press tab", "type \"x\"", "scroll 1 1 0 5"] {
            assert_eq!(after(quiet, AT, &[]).await, None, "{quiet}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_change_is_a_reaction_even_when_the_clock_is_coarse() {
        assert_eq!(after("click 1 1", AT, &[(1.2, true, None)]).await, None);
        assert_eq!(after("click 1 1", AT, &[(1.0, true, None)]).await, None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_frame_captured_before_the_input_does_not_count() {
        let posted = Posted {
            at: 1.0,
            client_at: Some(50.0),
        };
        assert!(after("click 1 1", posted, &[(1.2, true, Some(49.9))]).await.is_some());
        assert_eq!(after("click 1 1", posted, &[(1.2, true, Some(50.0))]).await, None);
        // More changes than the ring keeps: the lost ones may have shown it.
        let lost = [(1.2, true, Some(49.0)); 4];
        assert_eq!(after("click 1 1", posted, &lost).await, None);
    }

    #[tokio::test(start_paused = true)]
    async fn waits_only_after_something_was_sent() {
        let ring = FrameRing::new(3);
        let start = Instant::now();
        assert_eq!(Reaction::default().settle(&ring, 1.5).await, None);
        assert!(start.elapsed().is_zero());
    }
}
