//! The drop that is Freefall: the icon in the menu bar, and in its colours
//! where the user meets it first.

use block2::RcBlock;
use freefall_stage::brand;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{NSBezierPath, NSColor, NSGradient, NSImage};
use objc2_foundation::{NSAffineTransform, NSArray, NSPoint, NSRect, NSSize};

use super::look;
use crate::page::Tone;

/// In a square of this side, whose top left is as far from both edges.
fn outline(corner: f64, side: f64) -> Retained<NSBezierPath> {
    let place = NSAffineTransform::transform();
    place.translateXBy_yBy(corner, corner);
    place.scaleBy(side / brand::SIDE);
    let path = NSBezierPath::bezierPathWithCGPath(&brand::drop());
    path.transformUsingAffineTransform(&place);
    path
}

/// For the menu bar. `is_busy`: with an orange dot.
pub fn icon(is_busy: bool) -> Retained<NSImage> {
    let image = image(18.0, move || {
        NSColor::labelColor().setStroke();
        let drop = outline(2.0, 14.0);
        drop.setLineWidth(1.4);
        drop.stroke();
        if is_busy {
            look::tone(Tone::Busy).setFill();
            let dot = NSRect::new(NSPoint::new(13.0, 13.0), NSSize::new(4.0, 4.0));
            NSBezierPath::bezierPathWithOvalInRect(dot).fill();
        }
    });
    // macOS gives it the colour of the others, but takes the orange too.
    image.setTemplate(!is_busy);
    image
}

pub fn picture() -> Retained<NSImage> {
    image(48.0, || {
        let drop = outline(0.0, 48.0);
        let colors = NSArray::from_retained_slice(&look::drop());
        if let Some(colors) = NSGradient::initWithColors(NSGradient::alloc(), &colors) {
            colors.drawInBezierPath_angle(&drop, 45.0);
        }
    })
}

fn image(side: f64, draw: impl Fn() + 'static) -> Retained<NSImage> {
    let draw = RcBlock::new(move |_| {
        draw();
        true.into()
    });
    NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(side, side), true, &draw)
}
