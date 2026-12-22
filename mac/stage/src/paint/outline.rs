//! Outlines, as Core Graphics takes them.

use std::f64::consts::FRAC_PI_2;
use std::ptr::null;

use freefall_system::{Point, Rect};
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::{CGLineCap, CGLineJoin, CGMutablePath, CGPath};

use super::place::{point, rect};
use crate::curve::{bend, smooth};
use crate::layout::{Balloon, ROUND, TAIL_BASE};
use crate::shape::Shape;

/// A line without a width, in pieces. Each piece goes on from the last one.
pub(crate) struct Outline(CFRetained<CGMutablePath>);

// SAFETY of all here: the null pointer is a transform that is not wanted, and
// the path is this outline's own.
impl Outline {
    pub fn new() -> Outline {
        Outline(CGMutablePath::new())
    }

    pub fn path(&self) -> &CGPath {
        &self.0
    }

    pub fn start(self, at: Point) -> Outline {
        // SAFETY: as above.
        unsafe { CGMutablePath::move_to_point(Some(&self.0), null(), at.x, at.y) };
        self
    }

    pub fn line(self, to: Point) -> Outline {
        // SAFETY: as above.
        unsafe { CGMutablePath::add_line_to_point(Some(&self.0), null(), to.x, to.y) };
        self
    }

    pub fn bend(self, by: Point, to: Point) -> Outline {
        // SAFETY: as above.
        unsafe { CGMutablePath::add_quad_curve_to_point(Some(&self.0), null(), by.x, by.y, to.x, to.y) };
        self
    }

    pub fn curve(self, [by, then, to]: [Point; 3]) -> Outline {
        // SAFETY: as above.
        unsafe {
            CGMutablePath::add_curve_to_point(Some(&self.0), null(), by.x, by.y, then.x, then.y, to.x, to.y);
        }
        self
    }

    /// Clockwise as seen on the screen. The angles are in radians, from the
    /// right.
    pub fn arc(self, middle: Point, radius: f64, from: f64, turn: f64) -> Outline {
        // SAFETY: as above.
        unsafe { CGMutablePath::add_relative_arc(Some(&self.0), null(), middle.x, middle.y, radius, from, turn) };
        self
    }

    pub fn close(self) -> Outline {
        CGMutablePath::close_subpath(Some(&self.0));
        self
    }

    pub fn oval(self, area: Rect) -> Outline {
        // SAFETY: as above.
        unsafe { CGMutablePath::add_ellipse_in_rect(Some(&self.0), null(), rect(area)) };
        self
    }

    pub fn rounded(self, area: Rect, radius: f64) -> Outline {
        // Core Graphics stops the program for corners larger than their area.
        let radius = radius.min(area.w / 2.0).min(area.h / 2.0).max(0.0);
        // SAFETY: as above.
        unsafe { CGMutablePath::add_rounded_rect(Some(&self.0), null(), rect(area), radius, radius) };
        self
    }

    /// Of what the agent draws. `None`: it is only words.
    pub fn of(shape: &Shape) -> Option<Outline> {
        let new = Outline::new();
        Some(match shape {
            Shape::Box(area) => new.rounded(*area, (area.w.min(area.h) / 3.0).min(8.0)),
            Shape::Oval(area) => new.by_hand(*area),
            Shape::Line(from, to)
            | Shape::Arrow {
                from,
                to,
                straight: true,
            } => new.start(*from).line(*to),
            Shape::Arrow { from, to, .. } => new.start(*from).bend(turning_point(*from, *to), *to),
            Shape::Ink(_, points) => {
                let start = new.start(*points.first()?);
                smooth(points).into_iter().fold(start, Outline::curve)
            }
            Shape::Step(..) | Shape::Label(_) | Shape::Text(_) | Shape::Note(_) | Shape::Answer(_) => return None,
        })
    }

    /// An oval as a hand draws it: from the top and around.
    fn by_hand(self, area: Rect) -> Outline {
        // How far a curve reaches to look like a quarter of a circle.
        const REACH: f64 = 0.5523;
        let middle = area.center();
        let place = |(x, y): (f64, f64)| middle.moved(x * area.w / 2.0, y * area.h / 2.0);
        let quarters = [
            [(REACH, -1.0), (1.0, -REACH), (1.0, 0.0)],
            [(1.0, REACH), (REACH, 1.0), (0.0, 1.0)],
            [(-REACH, 1.0), (-1.0, REACH), (-1.0, 0.0)],
            [(-1.0, -REACH), (-REACH, -1.0), (0.0, -1.0)],
        ];
        let start = self.start(place((0.0, -1.0)));
        quarters
            .into_iter()
            .fold(start, |line, quarter| line.curve(quarter.map(place)))
            .close()
    }

    /// The whole circle, from the top and around.
    pub fn circle(self, middle: Point, radius: f64) -> Outline {
        self.arc(middle, radius, -FRAC_PI_2, 4.0 * FRAC_PI_2)
    }

    /// Of a bubble, with a tail that ends at who speaks.
    pub fn balloon(self, Balloon { area, tail }: Balloon) -> Outline {
        let (left, top, right, bottom) = (area.x, area.y, area.right(), area.bottom());
        let radius = ROUND.min(area.h / 2.0);
        let corner = |line: Outline, x: f64, y: f64, quarter: f64| {
            line.arc(Point::new(x, y), radius, quarter * FRAC_PI_2, FRAC_PI_2)
        };
        // Down on the right side and up on the left one, as the outline goes.
        let side = |line: Outline, x: f64, out: f64| {
            if (tail.x - x) * out <= 0.0 {
                return line;
            }
            let at = |by: f64| Point::new(x, tail.y + by * out);
            let half = TAIL_BASE / 2.0;
            let line = line.line(at(-half)).bend(at(-1.0).moved(2.0 * out, 0.0), tail);
            line.bend(at(1.0).moved(2.0 * out, 0.0), at(half))
        };
        let line = self.start(Point::new(left + radius, top));
        let line = side(corner(line, right - radius, top + radius, -1.0), right, 1.0);
        let line = corner(
            corner(line, right - radius, bottom - radius, 0.0),
            left + radius,
            bottom - radius,
            1.0,
        );
        corner(side(line, left, -1.0), left + radius, top + radius, 2.0).close()
    }

    /// All that a line of that width along this one covers.
    pub fn band(&self, width: f64) -> Option<CFRetained<CGPath>> {
        // SAFETY: as above.
        unsafe {
            CGPath::new_copy_by_stroking_path(Some(&self.0), null(), width, CGLineCap::Round, CGLineJoin::Round, 4.0)
        }
    }
}

/// Where the line of an arrow bends.
pub(crate) fn turning_point(from: Point, to: Point) -> Point {
    bend(from, to, 0.2, 80.0)
}

pub(crate) fn holds(area: &CGPath, place: Point) -> bool {
    // SAFETY: the null pointer is a transform that is not wanted.
    unsafe { CGPath::contains_point(Some(area), null(), point(place), false) }
}
