//! Shapes, ink, words and cards that a line draws over the screen.

mod look;
mod read;
mod words;

use std::fmt::{self, Display, Formatter};

use crate::element::Target;
use crate::place::{Area, Place, Point, numbers};
use crate::quotes::quote;

pub use look::{COLORS, MIN_ALPHA};
pub use words::MAX_ANSWER;

#[derive(Debug, Clone, PartialEq)]
pub struct Drawing {
    pub shape: Shape,
    pub place: Place,
    /// In it or beside it. Empty: none.
    pub words: String,
    /// Another drawing with the same name takes its place, and a line can erase it by its name.
    pub id: Option<String>,
    /// It stays until a line erases it.
    pub keep: bool,
    /// One of [`COLORS`], `#rrggbb` or `#rrggbbaa`.
    pub color: Option<String>,
    /// A symbol of the system, by its name.
    pub icon: Option<String>,
    /// Of its line, in points.
    pub width: Option<u8>,
    /// Of the hand that draws it, in points per second.
    pub speed: Option<u16>,
    /// An arrow without its curve.
    pub straight: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Box,
    Highlight,
    Ellipse,
    Circle,
    Line,
    Arrow,
    /// Through points of the picture.
    Stroke,
    /// By hand, as a path of small moves.
    Pen,
    Marker,
    /// The number of a step, in a circle.
    Step(u8),
    Label,
    /// Words without anything around them.
    Text,
    /// A few lines of words.
    Card,
    /// A long answer, which stays until the user closes it.
    Answer,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Erase {
    Named(String),
    In(Area),
}

impl Drawing {
    /// With the look that a drawing has when its line says nothing about it.
    pub fn new(shape: Shape, place: Place) -> Drawing {
        Drawing {
            shape,
            place,
            words: String::new(),
            id: None,
            keep: false,
            color: None,
            icon: None,
            width: None,
            speed: None,
            straight: false,
        }
    }

    pub fn target(&self) -> Option<&Target> {
        match &self.place {
            Place::On(target) => Some(target),
            _ => None,
        }
    }
}

const SHAPES: [Shape; 14] = [
    Shape::Box,
    Shape::Highlight,
    Shape::Ellipse,
    Shape::Circle,
    Shape::Line,
    Shape::Arrow,
    Shape::Stroke,
    Shape::Pen,
    Shape::Marker,
    Shape::Step(1),
    Shape::Label,
    Shape::Text,
    Shape::Card,
    Shape::Answer,
];

impl Shape {
    /// It is there for its words.
    fn needs_words(self) -> bool {
        matches!(self, Shape::Label | Shape::Text | Shape::Card | Shape::Answer)
    }

    fn named(name: &str) -> Option<Shape> {
        SHAPES.into_iter().find(|shape| shape.name() == name)
    }

    fn name(self) -> &'static str {
        match self {
            Shape::Box => "box",
            Shape::Highlight => "highlight",
            Shape::Ellipse => "ellipse",
            Shape::Circle => "circle",
            Shape::Line => "line",
            Shape::Arrow => "arrow",
            Shape::Stroke => "stroke",
            Shape::Pen => "pen",
            Shape::Marker => "marker",
            Shape::Step(_) => "step",
            Shape::Label => "label",
            Shape::Text => "text",
            Shape::Card => "card",
            Shape::Answer => "answer",
        }
    }
}

/// Whether a line with this verb draws.
pub fn draws(verb: &str) -> bool {
    matches!(verb, "erase" | "clear") || Shape::named(verb).is_some()
}

impl Display for Drawing {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.shape.name())?;
        if let Shape::Step(number) = self.shape {
            write!(f, " {number}")?;
        }
        match (&self.place, self.shape) {
            (Place::Anywhere, _) => {}
            (Place::Along(points), Shape::Pen | Shape::Marker) => write!(f, " {}", numbers(&moves(points)))?,
            (place, _) => write!(f, " {place}")?,
        }
        if !self.words.is_empty() {
            write!(f, " {}", quote(&self.words))?;
        }
        if let Some(id) = &self.id {
            write!(f, " @{id}")?;
        }
        if let Some(color) = &self.color {
            write!(f, " color={color}")?;
        }
        if let Some(icon) = &self.icon {
            write!(f, " icon={icon}")?;
        }
        if let Some(width) = self.width {
            write!(f, " width={width}")?;
        }
        if let Some(speed) = self.speed {
            write!(f, " speed={speed}")?;
        }
        if self.straight {
            f.write_str(" straight")?;
        }
        if self.keep {
            f.write_str(" keep")?;
        }
        Ok(())
    }
}

impl Display for Erase {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Erase::Named(id) => write!(f, "@{id}"),
            Erase::In(area) => area.fmt(f),
        }
    }
}

/// The first point, and from each one the way to the next.
fn moves(points: &[Point]) -> Vec<Point> {
    let ways = points
        .windows(2)
        .map(|pair| (pair[1].0 - pair[0].0, pair[1].1 - pair[0].1));
    points.first().copied().into_iter().chain(ways).collect()
}
