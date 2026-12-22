//! The layers that everything is made of.

use std::time::Duration;

use freefall_system::Rect;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSFontWeightSemibold, NSImage, NSImageSymbolConfiguration};
use objc2_core_foundation::{CFRetained, CGPoint, CGSize};
use objc2_core_graphics::{CGColor, CGPath};
use objc2_foundation::{NSArray, NSString};
use objc2_quartz_core::{
    CAGradientLayer, CALayer, CAShapeLayer, CATextLayer, CATransaction, kCAGradientLayerRadial, kCALineCapRound,
    kCALineJoinRound, kCATruncationEnd,
};

use super::outline::Outline;
use super::place::{point, rect};
use super::words::{self, Words};
use crate::colour::Colour;
use crate::geometry::Size;
use crate::theme::{Glow, Look, SHADOWS};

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
        let colours: Vec<_> = colours.iter().map(|ink| colour(*ink)).collect();
        let colours: Vec<&AnyObject> = colours.iter().map(|ink| (**ink).as_ref()).collect();
        // SAFETY: a gradient takes colours of Core Graphics.
        unsafe { layer.setColors(Some(&NSArray::from_slice(&colours))) };
        layer
    }

    /// From the middle of a square to its sides.
    pub fn radial(self, area: Rect, colours: &[Colour]) -> Retained<CAGradientLayer> {
        let layer = self.gradient(area, colours, (0.5, 0.5), (1.0, 1.0));
        // SAFETY: a constant of Core Animation.
        layer.setType(unsafe { kCAGradientLayerRadial });
        layer
    }

    /// On one line. What does not fit there ends in dots.
    pub fn line(self, words: &Words, area: Rect) -> Retained<CATextLayer> {
        let layer = self.words(words, area);
        layer.setWrapped(false);
        layer
    }

    /// On as many lines as there is room for.
    pub fn words(self, words: &Words, area: Rect) -> Retained<CATextLayer> {
        let layer = CATextLayer::layer();
        layer.setContentsScale(self.scale);
        layer.setFrame(rect(area));
        layer.setWrapped(true);
        // SAFETY: a constant of Core Animation, and an attributed text is one
        // of the kinds that a text layer takes.
        unsafe {
            layer.setTruncationMode(kCATruncationEnd);
            layer.setString(Some(words.text()));
        }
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
        let layer = self.group();
        layer.setFrame(rect(
            Size::new(image.size().width, image.size().height).around(area.center()),
        ));
        // SAFETY: what this returns is made to be the contents of a layer.
        unsafe { layer.setContents(Some(&image.layerContentsForContentsScale(self.scale))) };
        Some(layer)
    }

    /// On a card: without an icon of its own it is the one that speaks.
    pub fn icon(self, name: Option<&str>, ink: Colour, size: f64, area: Rect) -> Option<Retained<CALayer>> {
        let symbol = |name: &str| self.symbol(name, ink, size, area);
        name.and_then(symbol).or_else(|| symbol("text.bubble.fill"))
    }

    /// What words lie on, over anything.
    pub fn surface(self, outline: &Outline) -> Retained<CALayer> {
        let layer = self.group();
        for shadow in SHADOWS {
            let cast = self.fill(outline.path(), self.look.surface());
            shade(&cast, shadow);
            cast.setShadowPath(Some(outline.path()));
            layer.addSublayer(&cast);
        }
        let (ink, width) = self.look.edge();
        layer.addSublayer(&self.stroke(outline.path(), ink, width));
        layer
    }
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
