//! What drawings are made of besides their lines. Each part says its size,
//! and its places are from its own top left corner.

use freefall_system::{Point, Rect};
use objc2::rc::Retained;
use objc2_quartz_core::CALayer;

use super::beam::beam;
use super::canvas::{Canvas, shade};
use super::glass::Glass;
use super::lines::Lines;
use super::outline::Outline;
use super::place::{laid, rect};
use super::words::{Style, Words};
use crate::colour::Colour;
use crate::dart::{SIDE, mark};
use crate::geometry::{Size, moved};
use crate::layout::{BADGE, Row};
use crate::signs::signs;
use crate::theme::{BLACK, Glow, WHITE};

/// None of its lines of words is longer.
const WIDEST: f64 = 260.0;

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

    fn on_glass(canvas: Canvas, size: Size, round: f64) -> Part {
        let part = Part::new(canvas, size);
        let glass = Glass::new(canvas, canvas.look.plate());
        glass.fit(size, round);
        part.add(&glass.layer);
        part
    }

    fn add(&self, layer: &CALayer) {
        self.layer.addSublayer(layer);
    }
}

/// The dart before all that Freefall writes on the screen, so that nobody
/// takes it for words of the system or of another app.
pub(crate) fn sign(canvas: Canvas, area: Rect, colour: Option<Colour>) -> Retained<CALayer> {
    let mark = laid(
        &mark(),
        Point::default(),
        Point::new(area.x, area.y),
        0.0,
        area.w / SIDE,
    );
    let ends = (Point::new(area.x, area.y), Point::new(area.right(), area.bottom()));
    let lit = canvas.fill(&mark, WHITE);
    beam(canvas, area, &[&lit], &canvas.look.pen(colour), ends, None)
}

/// How words lie on their glass.
struct Lying {
    /// From the edge to what is on it.
    around: Size,
    round: f64,
    /// Before the first line, in the middle of its height.
    sign: f64,
    icon: f64,
}

/// Words in a capsule of glass.
pub(crate) fn tag(canvas: Canvas, text: &str, icon: Option<&str>, colour: Option<Colour>) -> Part {
    let lying = Lying {
        around: Size::new(9.0, 5.0),
        round: 13.0,
        sign: 16.0,
        icon: 14.0,
    };
    signed(canvas, &lines(canvas, text, Style::Label), icon, colour, lying)
}

/// A few words on a card.
pub(crate) fn note(canvas: Canvas, text: &str, icon: Option<&str>, colour: Option<Colour>) -> Part {
    let lying = Lying {
        around: Size::new(12.0, 10.0),
        round: 16.0,
        sign: 17.0,
        icon: 15.0,
    };
    signed(canvas, &lines(canvas, text, Style::Body), icon, colour, lying)
}

fn lines(canvas: Canvas, text: &str, style: Style) -> Lines {
    Lines::new(&signs(text), style, canvas.look.ink(), WIDEST, usize::MAX)
}

fn signed(canvas: Canvas, words: &Lines, icon: Option<&str>, colour: Option<Colour>, lying: Lying) -> Part {
    let Lying { around, round, .. } = lying;
    let mut row = Row::new(around.w, words.pitch);
    let at_sign = moved(row.put(Size::new(lying.sign, lying.sign)), 0.0, around.h);
    row.skip(6.0);
    let picture = icon.and_then(|icon| {
        let area = moved(row.put(Size::new(lying.icon, lying.icon)), 0.0, around.h);
        row.skip(5.0);
        canvas.symbol(icon, canvas.look.pen(colour)[1], 12.0, area)
    });
    let text = Point::new(row.size().w, around.h);
    let all = Size::new(text.x + words.size.w + around.w + 3.0, words.size.h + 2.0 * around.h);
    let part = Part::on_glass(canvas, all, round);
    part.add(&sign(canvas, at_sign, colour));
    if let Some(picture) = picture {
        part.add(&picture);
    }
    part.add(&words.paint(canvas, words.size.at(text.x, text.y)));
    part
}

