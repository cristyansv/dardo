//! How the screen took an action, in four numbers. Nothing of a picture is in
//! them.

use std::rc::Rc;

use serde::{Deserialize, Serialize};

use crate::frame::Frame;
use crate::ring::FrameRing;

/// The times are milliseconds after the action, on the clock of the session.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Look {
    /// The first picture that shows a change came then. `None`: none did.
    pub first: Option<i64>,
    /// The last one of them came then.
    pub last: Option<i64>,
    /// Somebody looked then.
    pub look: i64,
    /// How much of the screen changed after the first of them, from 0 to 1.
    /// `None`: nobody knows any more.
    pub then: Option<f64>,
}

impl Look {
    /// Somebody looks `now` at what was done at `acted`. `first`: the first
    /// picture that shows a change.
    pub fn after(acted: f64, first: Option<&Rc<Frame>>, ring: &FrameRing, now: f64) -> Look {
        // A picture can be here before the app has said that it did it.
        let ms = |t: f64| ((t - acted) * 1000.0).round().max(0.0) as i64;
        let last = first.map(|first| ring.last_changed_t().map_or(first.t, |t| t.max(first.t)));
        Look {
            first: first.map(|first| ms(first.t)),
            last: last.map(ms),
            look: ms(now),
            then: first.and_then(|first| changed_after(first, ring)),
        }
    }
}

fn changed_after(first: &Rc<Frame>, ring: &FrameRing) -> Option<f64> {
    let frames = ring.latest(usize::MAX);
    // The ones after it are all here as long as it is here itself.
    let at = frames.iter().position(|frame| Rc::ptr_eq(frame, first))?;
    let later = frames[at + 1..].iter().filter(|frame| frame.changed);
    let areas: Vec<Edges> = later.map(|frame| edges(frame)).collect::<Option<_>>()?;
    let whole = f64::from(first.width) * f64::from(first.height);
    let part = (covered(&areas) as f64 / whole).min(1.0);
    Some((part * 10_000.0).round() / 10_000.0)
}

/// Left, top, right and bottom.
type Edges = [i64; 4];

/// Of what changed in a frame, within its picture.
fn edges(frame: &Frame) -> Option<Edges> {
    let [x, y, w, h] = frame.changed_area()?;
    let (width, height) = (i64::from(frame.width), i64::from(frame.height));
    Some([
        x.clamp(0, width),
        y.clamp(0, height),
        x.saturating_add(w).clamp(0, width),
        y.saturating_add(h).clamp(0, height),
    ])
}

/// How many pixels these areas cover together.
fn covered(areas: &[Edges]) -> i64 {
    // Every edge goes through the whole picture: what is between two of them is
    // in an area or it is not.
    let lines = |side: usize| {
        let mut lines: Vec<i64> = areas.iter().flat_map(|area| [area[side], area[side + 2]]).collect();
        lines.sort_unstable();
        lines
    };
    let mut pixels = 0;
    for x in lines(0).windows(2) {
        for y in lines(1).windows(2) {
            let is_in =
                |[left, top, right, bottom]: &Edges| (*left..*right).contains(&x[0]) && (*top..*bottom).contains(&y[0]);
            if areas.iter().any(is_in) {
                pixels += (x[1] - x[0]) * (y[1] - y[0]);
            }
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use freefall_protocol::brain::FrameMeta;

    use super::*;

    /// A picture of 100x100 that came at `t`. `at`: where it changed, or why
    /// nobody knows.
    fn frame(t: f64, at: Option<&[i64]>) -> Frame {
        let mut frame = Frame::new([0], 100, 100, t);
        frame.changed = at.is_none_or(|area| !area.is_empty());
        frame.describe(FrameMeta {
            changed_rect: at.map(<[i64]>::to_vec),
            ..FrameMeta::default()
        });
        frame
    }

    /// Something was done at 1.0. Of these pictures the first shows it, and
    /// somebody looks at 1.5.
    fn look(ring: &FrameRing, frames: impl IntoIterator<Item = Frame>) -> Look {
        let frames: Vec<_> = frames.into_iter().map(|frame| ring.push(frame)).collect();
        Look::after(1.0, frames.first(), ring, 1.5)
    }

    #[test]
    fn it_says_when_the_screen_changed_and_how_much_after_the_first_time() {
        let shown = look(
            &FrameRing::new(8),
            [
                frame(1.12, Some(&[0, 0, 100, 100])),
                frame(1.2, Some(&[10, 10, 20, 10])),
                frame(1.31, Some(&[20, 10, 20, 20])),
                frame(1.4, Some(&[])),
            ],
        );
        let expected = Look {
            first: Some(120),
            last: Some(310),
            look: 500,
            // 200 pixels and 400, and 100 of them are the same.
            then: Some(0.05),
        };
        assert_eq!(shown, expected);
        let text = r#"{"first":120,"last":310,"look":500,"then":0.05}"#;
        assert_eq!(serde_json::to_string(&shown).unwrap(), text);
        assert_eq!(serde_json::from_str::<Look>(text).unwrap(), expected);
    }

    #[test]
    fn a_first_picture_that_is_all_there_is_says_so() {
        let shown = look(&FrameRing::new(8), [frame(0.98, Some(&[0, 0, 5, 5]))]);
        assert_eq!(
            (shown.first, shown.last),
            (Some(0), Some(0)),
            "it was here before the answer"
        );
        assert_eq!(shown.then, Some(0.0));
        let shown = look(&FrameRing::new(8), []);
        assert_eq!(
            (shown.first, shown.last, shown.look, shown.then),
            (None, None, 500, None)
        );
    }

    #[test]
    fn what_nobody_knows_is_not_made_up() {
        let first = || frame(1.1, Some(&[0, 0, 5, 5]));
        let silent = look(&FrameRing::new(8), [first(), frame(1.2, None)]);
        assert_eq!(
            (silent.last, silent.then),
            (Some(200), None),
            "the app does not say where"
        );
        let gone = look(
            &FrameRing::new(2),
            [
                first(),
                frame(1.2, Some(&[0, 0, 5, 5])),
                frame(1.3, Some(&[0, 0, 5, 5])),
            ],
        );
        assert_eq!((gone.first, gone.last, gone.then), (Some(100), Some(300), None));
    }

    #[test]
    fn an_area_beyond_the_picture_ends_with_it() {
        let shown = look(
            &FrameRing::new(8),
            [
                frame(1.1, Some(&[0, 0, 5, 5])),
                frame(1.2, Some(&[-10, 90, i64::MAX, i64::MAX])),
                frame(1.3, Some(&[50, 50, -5, 5])),
            ],
        );
        assert_eq!(shown.then, Some(0.1));
    }
}
