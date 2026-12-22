//! The dart that Freefall is: over the screen, in its windows, in the menu bar
//! and on its icon.

use std::iter::once;

use freefall_system::Point;
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::CGPath;

use crate::paint::{Outline, laid};

/// The square that it is drawn in, from its top left.
pub const SIDE: f64 = 28.0;
pub(crate) const TIP: Point = Point::new(3.0, 3.0);
/// It turns and grows around this.
pub(crate) const MIDDLE: Point = Point::new(14.0, 14.0);

/// Two places that a curve bends to, and where it ends.
type Piece = [(f64, f64); 3];

/// One half of it, from the tip around a wing to the notch. The other one is
/// its image in the line that goes down from the tip to the right.
const HALF: [Piece; 6] = [
    [(3.26, 2.74), (3.62, 2.63), (3.98, 2.70)],
    [(12.16, 4.24), (19.86, 7.65), (26.50, 12.67)],
    [(27.16, 13.17), (27.40, 14.06), (27.07, 14.82)],
    [(26.73, 15.58), (25.92, 16.02), (25.10, 15.87)],
    [(22.21, 15.37), (19.29, 15.04), (16.36, 14.90)],
    [(15.97, 14.88), (15.58, 15.02), (15.30, 15.30)],
];
/// The same of the needle of light in it, which is longer than the dart.
const NEEDLE: [Piece; 2] = [
    [(8.27, 7.42), (10.57, 9.01), (14.72, 13.16)],
    [(20.03, 18.48), (20.89, 20.46), (22.80, 22.80)],
];
const NEEDLE_TIP: (f64, f64) = (6.39, 6.39);
/// How far into the one of a single colour its slit goes.
const SLIT: Point = Point::new(6.8, 6.8);
/// From its tip to the end of its wings, and where that points to when it is
/// drawn, in degrees from the right.
const LONG: f64 = 25.4;
const POINTS: f64 = -135.0;

pub fn dart() -> CFRetained<CGPath> {
    both((TIP.x, TIP.y), &HALF, None)
}

pub fn needle() -> CFRetained<CGPath> {
    both(NEEDLE_TIP, &NEEDLE, None)
}

/// The dart in a single colour: a slit stands for its light.
pub fn mark() -> CFRetained<CGPath> {
    both((TIP.x, TIP.y), &HALF[..HALF.len() - 1], Some(SLIT))
}

/// So long, at the end of a line that comes from `from`.
pub(crate) fn head(from: Point, tip: Point, long: f64) -> CFRetained<CGPath> {
    let way = (tip.y - from.y).atan2(tip.x - from.x).to_degrees();
    laid(&dart(), TIP, tip, way - POINTS, long / LONG)
}

/// Along one half, over `turn`, and back along the other one.
fn both(from: (f64, f64), half: &[Piece], turn: Option<Point>) -> CFRetained<CGPath> {
    let place = |(x, y): (f64, f64)| Point::new(x, y);
    let image = |(x, y): (f64, f64)| Point::new(y, x);
    let start = Outline::new().start(place(from));
    let there = half.iter().fold(start, |line, piece| line.curve(piece.map(place)));
    let turned = match (turn, half.last()) {
        (Some(turn), Some(piece)) => there.line(turn).line(image(piece[2])),
        _ => there,
    };
    // Each piece with where it began, which is where its image ends.
    let begins = once(from).chain(half.iter().map(|piece| piece[2]));
    let pieces: Vec<_> = half.iter().zip(begins).collect();
    let back = pieces.into_iter().rev().fold(turned, |line, ([by, then, _], began)| {
        line.curve([image(*then), image(*by), image(began)])
    });
    CGPath::new_copy(Some(back.close().path())).expect("a path can be copied")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::holds;

    #[test]
    fn it_points_from_its_corner_and_is_the_same_on_both_sides() {
        let dart = dart();
        let area = CGPath::path_bounding_box(Some(&dart));
        let (least, most) = (area.min(), area.max());
        assert!(
            least.x > 2.0 && least.y > 2.0 && most.x < SIDE && most.y < SIDE,
            "{area:?}"
        );
        for (x, y, is_in) in [
            (4.0, 4.0, true),
            (14.0, 14.0, true),
            (25.0, 14.0, true),
            (18.0, 18.0, false),
            (22.0, 6.0, false),
        ] {
            assert_eq!(holds(&dart, Point::new(x, y)), is_in, "{x},{y}");
            assert_eq!(holds(&dart, Point::new(y, x)), is_in, "{y},{x}");
        }
    }

    #[test]
    fn its_light_goes_beyond_it() {
        let (dart, needle) = (dart(), needle());
        for (at, in_dart, in_needle) in [
            (5.0, true, false),
            (10.0, true, true),
            (18.0, false, true),
            (25.0, false, false),
        ] {
            let place = Point::new(at, at);
            assert_eq!(
                (holds(&dart, place), holds(&needle, place)),
                (in_dart, in_needle),
                "{at}"
            );
        }
    }

    #[test]
    fn an_arrow_ends_in_it() {
        let tip = Point::new(100.0, 50.0);
        let right = head(Point::new(0.0, 50.0), tip, 20.0);
        let area = CGPath::path_bounding_box(Some(&right));
        let near = |a: f64, b: f64| (a - b).abs() < 0.5;
        assert!(near(area.max().x, 100.0) && near(area.min().x, 80.0), "{area:?}");
        assert!(near((area.min().y + area.max().y) / 2.0, 50.0), "{area:?}");
        let down = head(Point::new(100.0, 0.0), tip, 20.0);
        for (x, y, is_in) in [(100.0, 45.0, true), (100.0, 35.0, false), (95.0, 34.0, true)] {
            assert_eq!(holds(&down, Point::new(x, y)), is_in, "{x},{y}");
        }
    }

    #[test]
    fn in_a_single_colour_a_slit_stands_for_its_light() {
        let mark = mark();
        for (x, y, is_in) in [
            (5.5, 5.5, true),
            (13.0, 13.0, false),
            (13.0, 9.0, true),
            (9.0, 13.0, true),
        ] {
            assert_eq!(holds(&mark, Point::new(x, y)), is_in, "{x},{y}");
        }
    }
}
