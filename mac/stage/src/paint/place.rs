//! Places and turns, as Core Animation takes them.

use freefall_system::{Point, Rect};
use objc2_core_foundation::{CGAffineTransform, CGPoint, CGRect, CGSize};

pub(crate) fn point(place: Point) -> CGPoint {
    CGPoint::new(place.x, place.y)
}

pub(crate) fn rect(area: Rect) -> CGRect {
    CGRect::new(CGPoint::new(area.x, area.y), CGSize::new(area.w, area.h))
}

pub(crate) fn grown(by: f64) -> CGAffineTransform {
    posed(0.0, by)
}

/// Clockwise.
pub(crate) fn turned(degrees: f64) -> CGAffineTransform {
    posed(degrees, 1.0)
}

pub(crate) fn posed(degrees: f64, scale: f64) -> CGAffineTransform {
    let (sin, cos) = degrees.to_radians().sin_cos();
    CGAffineTransform {
        a: cos * scale,
        b: sin * scale,
        c: -sin * scale,
        d: cos * scale,
        tx: 0.0,
        ty: 0.0,
    }
}
