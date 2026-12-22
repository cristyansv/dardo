//! What drawings are made of besides their lines. Each part says its size,
//! and its places are from its own top left corner.

use freefall_system::{Point, Rect};
use objc2::rc::Retained;
use objc2_foundation::{NSArray, NSNumber};
use objc2_quartz_core::CALayer;

use super::canvas::{Canvas, shade};
use super::outline::Outline;
use super::place::rect;
use super::words::{Style, Words};
use crate::colour::Colour;
use crate::geometry::Size;
use crate::layout::{BADGE, Row};
use crate::theme::{BLACK, Glow, WHITE};

pub(crate) struct Part {
    pub layer: Retained<CALayer>,
    pub size: Size,
}

impl Part {
    fn new(canvas: Canvas, size: Size) -> Part {
        let layer = canvas.group();
        layer.setFrame(rect(size.at(0.0, 0.0)));
        Part { layer, size }
    }

    fn add(&self, layer: &CALayer) {
        self.layer.addSublayer(layer);
    }
}

const BRAND: Size = Size::new(14.0, 14.0);
const ICON: Size = Size::new(14.0, 14.0);

/// Before all that Freefall writes on the screen, so that nobody takes it for
/// words of the system or of another app.
fn brand(canvas: Canvas, area: Rect, disc: Colour, ink: Colour) -> Retained<CALayer> {
    let at = |x: f64, y: f64| area.center().moved(x, y);
    let layer = canvas.fill(Outline::new().oval(area).path(), disc);
    let letter = Outline::new()
        .start(at(2.2, -2.9))
        .line(at(-1.7, -2.9))
        .line(at(-1.7, 3.0));
    let letter = letter.start(at(-1.7, 0.1)).line(at(1.6, 0.1));
    layer.addSublayer(&canvas.stroke(letter.path(), ink, 1.9));
    layer.into_super()
}

/// Words in a pill of that colour.
pub(crate) fn tag(canvas: Canvas, text: &str, icon: Option<&str>, colour: Colour) -> Part {
    let ink = colour.ink();
    let words = Words::new(text, Style::Label, ink);
    let size = words.size(280.0);
    let mut row = Row::new(8.0, size.h + 8.0);
    let mark = row.put(BRAND);
    row.skip(6.0);
    let picture = icon.map(|icon| (icon, row.put(ICON)));
    if picture.is_some() {
        row.skip(4.0);
    }
    let text = row.put(size);
    row.skip(10.0);

    let part = Part::new(canvas, row.size());
    let area = part.size.at(0.0, 0.0);
    let outline = Outline::new().rounded(area, (area.h / 2.0).min(12.0));
    let back = canvas.fill(outline.path(), colour);
    shade(&back, Glow::new(BLACK.faded(0.25), 4.0, 2.0));
    back.setShadowPath(Some(outline.path()));
    part.add(&back);
    part.add(&canvas.stroke(outline.path(), WHITE.faded(0.85), 1.0));
    part.add(&brand(canvas, mark, ink, colour));
    if let Some(symbol) = picture.and_then(|(icon, area)| canvas.symbol(icon, ink, 11.0, area)) {
        part.add(&symbol);
    }
    part.add(&canvas.words(&words, text));
    part
}

/// Words alone, in that colour.
pub(crate) fn text(canvas: Canvas, text: &str, colour: Colour) -> Part {
    let words = Words::strong(text, colour);
    let size = words.size(1000.0);
    let mut row = Row::new(0.0, size.h);
    let mark = row.put(BRAND);
    row.skip(4.0);
    let area = row.put(size);
    let part = Part::new(canvas, row.size());
    part.add(&brand(canvas, mark, colour, colour.ink()));
    let words = canvas.words(&words, area);
    shade(&words, Glow::new(BLACK.faded(0.55), 2.0, 0.0));
    part.add(&words);
    part
}

/// The number of a step.
pub(crate) fn badge(canvas: Canvas, number: u8, colour: Colour) -> Part {
    let part = Part::new(canvas, Size::new(BADGE, BADGE));
    let area = part.size.at(0.0, 0.0);
    let disc = Outline::new().oval(area);
    let back = canvas.fill(disc.path(), colour);
    shade(&back, Glow::new(BLACK.faded(0.30), 4.0, 2.0));
    back.setShadowPath(Some(disc.path()));
    part.add(&back);
    part.add(&canvas.stroke(disc.path(), WHITE, 2.0));
    let number = Words::new(&number.to_string(), Style::Label, colour.ink());
    part.add(&canvas.line(&number, number.line(BADGE).around(area.center())));
    part
}

