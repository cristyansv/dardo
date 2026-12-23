//! The layers that everything is made of.

use std::time::Duration;

use block2::RcBlock;
use freefall_system::{Point, Rect};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSFontWeightSemibold, NSImage, NSImageSymbolConfiguration};
use objc2_core_foundation::{CFRetained, CGPoint, CGSize};
use objc2_core_graphics::{CGColor, CGPath};
use objc2_foundation::{NSArray, NSNumber, NSPoint, NSRect, NSSize, NSString};
use objc2_quartz_core::{
    CAGradientLayer, CALayer, CAShapeLayer, CATransaction, kCAGradientLayerRadial, kCALineCapRound, kCALineJoinRound,
};

use super::place::{point, rect};
use super::words::{self, Style, Words};
use crate::brand::NAME;
use crate::colour::Colour;
use crate::geometry::{Size, larger, whole};
use crate::keys::{Keys, SMALL};
use crate::theme::{Glow, Look, WHITE};

/// So far goes the shadow of a key.
const SHADOW: f64 = 5.0;

/// What a layer has to know to look right on its display.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Canvas {
    pub look: Look,
    /// Pixels to a point.
    pub scale: f64,
    /// For a picture: what goes on by itself is as it is that long after it
    /// began. `None`: it moves.
    pub still_at: Option<Duration>,
}

impl Canvas {
    /// The nearest one there is: what begins between two of them is not sharp.
    pub fn pixel(self, place: f64) -> f64 {
        (place * self.scale).round() / self.scale
    }

    /// As long as this, or up to the next pixel.
    pub fn whole(self, length: f64) -> f64 {
        // What ends on one is not always counted as a whole number.
        (length * self.scale - 1e-6).ceil() / self.scale
    }

    /// How much larger than usual the user wants what is there to be read.
    pub fn zoom(self) -> f64 {
        self.look.text_size.factor()
    }

    /// For what lies on something that is made so much larger: it is as sharp
    /// there.
    pub fn zoomed(self) -> Canvas {
        Canvas {
            scale: self.scale * self.zoom(),
            ..self
        }
    }

    /// As large, and moved to where it is sharp.
    pub fn sharp(self, area: Rect) -> Rect {
        Rect {
            x: self.pixel(area.x),
            y: self.pixel(area.y),
            ..area
        }
    }

    /// To hold others.
    pub fn group(self) -> Retained<CALayer> {
        let layer = CALayer::layer();
        layer.setContentsScale(self.scale);
        layer
    }

    pub fn fill(self, path: &CGPath, ink: Colour) -> Retained<CAShapeLayer> {
        let layer = CAShapeLayer::layer();
        layer.setContentsScale(self.scale);
        layer.setPath(Some(path));
        layer.setFillColor(Some(&colour(ink)));
        layer
    }

    pub fn stroke(self, path: &CGPath, ink: Colour, width: f64) -> Retained<CAShapeLayer> {
        let layer = self.fill(path, ink);
        layer.setFillColor(None);
        layer.setStrokeColor(Some(&colour(ink)));
        layer.setLineWidth(width);
        // SAFETY: both are constants of Core Animation.
        let (cap, join) = unsafe { (kCALineCapRound, kCALineJoinRound) };
        layer.setLineCap(cap);
        layer.setLineJoin(join);
        layer
    }

    /// From one place to another, given in shares of the area.
    pub fn gradient(
        self,
        area: Rect,
        colours: &[Colour],
        from: (f64, f64),
        to: (f64, f64),
    ) -> Retained<CAGradientLayer> {
        let layer = CAGradientLayer::layer();
        layer.setContentsScale(self.scale);
        layer.setFrame(rect(area));
        layer.setStartPoint(CGPoint::new(from.0, from.1));
        layer.setEndPoint(CGPoint::new(to.0, to.1));
        dye(&layer, colours);
        layer
    }

    /// From the middle of a square to its sides.
    pub fn radial(self, area: Rect, colours: &[Colour]) -> Retained<CAGradientLayer> {
        let layer = self.gradient(area, colours, (0.5, 0.5), (1.0, 1.0));
        // SAFETY: a constant of Core Animation.
        layer.setType(unsafe { kCAGradientLayerRadial });
        layer
    }

    /// On one line, with the capitals in the middle of its height. What does
    /// not fit there ends in dots.
    pub fn line(self, words: &Words, area: Rect) -> Retained<CALayer> {
        self.letters(words, area, false)
    }

    /// Where the letters of that line are, for a light on them. What has
    /// colours of its own, such as an emoji, keeps them.
    pub fn stencil(self, words: &Words, area: Rect) -> Retained<CALayer> {
        self.letters(words, area, true)
    }

