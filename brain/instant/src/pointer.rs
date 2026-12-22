//! Where the user points, in the pixels of a frame.

use freefall_kernel::Frame;
use freefall_lines::mapping::Mapping;
use freefall_protocol::brain::{Display, Point};

/// The pixel of `frame` at a point of the screens, or `None` when the frame
/// does not show that point. `displays`: as the app described them.
pub fn pixel_at(point: &Point, frame: &Frame, displays: &[Display]) -> Option<(i64, i64)> {
    let details = frame.details();
    let details = details.as_ref()?;
    let [origin_x, origin_y, width_pt, height_pt] = match details.region {
        Some(region) => region,
        None => {
            let display = displays.iter().find(|display| Some(display.id) == details.display)?;
            [
                display.origin[0],
                display.origin[1],
                display.width_pt,
                display.height_pt,
            ]
        }
    };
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
