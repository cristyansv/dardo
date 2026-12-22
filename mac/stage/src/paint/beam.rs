//! What shines: shapes filled with the light, and the glow around them.

use freefall_system::{Point, Rect};
use objc2::rc::Retained;
use objc2_quartz_core::CALayer;

use super::canvas::{Canvas, cover, cut, shade};
use crate::colour::Colour;
use crate::theme::Glow;

/// `lit`: the shapes, at their places on the display, none of them outside of
/// `area`. Their colours go from one place to another.
pub(crate) fn beam(
    canvas: Canvas,
    area: Rect,
    lit: &[&CALayer],
    colours: &[Colour],
    (from, to): (Point, Point),
    glow: Option<Glow>,
) -> Retained<CALayer> {
    let share = |place: Point| ((place.x - area.x) / area.w, (place.y - area.y) / area.h);
    let light = canvas.gradient(area, colours, share(from), share(to));
    let shape = canvas.group();
    cover(&shape, area);
    for part in lit {
        shape.addSublayer(part);
    }
    cut(&light, &shape);
    let layer = canvas.group();
    if let Some(glow) = glow {
        shade(&layer, glow);
    }
    layer.addSublayer(&light);
    layer
}
