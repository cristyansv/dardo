//! Where the user points, in the pixels of a frame.

use freefall_kernel::Frame;
use freefall_lines::Point;
use freefall_protocol::brain;

/// The pixel of `frame` at a point of the screens. `None`: the frame does
/// not show that point, or the app did not say what it shows.
pub fn pixel_at(point: &brain::Point, frame: &Frame) -> Option<Point> {
    let [left, top, width, height] = frame.details().as_ref()?.region?;
    let pixel = |at: f64, start: f64, length: f64, size: u32| {
        let along = at - start;
        (0.0..length)
            .contains(&along)
            .then(|| (along * f64::from(size) / length) as i64)
    };
    Some((
        pixel(point.x, left, width, frame.width)?,
        pixel(point.y, top, height, frame.height)?,
    ))
}
