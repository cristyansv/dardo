//! The logo, for picture files.

use freefall_system::Rect;
use objc2::rc::Retained;
use objc2_core_graphics::CGPath;
use objc2_quartz_core::CALayer;

use super::canvas::{Canvas, cut};
use super::place::rect;
use crate::brand::{DEEP, LIGHT};
use crate::colour::Colour;
use crate::geometry::Size;
use crate::logo::{HIGH, WIDE, logo as outlines};
use crate::theme::WHITE;

pub(crate) fn logo(canvas: Canvas) -> Retained<CALayer> {
    let size = Size::new(WIDE, HIGH);
    let sheet = || {
        let sheet = canvas.group();
        sheet.setFrame(rect(size.at(0.0, 0.0)));
        sheet
    };
    // A picture counts from its bottom.
    let (whole, logo) = (sheet(), sheet());
    logo.setGeometryFlipped(true);
    whole.addSublayer(&logo);

    let [dart, needle, name] = outlines();
    let area = CGPath::path_bounding_box(Some(&dart));
    let area = Rect::new(area.origin.x, area.origin.y, area.size.width, area.size.height).grown(1.0);
    let light = if canvas.look.is_dark { LIGHT } else { DEEP };
    let light = canvas.gradient(area, &light.map(Colour::hex), (0.0, 0.0), (0.85, 0.85));
    let within = canvas.group();
    within.setFrame(rect(size.at(0.0, 0.0)));
    within.addSublayer(&light);
    cut(&within, &canvas.fill(&dart, WHITE));
    logo.addSublayer(&within);
    logo.addSublayer(&canvas.fill(&needle, WHITE));
    logo.addSublayer(&canvas.fill(&name, canvas.look.ink()));
    whole
}
