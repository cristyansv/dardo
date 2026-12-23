//! The dart, in its light.

use freefall_stage::dart;
use objc2::rc::Retained;
use objc2_app_kit::{NSAffineTransformNSAppKitAdditions, NSBezierPath};
use objc2_foundation::{NSAffineTransform, NSRect};

use super::look::{self, KNOB, Shade};
use super::shapes::{self, blend, fill, glowing};
use crate::page::Light;

/// From the tip to the tail.
const DOWN: f64 = 45.0;

/// In the middle of an area, so large.
pub fn draw(area: NSRect, side: f64, light: Light) {
    let place = square(area, side);
    let [dart, needle] = [dart::dart(), dart::needle()].map(|path| NSBezierPath::bezierPathWithCGPath(&path));
    lit(
        &placed(&dart, place, dart::SIDE),
        &placed(&needle, place, dart::SIDE),
        light,
        0.3 * side,
    );
}

/// `glow`: how far its light reaches.
fn lit(dart: &NSBezierPath, needle: &NSBezierPath, light: Light, glow: f64) {
    let colours = look::light(light);
    let share = match light {
        Light::Usual | Light::Waits | Light::Offline => 0.45,
        Light::Bright => 0.9,
        Light::Off => 0.0,
    };
    if glow > 0.0 && share > 0.0 {
        glowing(colours[2].faded(share), glow, 0.0, || fill(dart, colours[2]));
    }
    blend(dart, &colours, DOWN);
    let ray: [Shade; 5] = [KNOB, KNOB, KNOB, colours[1], colours[3].faded(0.3)];
    blend(needle, &ray, DOWN);
}

fn square(area: NSRect, side: f64) -> NSRect {
    let middle = area.mid();
    shapes::area(middle.x - side / 2.0, middle.y - side / 2.0, side, side)
}

/// `high`: how high the room is that the path was drawn in.
fn placed(path: &NSBezierPath, area: NSRect, high: f64) -> Retained<NSBezierPath> {
    let place = NSAffineTransform::transform();
    place.translateXBy_yBy(area.origin.x, area.origin.y);
    place.scaleBy(area.size.height / high);
    place.transformBezierPath(path)
}
