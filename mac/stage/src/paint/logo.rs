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
use crate::logo::{Logo, logo as outlines};
use crate::theme::WHITE;

/// How large its letters are, in the points of the picture.
const LETTERS: f64 = 200.0;

pub(crate) fn logo(canvas: Canvas) -> Retained<CALayer> {
    let Logo {
        dart,
        needle,
        name,
        wide,
        high,
    } = outlines(LETTERS);
    let size = Size::new(wide.ceil(), high.ceil());
    let sheet = || {
        let sheet = canvas.group();
        sheet.setFrame(rect(size.at(0.0, 0.0)));
        sheet
    };
    // A picture counts from its bottom.
    let (whole, logo) = (sheet(), sheet());
    logo.setGeometryFlipped(true);
    whole.addSublayer(&logo);

    let area = CGPath::path_bounding_box(Some(&dart));
    let area = Rect::new(area.origin.x, area.origin.y, area.size.width, area.size.height).grown(1.0);
    let light = if canvas.look.is_dark { LIGHT } else { DEEP };
    let light = canvas.gradient(area, &light.map(Colour::hex), (0.0, 0.0), (0.85, 0.85));
    let within = sheet();
    within.addSublayer(&light);
    cut(&within, &canvas.fill(&dart, WHITE));
    logo.addSublayer(&within);
    logo.addSublayer(&canvas.fill(&needle, WHITE));
    logo.addSublayer(&canvas.fill(&name, canvas.look.ink()));
    whole
}