/// A few words on a card.
pub(crate) fn note(canvas: Canvas, text: &str, icon: Option<&str>, colour: Colour) -> Part {
    const SIDE: f64 = 14.0;
    const EDGE: f64 = 11.0;
    const HEADER: f64 = 16.0;
    let look = canvas.look;
    let words = Words::new(text, Style::Body, look.ink());
    let size = words.size(232.0);
    let name = Words::new("Freefall", Style::Label, look.pale_ink());
    let mut row = Row::new(SIDE, HEADER);
    let picture = row.put(ICON);
    row.skip(5.0);
    let title = row.put(name.line(100.0));
    let width = (size.w + SIDE).max(row.size().w) + SIDE;

    let part = Part::new(canvas, Size::new(width, EDGE + HEADER + 4.0 + size.h + EDGE));
    let area = part.size.at(0.0, 0.0);
    part.add(&canvas.surface(&Outline::new().rounded(area, 10.0)));
    let bar = Outline::new().rounded(Rect::new(4.0, 8.0, 3.0, area.h - 16.0), 1.5);
    part.add(&canvas.fill(bar.path(), colour));
    let header = Part::new(canvas, row.size());
    header.layer.setFrame(rect(header.size.at(0.0, EDGE)));
    if let Some(icon) = canvas.icon(icon, colour, 11.0, picture) {
        header.add(&icon);
    }
    header.add(&canvas.line(&name, title));
    part.add(&header.layer);
    part.add(&canvas.words(&words, size.at(SIDE, EDGE + HEADER + 4.0)));
    part
}

/// What takes a drawing away.
pub(crate) fn close(canvas: Canvas, area: Rect) -> Retained<CALayer> {
    let look = canvas.look;
    let disc = Outline::new().oval(area);
    let layer = canvas.fill(disc.path(), look.surface().faded(0.95));
    shade(&layer, Glow::new(BLACK.faded(0.30), 3.0, 1.0));
    layer.setShadowPath(Some(disc.path()));
    layer.addSublayer(&canvas.stroke(disc.path(), look.ink().faded(0.15), 0.5));
    let at = |x: f64, y: f64| area.center().moved(x, y);
    let cross = Outline::new().start(at(-3.5, -3.5)).line(at(3.5, 3.5));
    let cross = cross.start(at(3.5, -3.5)).line(at(-3.5, 3.5));
    layer.addSublayer(&canvas.stroke(cross.path(), look.ink().faded(0.8), 1.6));
    layer.into_super()
}

/// From a card to what it is about.
pub(crate) fn tie(canvas: Canvas, (from, to): (Point, Point), colour: Colour) -> Retained<CALayer> {
    let line = canvas.stroke(Outline::new().start(from).line(to).path(), colour.faded(0.8), 1.5);
    line.setLineDashPattern(Some(&NSArray::from_retained_slice(&[4, 4].map(NSNumber::new_i32))));
    let dot = Outline::new().oval(Size::new(6.0, 6.0).around(to));
    line.addSublayer(&canvas.fill(dot.path(), colour.faded(0.8)));
    line.into_super()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Look;

    const CANVAS: Canvas = Canvas {
        look: Look {
            is_dark: false,
            is_strong: false,
            is_still: false,
            is_opaque: false,
        },
        scale: 2.0,
        still_at: None,
    };

    #[test]
    fn all_that_is_written_carries_the_mark() {
        let orange = CANVAS.look.accent();
        let words = Words::new("Save", Style::Label, orange).size(280.0);
        assert_eq!(tag(CANVAS, "Save", None, orange).size.w, words.w + 38.0);
        assert_eq!(tag(CANVAS, "Save", Some("star.fill"), orange).size.w, words.w + 56.0);
        let words = Words::strong("Save", orange).size(280.0);
        assert_eq!(text(CANVAS, "Save", orange).size.w, words.w + 18.0);
        let words = Words::new("Save", Style::Body, orange).size(280.0);
        assert_eq!(
            note(CANVAS, "Save", None, orange).size.h,
            words.h + 42.0,
            "its first line is who says it"
        );
    }

    #[test]
    fn a_long_label_goes_on_below() {
        let orange = CANVAS.look.accent();
        let long = "Press this one first, and then the one beside it, until the list is empty";
        let (short, long) = (
            tag(CANVAS, "Save", None, orange).size,
            tag(CANVAS, long, None, orange).size,
        );
        assert!(long.w < 280.0 + 40.0 && long.h > 1.5 * short.h, "{long:?}");
    }
}