    fn letters(self, words: &Words, area: Rect, is_plain: bool) -> Retained<CALayer> {
        // Some reach out of their line: a j, or a capital with two accents.
        let around = area.grown(words.letters.points / 2.0);
        let around = larger(whole(larger(around, self.scale)), 1.0 / self.scale);
        let base = self.pixel(area.center().y + words.letters.capitals() / 2.0);
        let at = Point::new(area.x - around.x, base - around.y);
        let line = words.fitted(area.w);
        let picture = line.picture(Size::new(around.w, around.h), at, self.scale, is_plain);
        let layer = self.group();
        layer.setFrame(rect(around));
        // SAFETY: a picture can be the contents of a layer.
        unsafe { layer.setContents(Some((*picture).as_ref())) };
        layer
    }

    /// Of the system, by its name. `None`: it has none.
    pub fn symbol(self, name: &str, ink: Colour, size: f64, area: Rect) -> Option<Retained<CALayer>> {
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None)?;
        // SAFETY: a constant of AppKit.
        let weight = unsafe { NSFontWeightSemibold };
        let shape = NSImageSymbolConfiguration::configurationWithPointSize_weight(size, weight);
        let ink = NSArray::from_retained_slice(&[words::colour(ink)]);
        let look = shape
            .configurationByApplyingConfiguration(&NSImageSymbolConfiguration::configurationWithPaletteColors(&ink));
        let image = image.imageWithSymbolConfiguration(&look)?;
        Some(self.image(&image, area))
    }

    /// As they are on the keyboard, small.
    pub fn keys(self, keys: &Keys, area: Rect) -> Retained<CALayer> {
        // Their edges are sharp when the first of them begins on a pixel.
        let around = self.whole(SHADOW);
        let size = NSSize::new(SMALL.width(keys) + 2.0 * around, SMALL.high + 2.0 * around);
        let (keys, look) = (keys.clone(), self.look);
        let draw = RcBlock::new(move |_: NSRect| {
            SMALL.draw(&keys, NSPoint::new(around, around), look.is_dark, look.is_strong);
            true.into()
        });
        self.image(&NSImage::imageWithSize_flipped_drawingHandler(size, true, &draw), area)
    }

    /// In the middle of that area.
    fn image(self, image: &NSImage, area: Rect) -> Retained<CALayer> {
        let layer = self.group();
        let size = Size::new(image.size().width, image.size().height);
        layer.setFrame(rect(self.sharp(size.around(area.center()))));
        // SAFETY: what this returns is made to be the contents of a layer.
        unsafe { layer.setContents(Some(&image.layerContentsForContentsScale(self.scale))) };
        layer
    }
}

/// A word in every style, for the letters that the next ones need.
pub(crate) fn warm(canvas: Canvas) {
    for style in Style::ALL {
        let words = Words::new(NAME, style, WHITE);
        words.lines(1.0);
        canvas.line(&words, words.line(f64::MAX).at(0.0, 0.0));
    }
}

/// The colours of a gradient, from its start to its end.
pub(crate) fn dye(gradient: &CAGradientLayer, colours: &[Colour]) {
    let colours: Vec<_> = colours.iter().map(|ink| colour(*ink)).collect();
    let colours: Vec<&AnyObject> = colours.iter().map(|ink| (**ink).as_ref()).collect();
    // SAFETY: a gradient takes colours of Core Graphics.
    unsafe { gradient.setColors(Some(&NSArray::from_slice(&colours))) };
}

/// Where along a gradient each of its colours is.
pub(crate) fn locate(gradient: &CAGradientLayer, places: &[f64]) {
    let places: Vec<_> = places.iter().map(|place| NSNumber::new_f64(*place)).collect();
    gradient.setLocations(Some(&NSArray::from_retained_slice(&places)));
}

/// Only what is inside of that shape is seen of it.
pub(crate) fn cut(layer: &CALayer, shape: &CALayer) {
    // SAFETY: the shape is made for this layer and belongs to no other.
    unsafe { layer.setMask(Some(shape)) };
}

pub(crate) fn colour(colour: Colour) -> CFRetained<CGColor> {
    CGColor::new_srgb(colour.r, colour.g, colour.b, colour.a)
}

pub(crate) fn shade(layer: &CALayer, glow: Glow) {
    layer.setShadowColor(Some(&colour(Colour { a: 1.0, ..glow.colour })));
    layer.setShadowOpacity(glow.colour.a as f32);
    layer.setShadowRadius(glow.radius);
    layer.setShadowOffset(CGSize::new(0.0, glow.down));
}

/// Nothing glides to its new place by itself.
pub(crate) fn at_once<T>(change: impl FnOnce() -> T) -> T {
    CATransaction::begin();
    CATransaction::setDisableActions(true);
    let result = change();
    CATransaction::commit();
    result
}

