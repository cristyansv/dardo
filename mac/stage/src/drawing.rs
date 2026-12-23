//! What a line of the agent says about a drawing.

use std::iter::once;
use std::time::Duration;

use freefall_lines::drawing;
use freefall_system::Point;

use crate::answer::plain;
use crate::colour::Colour;
use crate::curve;
use crate::placing::{self, Ground};
use crate::shape::{Shape, Tool};

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Drawing {
    /// The agent's own: another one with the same name takes its place.
    pub name: Option<String>,
    pub shape: Shape,
    /// Empty: none.
    pub words: String,
    /// A symbol of the system.
    pub icon: Option<String>,
    /// `None`: Freefall's.
    pub colour: Option<Colour>,
    /// Of its line, in points.
    pub width: f64,
    pub keep: bool,
    /// How long drawing it takes.
    pub draws: Duration,
}

impl Drawing {
    /// `None`: the line draws nothing there.
    pub fn read(line: &drawing::Drawing, ground: Ground) -> Option<Drawing> {
        let mut drawing = Drawing::plain(placing::shape(line, ground)?, &line.words);
        drawing.name = line.id.clone();
        drawing.icon = line.icon.clone();
        drawing.colour = line.color.as_deref().and_then(Colour::read);
        drawing.width = line.width.map_or(drawing.width, f64::from);
        // An answer goes when it was read.
        drawing.keep = line.keep && !drawing.is_answer();
        if let (Some(speed), Shape::Ink(_, points)) = (line.speed, &drawing.shape) {
            drawing.draws = by_hand(points, f64::from(speed));
        }
        Some(drawing)
    }

    /// With the look of a line that says nothing about it.
    pub fn plain(shape: Shape, words: &str) -> Drawing {
        let (width, draws) = match &shape {
            Shape::Arrow { .. } => (3.5, AT_A_STROKE),
            Shape::Ink(Tool::Stroke, points) => (3.5, by_hand(points, 1400.0)),
            Shape::Ink(Tool::Pen, points) => (3.5, by_hand(points, 700.0)),
            Shape::Ink(Tool::Marker, points) => (16.0, by_hand(points, 900.0)),
            _ => (3.0, AT_A_STROKE),
        };
        Drawing {
            name: None,
            keep: false,
            shape,
            words: words.to_owned(),
            icon: None,
            colour: None,
            width,
            draws,
        }
    }

    /// What did not work, and what was tried for it. A model wrote them, and
    /// here nothing stands out but the first.
    pub fn failure(what: &str, tried: &[String]) -> Drawing {
        let tried = tried.iter().map(|tried| format!("\n- {}", plain(tried)));
        let words: String = once(format!("## {}", plain(what))).chain(tried).collect();
        Drawing::plain(Shape::Failure, &words)
    }

    /// It has the card that there is one of.
    pub fn is_answer(&self) -> bool {
        matches!(self.shape, Shape::Answer(_) | Shape::Failure)
    }
}

const AT_A_STROKE: Duration = Duration::from_millis(450);

/// At a speed in points per second, and never so fast or slow that nobody
/// follows it.
fn by_hand(points: &[Point], speed: f64) -> Duration {
    Duration::from_secs_f64((curve::length(points) / speed.max(1.0)).clamp(0.2, 6.0))
}

#[cfg(test)]
mod tests {
    use freefall_system::{Mapping, Rect};

    use super::*;
    use crate::testing::drawing;

    fn read(text: &str) -> Drawing {
        let picture = Mapping {
            width: 2000,
            height: 1000,
            display: 1,
            area: Rect::new(0.0, 0.0, 2000.0, 1000.0),
        };
        Drawing::read(&drawing(text), Ground::Picture(picture)).unwrap()
    }

    #[test]
    fn a_line_says_how_it_looks() {
        let saved = read("box 10 20 100 50 \"Save\" @save keep color=blue width=8");
        assert_eq!(
            (saved.name.as_deref(), saved.words.as_str(), saved.keep),
            (Some("save"), "Save", true)
        );
        assert_eq!((saved.colour, saved.width), (Colour::read("blue"), 8.0));
        let plain = read("box 10 20 100 50");
        assert_eq!(plain, Drawing::plain(plain.shape.clone(), ""));
        assert_eq!(
            (plain.name, plain.colour, plain.icon, plain.keep),
            (None, None, None, false)
        );
        assert_eq!(
            read("card 10 20 \"Sends it\" icon=star.fill").icon.as_deref(),
            Some("star.fill")
        );
        let answer = read("answer \"It is there.\" keep");
        assert!(answer.is_answer() && !answer.keep, "none of them stays behind");
    }

    #[test]
    fn a_failure_is_a_title_and_a_list() {
        let tried = ["Open **Audio**: gone", "Load `it` again"].map(String::from);
        let failed = Drawing::failure("I could **not** copy it.", &tried);
        assert_eq!(
            failed.words,
            "## I could not copy it.\n- Open Audio: gone\n- Load it again"
        );
        assert!(failed.is_answer() && !failed.keep);
        assert_eq!(Drawing::failure("No network.", &[]).words, "## No network.");
    }

    #[test]
    fn a_line_is_as_wide_as_its_kind() {
        for (text, width) in [
            ("circle 100 100 20", 3.0),
            ("arrow 10 10 100 100", 3.5),
            ("pen 10 10 100 0", 3.5),
            ("stroke 10 10 100 10", 3.5),
            ("marker 10 10 100 0", 16.0),
            ("marker 10 10 100 0 width=20", 20.0),
        ] {
            assert_eq!(read(text).width, width, "{text}");
        }
    }

    #[test]
    fn ink_takes_as_long_as_a_hand() {
        for (text, ms) in [
            ("box 10 10 100 100", 450),
            ("pen 10 10 700 0", 1000),
            ("marker 10 10 900 0", 1000),
            ("stroke 10 10 1410 10", 1000),
            ("pen 10 10 700 0 speed=1400", 500),
            ("pen 10 10 1 0", 200),
            ("pen 10 10 1900 0 speed=50", 6000),
        ] {
            assert_eq!(read(text).draws, Duration::from_millis(ms), "{text}");
        }
    }
}
