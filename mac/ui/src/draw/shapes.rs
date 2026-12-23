//! The shapes that everything is drawn with, and how they are filled.

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{NSBezierPath, NSColor, NSGradient, NSGraphicsContext, NSShadow, NSWindingRule};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize};

use super::look::Shade;

/// Two places that a curve bends to, and where it ends: each as how far it is
/// from a corner along its two sides, next to the radius.
type Bend = [(f64, f64); 3];
/// A corner as Apple rounds its windows: it leaves its first side so slowly
/// that nobody sees where.
const REACH: f64 = 1.528_665;
const CORNER: [Bend; 3] = [
    [(1.088_493, 0.0), (0.868_407, 0.0), (0.631_494, 0.074_911)],
    [(0.372_824, 0.169_060), (0.169_060, 0.372_824), (0.074_911, 0.631_494)],
    [(0.0, 0.868_407), (0.0, 1.088_493), (0.0, REACH)],
];

pub fn area(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

/// Less on every side.
pub fn within(whole: NSRect, by: f64) -> NSRect {
    let NSRect { origin, size } = whole;
    area(
        origin.x + by,
        origin.y + by,
        size.width - 2.0 * by,
        size.height - 2.0 * by,
    )
}

pub fn capsule(area: NSRect) -> Retained<NSBezierPath> {
    let round = area.size.width.min(area.size.height) / 2.0;
    NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(area, round, round)
}

pub fn plate(area: NSRect, round: f64) -> Retained<NSBezierPath> {
    let (min, max) = (area.min(), area.max());
    if area.size.width.min(area.size.height) < 2.0 * REACH * round {
        return NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(area, round, round);
    }
    // Each corner, and which way its first side and its second one go from it.
    let corners = [
        (NSPoint::new(max.x, min.y), [(-1.0, 0.0), (0.0, 1.0)]),
        (max, [(0.0, -1.0), (-1.0, 0.0)]),
        (NSPoint::new(min.x, max.y), [(1.0, 0.0), (0.0, -1.0)]),
        (min, [(0.0, 1.0), (1.0, 0.0)]),
    ];
    let path = NSBezierPath::bezierPath();
    for (place, (corner, [first, second])) in corners.into_iter().enumerate() {
        let at = |(one, other): (f64, f64)| {
            let along = |first: f64, second: f64| round * (first * one + second * other);
            NSPoint::new(corner.x + along(first.0, second.0), corner.y + along(first.1, second.1))
        };
        match place {
            0 => path.moveToPoint(at((REACH, 0.0))),
            _ => path.lineToPoint(at((REACH, 0.0))),
        }
        for [by, then, to] in CORNER {
            path.curveToPoint_controlPoint1_controlPoint2(at(to), at(by), at(then));
        }
    }
    path.closePath();
    path
}

pub fn fill(path: &NSBezierPath, shade: Shade) {
    shade.color().setFill();
    path.fill();
}

/// From one end to the other. `angle`: 0 goes to the right, and 90 down.
pub fn blend(path: &NSBezierPath, shades: &[Shade], angle: f64) {
    blend_over(path, path.bounds(), shades, angle);
}

/// The path is a part of what the colours go over.
pub fn blend_over(path: &NSBezierPath, all: NSRect, shades: &[Shade], angle: f64) {
    kept(|| {
        path.addClip();
        light(shades, all, angle);
    });
}

/// A line along the inner side of an edge, and so wide. `shape`: what is in an
/// area and has such an edge.
pub fn rim(area: NSRect, shape: impl Fn(NSRect) -> Retained<NSBezierPath>, shades: &[Shade], angle: f64, width: f64) {
    kept(|| {
        let line = shape(area);
        line.appendBezierPath(&shape(within(area, width)));
        line.setWindingRule(NSWindingRule::EvenOdd);
        line.addClip();
        light(shades, area, angle);
    });
}

fn light(shades: &[Shade], area: NSRect, angle: f64) {
    let colors: Vec<Retained<NSColor>> = shades.iter().map(|shade| shade.color()).collect();
    let colors = NSArray::from_retained_slice(&colors);
    if let Some(light) = NSGradient::initWithColors(NSGradient::alloc(), &colors) {
        light.drawInRect_angle(area, angle);
    }
}

/// Draws with a light around it, or with a shadow so far under it.
pub fn glowing(shade: Shade, blur: f64, down: f64, draw: impl FnOnce()) {
    // It counts from the bottom, also in a view that does not.
    shadowed(shade, blur, NSSize::new(0.0, -down), draw);
}

/// The shadow of what is in an area, so far under it, and only what is around
/// it: it would be seen through what is not solid.
pub fn cast(area: NSRect, shape: impl Fn(NSRect) -> Retained<NSBezierPath>, shade: Shade, blur: f64, down: f64) {
    let room = within(area, -2.0 * (blur + down));
    // In a picture that is a text, AppKit turns over what is up for a shadow,
    // but not what is right: so what casts it is at the left, and as low.
    let aside = room.size.width;
    let mut under = area;
    under.origin.x -= aside;
    under.origin.y += down;
    kept(|| {
        let around = NSBezierPath::bezierPathWithRect(room);
        around.appendBezierPath(&shape(area));
        around.setWindingRule(NSWindingRule::EvenOdd);
        around.addClip();
        let to = NSSize::new(aside, 0.0);
        shadowed(shade, blur, to, || fill(&shape(under), shade.solid()));
    });
}

fn shadowed(shade: Shade, blur: f64, to: NSSize, draw: impl FnOnce()) {
    kept(|| {
        let shadow = NSShadow::new();
        shadow.setShadowColor(Some(&shade.color()));
        shadow.setShadowBlurRadius(blur);
        shadow.setShadowOffset(to);
        shadow.set();
        draw();
    });
}

/// What is drawn next is drawn as before.
fn kept(draw: impl FnOnce()) {
    NSGraphicsContext::saveGraphicsState_class();
    draw();
    NSGraphicsContext::restoreGraphicsState_class();
}

#[cfg(test)]
mod tests {
    use block2::RcBlock;
    use objc2_app_kit::{NSAttributedStringNSStringDrawing as _, NSBitmapImageRep, NSImage};

    use super::super::look::SHADOW;
    use super::super::pictured::pictured;
    use super::*;

    #[test]
    fn a_shadow_falls_down_also_in_a_picture_that_is_a_text() {
        let size = NSSize::new(40.0, 40.0);
        let text = pictured(size, 0.0, move |all| {
            cast(within(all, 12.0), capsule, SHADOW.solid(), 0.0, 4.0);
        });
        let draw = RcBlock::new(move |_: NSRect| {
            text.drawAtPoint(NSPoint::ZERO);
            true.into()
        });
        let picture = NSImage::imageWithSize_flipped_drawingHandler(size, false, &draw);
        let picture = NSBitmapImageRep::imageRepWithData(&picture.TIFFRepresentation().unwrap()).unwrap();
        let ink = |y: isize| picture.colorAtX_y(20, y).unwrap().alphaComponent();
        let lines: Vec<isize> = (0..40).filter(|y| ink(*y) > 0.5).collect();
        assert!(lines.len() == 4 && lines.iter().all(|y| *y > 20), "{lines:?}");
    }

    #[test]
    fn a_plate_fills_its_area_and_its_corners_are_round() {
        let place = |x: f64, y: f64| NSPoint::new(x, y);
        for round in [16.0, 60.0] {
            let area = area(10.0, 20.0, 200.0, 100.0);
            let plate = plate(area, round);
            let bounds = plate.bounds();
            assert!(
                (bounds.origin.x - 10.0).abs() < 1e-6 && (bounds.max().y - 120.0).abs() < 1e-6,
                "{bounds:?}"
            );
            for (corner, inner) in [
                (place(11.0, 21.0), place(18.0, 28.0)),
                (place(209.0, 21.0), place(202.0, 28.0)),
                (place(209.0, 119.0), place(202.0, 112.0)),
                (place(11.0, 119.0), place(18.0, 112.0)),
            ] {
                assert!(!plate.containsPoint(corner), "{round}: {corner:?}");
                assert_eq!(plate.containsPoint(inner), round < 20.0, "{round}: {inner:?}");
            }
        }
    }
}
