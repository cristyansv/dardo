//! What Freefall looks like wherever it shows: here, in its windows and in
//! the menu bar.

use freefall_system::Point;
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::CGPath;

use crate::paint::Outline;

/// A colour in light and in dark, as 0xRRGGBB.
pub type Pair = [u32; 2];

pub const ORANGE: Pair = [0xFF6233, 0xFF7246];
pub const SKY: Pair = [0x5E9BFF, 0x7EAFFF];
/// It waits.
pub const AMBER: Pair = [0xF2A600, 0xFFBB2E];
/// All is well.
pub const GREEN: Pair = [0x1FA971, 0x38C98B];
/// The drop's, from its tip to its far side.
pub const DROP: [Pair; 3] = [[0xFF8F61, 0xFF9C73], ORANGE, [0xE34A1C, 0xF0582B]];

/// The square that the drop is drawn in, from its top left.
pub const SIDE: f64 = 28.0;
pub(crate) const TIP: Point = Point::new(3.0, 3.0);
/// Of its round part.
pub(crate) const MIDDLE: Point = Point::new(16.0, 16.0);

pub fn drop() -> CFRetained<CGPath> {
    // Where the lines from the tip touch the circle.
    let (from, to) = (Point::new(18.43, 7.34), Point::new(7.34, 18.43));
    let angle = |place: Point| (place.y - MIDDLE.y).atan2(place.x - MIDDLE.x);
    let line = Outline::new().start(TIP).line(from);
    let drop = line.arc(MIDDLE, 9.0, angle(from), angle(to) - angle(from)).close();
    CGPath::new_copy(Some(drop.path())).expect("a path can be copied")
}
