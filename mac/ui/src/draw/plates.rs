//! The plates that rows lie on, and the lines between those.

use objc2_foundation::NSRect;

use super::look::{EDGE, INK, LINE, PLATE, RIM};
use super::shapes::{area, fill, plate, rim, within};

const ROUND: f64 = 16.0;

/// `is_strong`: Increase Contrast.
pub fn draw_plate(whole: NSRect, is_strong: bool) {
    let shape = |area: NSRect| plate(area, ROUND);
    fill(&shape(whole), PLATE);
    if is_strong {
        return rim(whole, shape, &[INK, INK], 0.0, 1.0);
    }
    rim(within(whole, -0.5), shape, &[EDGE, EDGE], 0.0, 0.5);
    rim(whole, shape, &RIM, 90.0, 0.5);
}

/// `at`: how far down it is.
pub fn draw_line(from: f64, to: f64, at: f64, is_strong: bool) {
    let line = area(from, at - 0.25, to - from, 0.5);
    let shade = if is_strong { INK } else { LINE };
    fill(&objc2_app_kit::NSBezierPath::bezierPathWithRect(line), shade);
}
