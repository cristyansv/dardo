//! What a key, a piece of code or the name of a file lies on in a text: a
//! small cap of glass.

use freefall_system::Rect;
use objc2_app_kit::NSBezierPath;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};

use super::words::colour;
use crate::theme::{BLACK, WHITE};

/// How high it is, and how far it goes beyond its letters at each side.
pub const HIGH: f64 = 18.0;
pub const SIDE: f64 = 5.0;
const ROUND: f64 = 5.0;

/// Where one paints with AppKit, there. `is_strong`: Increase Contrast.
pub fn draw(area: CGRect, is_dark: bool, is_strong: bool) {
    let (face, edge) = match is_dark {
        true => (WHITE.faded(0.12), WHITE.faded(if is_strong { 0.6 } else { 0.12 })),
        false => (WHITE.faded(0.62), BLACK.faded(if is_strong { 0.6 } else { 0.13 })),
    };
    let shape = |inset: f64| {
        let CGRect { origin, size } = area;
        let inner = CGRect::new(
            CGPoint::new(origin.x + inset, origin.y + inset),
            CGSize::new(size.width - 2.0 * inset, size.height - 2.0 * inset),
        );
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(inner, ROUND - inset, ROUND - inset)
    };
    colour(face).setFill();
    shape(0.0).fill();
    colour(edge).setStroke();
    shape(0.5).stroke();
}

/// Around letters that are there, which have the room of their right side
/// already.
pub(crate) fn around(letters: Rect) -> Rect {
    let top = letters.center().y - HIGH / 2.0;
    Rect::new(letters.x - SIDE, top, letters.w + SIDE, HIGH)
}
