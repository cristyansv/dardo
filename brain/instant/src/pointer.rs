//! Where the user points, in the pixels of a frame.

use freefall_kernel::Frame;
use freefall_lines::mapping::Mapping;
use freefall_protocol::brain::Point;

/// The pixel of `frame` at a point of the screens, or `None` when the frame
/// does not show that point, or the app did not say what it shows.
pub fn pixel_at(point: &Point, frame: &Frame) -> Option<(i64, i64)> {
    let [origin_x, origin_y, width_pt, height_pt] = frame.details().as_ref()?.region?;
    let mapping = Mapping {
        shot_w: frame.width.into(),
        shot_h: frame.height.into(),
        origin_x,
        origin_y,
        width_pt,
        height_pt,
        display_id: 0,
    };
    mapping.to_shot(point.x, point.y)
}
