//! How much one turn may draw with the mouse.
//!
//! A drawing is otherwise bounded only by the length of the model's reply,
//! and the limit in the prompt is only text. Going past it is not a denial:
//! the rest of the turn is skipped and the model finishes the drawing next
//! turn.

use freefall_lines::Command;
use freefall_lines::commands::{MAX_STROKE_POINTS, MAX_STROKES_PER_TURN};

use crate::refusal::Refusal;

#[derive(Debug, Default)]
pub struct StrokeLimit {
    strokes: usize,
    points: usize,
    capped: bool,
}

impl StrokeLimit {
    /// A line of this turn went past a limit.
    pub fn is_capped(&self) -> bool {
        self.capped
    }

    /// Count one line, in command order. Once a line went past, every later
    /// line is skipped except a release: letting go always runs.
    pub fn refuse(&mut self, cmd: &Command, mouse_down: bool) -> Option<Refusal> {
        if self.capped {
            let lets_go = cmd.verb == "release" && (cmd.key() != "mouse" || mouse_down);
            return (!lets_go).then(|| Refusal::skipped("an earlier line went past the drawing limit"));
        }
        if cmd.verb == "drag" || cmd.holds_mouse() {
            if self.strokes >= MAX_STROKES_PER_TURN {
                return Some(self.cap(cmd, format!("more than {MAX_STROKES_PER_TURN} strokes in one turn")));
            }
            self.strokes += 1;
            if cmd.holds_mouse() {
                self.points = 0;
            }
        } else if cmd.verb == "move" && mouse_down {
            if self.points >= MAX_STROKE_POINTS {
                return Some(self.cap(cmd, format!("more than {MAX_STROKE_POINTS} move points in one stroke")));
            }
            self.points += 1;
        }
        None
    }

    fn cap(&mut self, cmd: &Command, why: String) -> Refusal {
        self.capped = true;
        let advice = format!(
            "{} and the rest of that turn were skipped: {why}. One turn draws at most {MAX_STROKES_PER_TURN} strokes \
             and {MAX_STROKE_POINTS} move points in one stroke; look at the new screenshot and draw the rest now.",
            cmd.as_written()
        );
        Refusal {
            advice: Some(advice),
            ..Refusal::skipped(&why)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::line;

    /// The first refusal of `times` copies of a line.
    fn refuse(limit: &mut StrokeLimit, text: &str, times: usize, mouse_down: bool) -> Option<Refusal> {
        (0..times).find_map(|_| limit.refuse(&line(text), mouse_down))
    }

    #[test]
    fn caps_strokes_and_then_skips_all_but_letting_go() {
        let mut limit = StrokeLimit::default();
        assert_eq!(
            refuse(&mut limit, "drag 1 1 2 2", MAX_STROKES_PER_TURN - 1, false),
            None
        );
        assert_eq!(refuse(&mut limit, "hold mouse", 1, false), None);
        let past = refuse(&mut limit, "drag 1 1 2 2", 1, true).unwrap();
        assert!(past.why.contains("6 strokes") && past.advice.unwrap().contains("draw the rest"));
        assert_eq!(refuse(&mut limit, "click 1 1", 1, true).unwrap().advice, None);
        assert_eq!(refuse(&mut limit, "release shift", 1, false), None);
        assert_eq!(refuse(&mut limit, "release mouse", 1, true), None);
        assert!(refuse(&mut limit, "release mouse", 1, false).is_some());
    }

    #[test]
    fn caps_the_points_of_each_stroke() {
        let mut limit = StrokeLimit::default();
        assert_eq!(refuse(&mut limit, "move 1 1", 100, false), None);
        for _ in 0..2 {
            assert_eq!(refuse(&mut limit, "hold mouse", 1, false), None);
            assert_eq!(refuse(&mut limit, "move 1 1", MAX_STROKE_POINTS, true), None);
        }
        assert!(
            refuse(&mut limit, "move 1 1", 1, true)
                .unwrap()
                .why
                .contains("40 move points")
        );
        assert!(limit.is_capped());
    }
}
