//! A line of light: how long something took.

use objc2_foundation::NSRect;

use super::look::{PALE, lit};
use super::shapes::{area, blend_over, capsule, fill};

const THICK: f64 = 4.0;
/// Between two parts of it.
const GAP: f64 = 2.0;

/// The agent itself, and then the user it waited for.
pub fn draw_time(whole: NSRect, [its_own, waited]: [f64; 2]) {
    let line = area(whole.origin.x, whole.mid().y - THICK / 2.0, whole.size.width, THICK);
    let end = shine(line, its_own);
    if waited > 0.0 {
        let left = end + GAP;
        let width = (waited * line.size.width - GAP).max(THICK).min(line.max().x - left);
        fill(&capsule(area(left, line.origin.y, width, THICK)), PALE.faded(0.4));
    }
}

/// The colours are those of the whole line: one that is short has only the
/// first of them. Gives back where it ends.
fn shine(line: NSRect, share: f64) -> f64 {
    let width = (share.clamp(0.0, 1.0) * line.size.width).max(THICK);
    let part = area(line.origin.x, line.origin.y, width, THICK);
    blend_over(&capsule(part), line, &lit(), 0.0);
    part.max().x
}
