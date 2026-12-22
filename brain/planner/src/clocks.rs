//! When each step of a line happened, and how long each took.

use std::cell::RefCell;

use freefall_kernel::clock::ms;
use freefall_kernel::ring::FrameRing;
use freefall_protocol::brain::ClockReport;

use crate::hands::LineId;

/// The steps of one line, on the session clock.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Marks {
    /// The screen the model saw arrived.
    pub seen: Option<f64>,
    pub asked: Option<f64>,
    /// The model's server answered.
    pub answered: Option<f64>,
    pub line_started: Option<f64>,
    pub line_ended: Option<f64>,
    pub posted: Option<f64>,
    /// The first frame that changed after it.
    pub reacted: Option<f64>,
    /// The model was asked again, with that frame.
    pub shown: Option<f64>,
}

impl Marks {
    /// For a line nobody waited for a model to write.
    pub fn at(t: f64, seen: f64) -> Marks {
        let t = Some(t);
        Marks {
            seen: Some(seen),
            asked: t,
            answered: t,
            line_started: t,
            line_ended: t,
            ..Marks::default()
        }
    }

    pub fn report(&self, cmd_id: String) -> ClockReport {
        ClockReport {
            cmd_id,
            obs: ms(self.seen, self.asked),
            net: ms(self.asked, self.answered),
            inf: ms(self.answered.or(self.asked), self.line_started),
            line: ms(self.line_started, self.line_ended),
            disp: ms(self.line_ended, self.posted),
            app: ms(self.posted, self.reacted),
            fb: ms(self.reacted, self.shown),
        }
    }
}

/// Lines whose effect on the screen has not reached the model yet.
#[derive(Debug, Default)]
pub struct Unseen(RefCell<Vec<(LineId, Marks)>>);

impl Unseen {
    pub fn add(&self, id: LineId, marks: Marks) {
        self.0.borrow_mut().push((id, marks));
    }

    /// A frame that changed within `limit` seconds of a line is its effect.
    /// Returns the lines that learned something.
    pub fn look(&self, ring: &FrameRing, limit: f64) -> Vec<(LineId, Marks)> {
        let mut news = vec![];
        for (id, marks) in self.0.borrow_mut().iter_mut().filter(|(_, m)| m.reacted.is_none()) {
            let Some(posted) = marks.posted else { continue };
            if let Some(frame) = ring.changed_after(posted).filter(|f| f.t - posted <= limit) {
                marks.reacted = Some(frame.t);
                news.push((*id, *marks));
            }
        }
        news
    }

    /// The model is asked at `now` with a frame from `seen`: every effect up
    /// to it is shown. Returns those lines and forgets the ones that never
    /// had one.
    pub fn show(&self, seen: f64, now: f64) -> Vec<(LineId, Marks)> {
        let shown = |(id, mut marks): (LineId, Marks)| {
            marks.reacted.filter(|t| *t <= seen)?;
            marks.shown = Some(now);
            Some((id, marks))
        };
        self.0.take().into_iter().filter_map(shown).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::frame_at;

    #[test]
    fn a_line_learns_when_the_screen_reacted_and_the_model_saw_it() {
        let (ring, unseen) = (FrameRing::new(4), Unseen::default());
        let posted = |t| Marks {
            posted: Some(t),
            ..Marks::at(0.5, 0.0)
        };
        unseen.add(1, posted(1.0));
        unseen.add(2, posted(3.0));
        assert!(unseen.look(&ring, 1.5).is_empty());
        ring.push(frame_at(1, 1.2));
        assert_eq!(
            unseen.look(&ring, 1.5),
            [(
                1,
                Marks {
                    reacted: Some(1.2),
                    ..posted(1.0)
                }
            )]
        );
        ring.push(frame_at(2, 9.0)); // too late to be the second line's doing
        assert!(unseen.look(&ring, 1.5).is_empty());

        let shown = unseen.show(9.0, 9.5);
        let report = shown[0].1.report("c_1".into());
        assert_eq!((shown.len(), report.app, report.fb), (1, Some(200.0), Some(8300.0)));
        assert_eq!(
            (report.obs, report.net, report.disp),
            (Some(500.0), Some(0.0), Some(500.0))
        );
        assert!(unseen.show(9.9, 9.9).is_empty());
    }
}