/// With `room` for what is in it, which then says its places as on the
/// display.
pub(crate) fn cover(layer: &CALayer, room: Rect) {
    let area = Rect::new(0.0, 0.0, room.w, room.h);
    layer.setBounds(rect(room));
    layer.setPosition(point(area.center()));
}

#[cfg(test)]
mod tests {
    use objc2_core_graphics::CGPath;

    use super::*;
    use crate::keys::Cap;
    use crate::paint::covered;

    fn canvas(scale: f64) -> Canvas {
        Canvas {
            look: Look::default(),
            scale,
            still_at: None,
        }
    }

    const SHEET: Size = Size::new(200.0, 60.0);

    /// The first row with ink and the one after the last, in points.
    fn rows(layer: &CALayer, scale: f64) -> (f64, f64) {
        let (ink, wide) = covered(layer, SHEET, scale);
        let mut rows = ink
            .chunks(wide)
            .enumerate()
            .filter(|(_, row)| row.iter().any(|ink| *ink > 90));
        let first = rows.next().expect("it is empty").0;
        let last = rows.next_back().map_or(first, |(row, _)| row);
        (first as f64 / scale, (last + 1) as f64 / scale)
    }

    #[test]
    fn no_accent_and_no_tail_reaches_the_next_line() {
        for style in Style::ALL {
            let letters = style.letters();
            let words = Words::new("ÁÉÍÑÜÇŶ¿¡ gjpqy (){}[]|@ßþ", style, WHITE);
            let area = CGPath::path_bounding_box(Some(&words.typeset().outline(Point::new(0.0, letters.base()))));
            assert!(
                area.min().y >= 0.0 && area.max().y <= letters.pitch,
                "{style:?}: {area:?}"
            );
        }
    }

    #[test]
    fn capitals_are_in_the_middle_and_their_edges_are_sharp() {
        for scale in [1.0, 2.0] {
            for style in Style::ALL {
                for high in [24.0, 26.0, 30.0, 31.0] {
                    let words = Words::new("HE", style, WHITE);
                    let middle = Point::new(30.0, high / 2.0);
                    let layer = canvas(scale).line(&words, words.line(60.0).around(middle));
                    let (top, bottom) = rows(&layer, scale);
                    let off = (top + bottom) / 2.0 - middle.y;
                    assert!(
                        off.abs() <= 0.76 / scale,
                        "{style:?} in {high} at {scale}: {top} {bottom}"
                    );
                }
            }
        }
    }

    #[test]
    fn keys_are_in_the_middle_of_their_line_and_their_edges_are_sharp() {
        let keys = Keys::Twice(Cap {
            sign: Some('⌃'),
            name: "control".into(),
        });
        let area = Rect::new(20.0, 10.0, SMALL.width(&keys), 24.0);
        for scale in [1.0, 2.0] {
            let layer = canvas(scale).keys(&keys, area);
            assert_eq!(rows(&layer, scale), (12.0, 32.0), "at {scale}");
        }
        // Text can be larger, and then a point has other pixels.
        for scale in [1.0, 1.25, 1.5, 2.0, 2.5, 3.0] {
            let picture = canvas(scale).keys(&keys, area).frame();
            let around = (picture.size.width - SMALL.width(&keys)) / 2.0;
            for place in [picture.min().x, around].map(|at| at * scale) {
                assert!((place - place.round()).abs() < 1e-6, "at {scale}: {place}");
            }
        }
    }

    #[test]
    fn a_line_shows_what_reaches_out_of_it() {
        for (text, reaches) in [("Ế j", 20.0..22.0), ("ปี่ที่", 18.0..20.0)] {
            let words = Words::new(text, Style::Large, WHITE);
            let line = words.line(60.0).at(20.0, 20.0);
            let (top, bottom) = rows(&canvas(2.0).line(&words, line), 2.0);
            assert!(reaches.contains(&top), "{text}: {top}");
            let outline = CGPath::path_bounding_box(Some(&words.typeset().outline(Point::default())));
            assert!(
                (bottom - top - outline.size.height).abs() <= 1.0,
                "{text}: {top} {bottom} {outline:?}"
            );
        }
    }

    #[test]
    fn a_light_on_letters_leaves_an_emoji_as_it_is() {
        let ink = |text: &str, is_light: bool| {
            let words = Words::new(text, Style::Large, WHITE);
            let area = words.line(200.0).at(20.0, 20.0);
            let canvas = canvas(1.0);
            let layer = if is_light {
                canvas.stencil(&words, area)
            } else {
                canvas.line(&words, area)
            };
            covered(&layer, SHEET, 1.0)
                .0
                .iter()
                .map(|ink| u64::from(*ink))
                .sum::<u64>()
        };
        assert_eq!(ink("Hi", true), ink("Hi", false));
        assert_eq!(ink("🎯", true), 0);
        assert!(ink("🎯", false) > 0);
    }
}
