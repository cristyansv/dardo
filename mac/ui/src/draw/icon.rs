//! The dart in the menu bar. It has the colour that macOS gives to all that is
//! there, and says how things are by its shape.

use block2::RcBlock;
use freefall_stage::dart;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAffineTransformNSAppKitAdditions, NSBezierPath, NSColor, NSGraphicsContext, NSImage, NSLineCapStyle,
    NSLineJoinStyle,
};
use objc2_foundation::{NSAffineTransform, NSPoint, NSRect, NSSize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    /// It is hollow.
    Ready,
    /// It is filled, as whenever something goes on.
    Hears,
    /// It flies: one sees its way behind it.
    Works,
    /// A dot: the user has to look.
    Waits,
    /// It is hollow, and faint.
    Off,
}

/// As large as the others there.
const SIDE: f64 = 18.0;
/// Around the square of the dart.
const EDGE: f64 = 1.0;
const OUTLINE: f64 = 1.3;
/// Where its way begins and ends, as far down as to the right.
const WAY: [f64; 2] = [12.3, 16.1];
const WAY_WIDTH: f64 = 1.5;
/// In the corner that the dart leaves free: its middle, and its radius.
const DOT: (NSPoint, f64) = (NSPoint::new(14.7, 3.3), 2.3);
const FAINT: f64 = 0.4;

pub fn icon(sign: Sign) -> Retained<NSImage> {
    let draw = RcBlock::new(move |_: NSRect| {
        let share = if sign == Sign::Off { FAINT } else { 1.0 };
        NSColor::blackColor().colorWithAlphaComponent(share).set();
        match sign {
            Sign::Ready | Sign::Off => outline(&body()),
            Sign::Hears => body().fill(),
            Sign::Works => {
                body().fill();
                way().stroke();
            }
            Sign::Waits => {
                body().fill();
                dot().fill();
            }
        }
        true.into()
    });
    let image = NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(SIDE, SIDE), true, &draw);
    image.setTemplate(true);
    image
}

fn body() -> Retained<NSBezierPath> {
    let place = NSAffineTransform::transform();
    place.translateXBy_yBy(EDGE, EDGE);
    place.scaleBy((SIDE - 2.0 * EDGE) / dart::SIDE);
    place.transformBezierPath(&NSBezierPath::bezierPathWithCGPath(&dart::dart()))
}

/// All of the line is inside, so it is as large as when it is filled.
fn outline(body: &NSBezierPath) {
    NSGraphicsContext::saveGraphicsState_class();
    body.addClip();
    body.setLineWidth(2.0 * OUTLINE);
    body.setLineJoinStyle(NSLineJoinStyle::Round);
    body.stroke();
    NSGraphicsContext::restoreGraphicsState_class();
}

fn way() -> Retained<NSBezierPath> {
    let [from, to] = WAY.map(|place| NSPoint::new(place, place));
    let way = NSBezierPath::bezierPath();
    way.setLineWidth(WAY_WIDTH);
    way.setLineCapStyle(NSLineCapStyle::Round);
    way.moveToPoint(from);
    way.lineToPoint(to);
    way
}

fn dot() -> Retained<NSBezierPath> {
    let (middle, radius) = DOT;
    let corner = NSPoint::new(middle.x - radius, middle.y - radius);
    NSBezierPath::bezierPathWithOvalInRect(NSRect::new(corner, NSSize::new(2.0 * radius, 2.0 * radius)))
}

#[cfg(test)]
mod tests {
    use objc2_app_kit::NSBitmapImageRep;

    use super::*;

    const SIGNS: [Sign; 5] = [Sign::Ready, Sign::Hears, Sign::Works, Sign::Waits, Sign::Off];

    /// How much each of its pixels is covered, row by row.
    fn ink(sign: Sign) -> Vec<Vec<f64>> {
        let picture = icon(sign).TIFFRepresentation().unwrap();
        let picture = NSBitmapImageRep::imageRepWithData(&picture).unwrap();
        let at = |x: isize, y: isize| picture.colorAtX_y(x, y).unwrap().alphaComponent();
        let row = |y: isize| (0..picture.pixelsWide()).map(|x| at(x, y)).collect();
        (0..picture.pixelsHigh()).map(row).collect()
    }

    fn total(ink: &[Vec<f64>]) -> f64 {
        ink.iter().flatten().sum()
    }

    #[test]
    fn it_has_the_colour_and_the_size_of_the_others() {
        for sign in SIGNS {
            let icon = icon(sign);
            assert!(icon.isTemplate(), "{sign:?}");
            assert_eq!(icon.size(), NSSize::new(SIDE, SIDE), "{sign:?}");
            let ink = ink(sign);
            let last = ink.len() - 1;
            let is_cut = (0..=last).any(|n| ink[0][n] + ink[last][n] + ink[n][0] + ink[n][last] > 0.0);
            assert!(!is_cut, "{sign:?} is all in it");
        }
    }

    #[test]
    fn it_tells_its_states_by_their_shape() {
        let all = SIGNS.map(ink);
        for (n, one) in all.iter().enumerate() {
            for (m, other) in all.iter().enumerate().skip(n + 1) {
                let pixels = one.iter().flatten().zip(other.iter().flatten());
                let differs: f64 = pixels.map(|(this, that)| (this - that).abs()).sum();
                let share = differs / total(&all[1]);
                assert!(share > 0.06, "{:?} and {:?}: {share}", SIGNS[n], SIGNS[m]);
            }
        }
        // It neither moves nor grows from one to the other.
        let begins = |ink: &[Vec<f64>]| ink.iter().position(|row| row.iter().any(|ink| *ink > 0.5));
        assert!(all[..4].iter().all(|ink| begins(ink) <= begins(&all[1])));
        assert!(total(&all[4]) < 0.5 * total(&all[0]), "it is faint");
    }
}