/// The number of a step.
pub(crate) fn badge(canvas: Canvas, number: u8, colour: Option<Colour>) -> Part {
    let part = Part::new(canvas, Size::new(BADGE, BADGE));
    let area = part.size.at(0.0, 0.0);
    let disc = Outline::new().oval(area);
    let (fill, ink) = canvas.look.fill(colour);
    let ground = canvas.fill(disc.path(), fill[1]);
    shade(&ground, Glow::new(BLACK.faded(0.34), 4.0, 2.0));
    ground.setShadowPath(Some(disc.path()));
    let face = canvas.gradient(area, &fill, (0.1, 0.1), (0.9, 0.9));
    face.setCornerRadius(BADGE / 2.0);
    let rim = Outline::new().oval(area.grown(-0.5));
    let number = Words::new(&number.to_string(), Style::Label, ink);
    part.add(&ground);
    part.add(&face);
    part.add(&canvas.stroke(rim.path(), WHITE.faded(0.6), 1.0));
    part.add(&canvas.line(&number, number.line(BADGE).around(area.center())));
    part
}

/// What takes a drawing away.
pub(crate) fn close(canvas: Canvas, area: Rect) -> Retained<CALayer> {
    let part = Part::on_glass(canvas, Size::new(area.w, area.h), area.h / 2.0);
    let at = |x: f64, y: f64| Point::new(area.w / 2.0 + x, area.h / 2.0 + y);
    let cross = Outline::new().start(at(-3.0, -3.0)).line(at(3.0, 3.0));
    let cross = cross.start(at(3.0, -3.0)).line(at(-3.0, 3.0));
    part.add(&canvas.stroke(cross.path(), canvas.look.ink(), 1.5));
    part.layer.setFrame(rect(area));
    part.layer
}

/// From a card to what it is about.
pub(crate) fn tie(canvas: Canvas, (from, to): (Point, Point), colour: Option<Colour>) -> Retained<CALayer> {
    let ink = canvas.look.pen(colour)[1];
    let line = canvas.stroke(Outline::new().start(from).line(to).path(), ink, 1.5);
    let dot = Outline::new().oval(Size::new(6.0, 6.0).around(to));
    line.addSublayer(&canvas.fill(dot.path(), ink));
    line.into_super()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::choices::TextSize;
    use crate::theme::Look;

    const CANVAS: Canvas = Canvas {
        look: Look {
            is_dark: false,
            is_strong: false,
            is_still: false,
            is_opaque: false,
            text_size: TextSize::Standard,
        },
        scale: 2.0,
        still_at: None,
    };

    #[test]
    fn all_that_is_written_carries_the_sign() {
        let words = |style| Words::new("Save", style, WHITE).line(WIDEST).w;
        let (label, body) = (words(Style::Label), words(Style::Body));
        let round = |icon| tag(CANVAS, "Save", icon, None).size;
        assert_eq!(round(None), Size::new(label + 43.0, 26.0));
        assert_eq!(round(Some("star.fill")).w, label + 62.0);
        assert_eq!(round(Some("no such icon")).w, label + 62.0, "its place stays free");
        let card = note(CANVAS, "Save", None, None).size;
        assert_eq!(card, Size::new(body + 50.0, 41.0));
    }

    #[test]
    fn a_long_label_goes_on_below() {
        let long = "Press this one first, and then the one beside it, until the list is empty";
        let [short, long] = ["Save", long].map(|text| tag(CANVAS, text, None, None).size);
        assert!(long.w < WIDEST + 45.0 && long.h > 1.5 * short.h, "{long:?}");
    }

    #[test]
    fn every_number_fits_on_its_disc() {
        for number in 1..100 {
            let wide = Words::new(&number.to_string(), Style::Label, WHITE).line(WIDEST).w;
            // Its corners are farther from the middle than its sides.
            let corner = (wide / 2.0).hypot(Style::Label.letters().capitals() / 2.0);
            assert!(corner < BADGE / 2.0 - 2.0, "{number}: {wide}");
        }
    }
}
