//! Where the pixels are of what one paints on with AppKit.

use objc2_app_kit::NSGraphicsContext;
use objc2_core_foundation::CGAffineTransform;
use objc2_core_graphics::CGContext;

/// From a place there to one that is counted in pixels.
pub(super) struct Pixels(CGAffineTransform);

impl Pixels {
    /// Nobody paints: a point is a pixel.
    pub const POINTS: Pixels = Pixels(CGAffineTransform {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: 0.0,
        ty: 0.0,
    });

    pub fn here() -> Pixels {
        NSGraphicsContext::currentContext().map_or(Pixels::POINTS, |here| {
            Pixels(CGContext::user_space_to_device_space_transform(Some(&here.CGContext())))
        })
    }

    /// The nearest one there is: what begins between two of them is not sharp.
    pub fn across(&self, place: f64) -> f64 {
        nearest(place, self.0.a, self.0.tx)
    }

    pub fn down(&self, place: f64) -> f64 {
        nearest(place, self.0.d, self.0.ty)
    }
}

fn nearest(place: f64, scale: f64, from: f64) -> f64 {
    if scale == 0.0 {
        return place;
    }
    ((place * scale + from).round() - from) / scale
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_moves_to_the_nearest_pixel() {
        assert_eq!(nearest(3.3, 1.0, 0.0), 3.0);
        assert_eq!(nearest(3.3, 2.0, 0.0), 3.5);
        assert_eq!(nearest(3.3, -2.0, 120.0), 3.5, "it counts from the bottom");
        assert_eq!(nearest(3.3, 1.0, 0.5), 3.5, "all of it is moved by a half");
        assert_eq!(nearest(3.3, 0.0, 0.0), 3.3, "nobody paints");
    }
}
