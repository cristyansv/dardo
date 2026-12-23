//! What the agent draws, with its place on the screens.

use freefall_system::{Point, Rect};

use crate::geometry::{around, moved};

/// Around a point that something is written at.
const ROOM: f64 = 13.0;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Shape {
    /// Around something. A highlight is the same.
    Box(Rect),
    Oval(Rect),
    Line(Point, Point),
    Arrow {
        from: Point,
        to: Point,
        straight: bool,
    },
    /// What a hand draws, at its pace.
    Ink(Tool, Vec<Point>),
    Step(u8, Point),
    /// Words in a pill, their top centre there.
    Label(Point),
    /// Words alone, their left end there.
    Text(Point),
    /// Beside what it is about.
    Note(Rect),
    /// Beside what it is about, if that is on the screen.
    Answer(Option<Rect>),
    /// What the user asked for did not work. It is on the card of an answer, and
    /// stays until they close it.
    Failure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tool {
    /// Through the points the agent gives, not drawn by the companion.
    Stroke,
    Pen,
    Marker,
}

impl Shape {
    /// What it covers for sure: how large its words are only the painter
    /// knows. `None`: a free answer covers nothing in particular.
    pub fn bounds(&self) -> Option<Rect> {
        match self {
            Shape::Box(area) | Shape::Oval(area) => Some(*area),
            Shape::Line(from, to) | Shape::Arrow { from, to, .. } => around(&[*from, *to]),
            Shape::Ink(_, points) => around(points),
            Shape::Step(_, at) | Shape::Label(at) | Shape::Text(at) => Some(Rect::at(*at).grown(ROOM)),
            Shape::Note(area) | Shape::Answer(Some(area)) if area.surface() == 0.0 => Some(area.grown(ROOM)),
            Shape::Note(area) => Some(*area),
            Shape::Answer(area) => *area,
            Shape::Failure => None,
        }
    }

    pub fn moved(&self, dx: f64, dy: f64) -> Shape {
        let point = |place: &Point| place.moved(dx, dy);
        let area = |area: &Rect| moved(*area, dx, dy);
        match self {
            Shape::Box(place) => Shape::Box(area(place)),
            Shape::Oval(place) => Shape::Oval(area(place)),
            Shape::Line(from, to) => Shape::Line(point(from), point(to)),
            Shape::Arrow { from, to, straight } => Shape::Arrow {
                from: point(from),
                to: point(to),
                straight: *straight,
            },
            Shape::Ink(tool, points) => Shape::Ink(*tool, points.iter().map(point).collect()),
            Shape::Step(number, at) => Shape::Step(*number, point(at)),
            Shape::Label(at) => Shape::Label(point(at)),
            Shape::Text(at) => Shape::Text(point(at)),
            Shape::Note(place) => Shape::Note(area(place)),
            Shape::Answer(place) => Shape::Answer(place.as_ref().map(area)),
            Shape::Failure => Shape::Failure,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Point = Point::new(10.0, 40.0);
    const B: Point = Point::new(50.0, 20.0);

    #[test]
    fn every_shape_moves_whole() {
        let area = Rect::new(10.0, 20.0, 40.0, 20.0);
        let arrow = Shape::Arrow {
            from: A,
            to: B,
            straight: true,
        };
        for shape in [
            Shape::Box(area),
            Shape::Oval(area),
            Shape::Line(A, B),
            arrow,
            Shape::Ink(Tool::Pen, vec![A, Point::new(30.0, 30.0), B]),
            Shape::Note(area),
            Shape::Answer(Some(area)),
        ] {
            assert_eq!(shape.bounds(), Some(area), "{shape:?}");
            let moved = shape.moved(5.0, -2.0);
            assert_eq!(moved.bounds(), Some(Rect::new(15.0, 18.0, 40.0, 20.0)), "{shape:?}");
            assert_eq!(moved.moved(-5.0, 2.0), shape);
        }
        for shape in [
            Shape::Step(2, A),
            Shape::Label(A),
            Shape::Text(A),
            Shape::Note(Rect::at(A)),
        ] {
            let around = Rect::at(A).grown(13.0);
            assert_eq!(
                shape.bounds(),
                Some(around),
                "a point has some room around it: {shape:?}"
            );
            assert_eq!(shape.moved(1.0, 1.0).bounds(), Some(moved(around, 1.0, 1.0)));
        }
        for shape in [Shape::Answer(None), Shape::Failure] {
            assert_eq!((shape.moved(1.0, 1.0).bounds(), shape.moved(1.0, 1.0)), (None, shape));
        }
    }
}
