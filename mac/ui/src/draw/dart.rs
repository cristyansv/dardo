//! The dart that Freefall is, in its light: where the user meets it first.

use block2::RcBlock;
use freefall_stage::{brand, dart};
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{NSAffineTransformNSAppKitAdditions, NSBezierPath, NSColor, NSGradient, NSImage};
use objc2_foundation::{NSAffineTransform, NSArray, NSSize};

use super::look;

/// From the tip to the tail.
const DOWN: f64 = 45.0;

pub fn picture(side: f64) -> Retained<NSImage> {
    image(side, move || {
        let [dart, needle] = [dart::dart(), dart::needle()].map(|outline| NSBezierPath::bezierPathWithCGPath(&outline));
        fill(&placed(&dart, 0.0, side), &brand::LIGHT.map(look::plain));
        let white = NSColor::whiteColor();
        let tail = look::plain(brand::LIGHT[3]).colorWithAlphaComponent(0.3);
        let ray = [white.clone(), white.clone(), white, look::plain(brand::LIGHT[1]), tail];
        fill(&placed(&needle, 0.0, side), &ray);
    })
}

/// In a square of this side, whose top left is as far from both edges.
fn placed(outline: &NSBezierPath, corner: f64, side: f64) -> Retained<NSBezierPath> {
    let place = NSAffineTransform::transform();
    place.translateXBy_yBy(corner, corner);
    place.scaleBy(side / dart::SIDE);
    place.transformBezierPath(outline)
}

fn fill(path: &NSBezierPath, colors: &[Retained<NSColor>]) {
    let colors = NSArray::from_retained_slice(colors);
    if let Some(light) = NSGradient::initWithColors(NSGradient::alloc(), &colors) {
        light.drawInBezierPath_angle(path, DOWN);
    }
}

fn image(side: f64, draw: impl Fn() + 'static) -> Retained<NSImage> {
    let draw = RcBlock::new(move |_| {
        draw();
        true.into()
    });
    NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(side, side), true, &draw)
}
