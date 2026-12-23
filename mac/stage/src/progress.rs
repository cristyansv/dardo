//! How far each part of a drawing is while it is drawn: first the line, then
//! what belongs to it.

use crate::shape::Shape;

/// From 0 to 1, but for the scale.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Progress {
    pub line: f64,
    /// Of an arrow.
    pub head: f64,
    pub words: f64,
    /// Of a step's disc, or of a card.
    pub scale: f64,
}

impl Progress {
    /// `drawn` is how much of its time has passed.
    pub fn of(shape: &Shape, drawn: f64) -> Progress {
        // A hand moves evenly. The others slow down to where they end.
        let line = match shape {
            Shape::Ink(..) => drawn,
            _ => 1.0 - (1.0 - drawn).powi(3),
        };
        let after = |share: f64| ((line - share) / (1.0 - share)).max(0.0);
        let (words, scale) = match shape {
            Shape::Label(_) | Shape::Text(_) => (1.0, 1.0),
            Shape::Note(_) | Shape::Answer(_) | Shape::Failure => (1.0, 0.96 + 0.04 * line),
            Shape::Step(..) => (after(0.5), pop(line)),
            _ => (after(0.6), 1.0),
        };
        Progress {
            line,
            head: after(0.8),
            words,
            scale,
        }
    }
}

/// It gets a little too large, and then its size.
fn pop(share: f64) -> f64 {
    if share < 0.7 {
        0.6 + 0.48 * share / 0.7
    } else {
        1.08 - 0.08 * (share - 0.7) / 0.3
    }
}

#[cfg(test)]
mod tests {
    use freefall_system::{Point, Rect};

    use super::*;
    use crate::shape::Tool;

    const HERE: Point = Point::new(1.0, 2.0);

    fn at(shape: Shape, drawn: f64) -> [f64; 4] {
        let Progress {
            line,
            head,
            words,
            scale,
        } = Progress::of(&shape, drawn);
        [line, head, words, scale].map(|part| (part * 1000.0).round() / 1000.0)
    }

    #[test]
    fn a_line_comes_before_its_head_and_its_words() {
        let arrow = || Shape::Arrow {
            from: HERE,
            to: HERE,
            straight: false,
        };
        assert_eq!(at(arrow(), 0.0), [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(at(arrow(), 0.2), [0.488, 0.0, 0.0, 1.0], "fast at first");
        assert_eq!(at(arrow(), 0.5), [0.875, 0.375, 0.688, 1.0]);
        assert_eq!(at(arrow(), 1.0), [1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn a_hand_draws_at_an_even_pace() {
        assert_eq!(at(Shape::Ink(Tool::Pen, vec![HERE]), 0.5)[0], 0.5);
    }

    #[test]
    fn a_step_pops_up_and_its_words_follow() {
        let scales = [0.0, 0.112, 0.5, 1.0].map(|drawn| at(Shape::Step(1, HERE), drawn)[3]);
        assert_eq!(scales, [0.6, 0.806, 1.033, 1.0]);
        assert_eq!(at(Shape::Step(1, HERE), 0.5)[2], 0.75);
    }

    #[test]
    fn words_alone_are_there_at_once_and_a_card_grows_a_little() {
        assert_eq!(at(Shape::Label(HERE), 0.0)[2], 1.0);
        assert_eq!(at(Shape::Text(HERE), 0.0)[2], 1.0);
        assert_eq!(at(Shape::Note(Rect::at(HERE)), 0.0)[2..], [1.0, 0.96]);
        assert_eq!(at(Shape::Note(Rect::at(HERE)), 1.0)[3], 1.0);
    }
}
