//! The logo: the dart, and the name in letters that are made of one circle and
//! one stem.

use freefall_system::Point;
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::CGPath;

use crate::dart::{dart, needle};
use crate::paint::{Outline, laid};

/// The room it takes. The circle of a letter is 100 wide.
pub const WIDE: f64 = 684.0;
pub const HIGH: f64 = TALL;

const RADIUS: f64 = 50.0;
/// How far the stem of a d goes up from where the letters stand, and how much
/// lower its right side is: it is cut like a wing.
const TALL: f64 = 148.0;
const CUT: f64 = 10.0;
/// A stem, and a circle at its top and its bottom, where it would look thicker.
const THICK: f64 = 20.0;
const THIN: f64 = 18.6;
/// No corner is sharp.
const SOFT: f64 = 2.6;
/// The middle of every circle.
const MIDDLE: f64 = TALL - RADIUS;
/// Where the circle of an r ends, in degrees from the right, outside and inside.
const ENDS: [f64; 2] = [288.0, 283.0];
/// Goes on with a letter that begins so far to the right.
type Letter = fn(Outline, f64) -> Outline;
/// Where each begins. Two stems need more room between them than two curves.
const NAME: [(Letter, f64); 5] = [(d, 0.0), (a, 119.0), (r, 246.0), (d, 314.5), (o, 433.5)];
const NAME_AT: f64 = 150.5;
/// The dart stands on the same line as the letters.
const DART: f64 = 4.6;
const DART_AT: Point = Point::new(-12.0, 23.0);

/// The dart, its light and the name, each in its place.
pub fn logo() -> [CFRetained<CGPath>; 3] {
    let placed = |path: &CGPath| laid(path, Point::default(), DART_AT, 0.0, DART);
    let letters = NAME
        .iter()
        .fold(Outline::new(), |all, (letter, at)| letter(all, NAME_AT + at));
    let name = CGPath::new_copy(Some(letters.path())).expect("a path can be copied");
    [placed(&dart()), placed(&needle()), name]
}

/// Its stem goes up from the circle.
fn d(line: Outline, x: f64) -> Outline {
    let (left, right) = (x + 2.0 * RADIUS - THICK, x + 2.0 * RADIUS);
    let at = |x: f64, y: f64| Point::new(x, y);
    let line = line
        .start(at(left, MIDDLE))
        .line(at(left, 1.6 * SOFT))
        .curve([
            at(left, 0.5 * SOFT),
            at(left + 0.55 * SOFT, -0.2),
            at(left + 1.4 * SOFT, 0.1 * CUT),
        ])
        .curve([
            at(left + 0.52 * THICK, 0.34 * CUT),
            at(left + 0.74 * THICK, 0.62 * CUT),
            at(right - 0.75 * SOFT, 0.92 * CUT),
        ])
        .curve([
            at(right - 0.2 * SOFT, CUT + 0.1 * SOFT),
            at(right, CUT + 0.7 * SOFT),
            at(right, CUT + 1.5 * SOFT),
        ])
        .line(at(right, MIDDLE));
    hole(round(line, x, RADIUS, RADIUS, [0.0, 360.0 - meets()]).close(), x)
}

/// Its stem goes down from the circle.
fn a(line: Outline, x: f64) -> Outline {
    let line = line.start(on(x, RADIUS, RADIUS, 0.0));
    let line = foot(line, x + 2.0 * RADIUS - THICK).line(on(x, RADIUS, RADIUS, meets()));
    hole(round(line, x, RADIUS, RADIUS, [meets(), 360.0]).close(), x)
}

/// A quarter of the circle and a little more, on a stem.
fn r(line: Outline, x: f64) -> Outline {
    let [(outer_wide, outer_high), (inner_wide, inner_high)] = [(RADIUS, RADIUS), INNER];
    let outside = |degrees: f64| on(x, outer_wide, outer_high, degrees);
    let inside = |degrees: f64| on(x, inner_wide, inner_high, degrees);
    let between = |from: Point, to: Point| Point::new(from.x + 0.16 * (to.x - from.x), from.y + 0.16 * (to.y - from.y));
    let [end, ends] = [outside(ENDS[0]), inside(ENDS[1])];
    let line = line.start(outside(180.0));
    let line = round(line, x, outer_wide, outer_high, [180.0, ENDS[0] - 3.4])
        .bend(end, between(end, ends))
        .line(between(ends, end))
        .bend(ends, inside(ENDS[1] - 5.0));
    let line = round(line, x, inner_wide, inner_high, [ENDS[1] - 5.0, 180.0]);
    foot(line, x).close()
}

fn o(line: Outline, x: f64) -> Outline {
    let line = line.start(on(x, RADIUS, RADIUS, 0.0));
    hole(round(line, x, RADIUS, RADIUS, [0.0, 360.0]).close(), x)
}

/// Half as wide and half as high as what is empty in a circle.
const INNER: (f64, f64) = (RADIUS - THICK, RADIUS - THIN);

/// The other way round, so that it is not filled.
fn hole(line: Outline, x: f64) -> Outline {
    let line = line.start(on(x, INNER.0, INNER.1, 360.0));
    round(line, x, INNER.0, INNER.1, [360.0, 0.0]).close()
}

/// The end of a stem, from its right side to its left one.
fn foot(line: Outline, left: f64) -> Outline {
    let right = left + THICK;
    let at = |x: f64, y: f64| Point::new(x, y);
    line.line(at(right, TALL - SOFT))
        .bend(at(right, TALL), at(right - SOFT, TALL))
        .line(at(left + SOFT, TALL))
        .bend(at(left, TALL), at(left, TALL - SOFT))
}

/// Where a circle meets the left side of a stem at its right, in degrees.
fn meets() -> f64 {
    ((RADIUS - THICK) / RADIUS).acos().to_degrees()
}

/// A place on an ellipse in the circle of the letter that begins at `x`.
fn on(x: f64, wide: f64, high: f64, degrees: f64) -> Point {
    let (sin, cos) = degrees.to_radians().sin_cos();
    Point::new(x + RADIUS + wide * cos, MIDDLE + high * sin)
}

/// Along it, in pieces of at most a quarter.
fn round(line: Outline, x: f64, wide: f64, high: f64, [from, to]: [f64; 2]) -> Outline {
    let pieces = ((to - from).abs() / 90.0).ceil();
    let step = (to - from) / pieces;
    // How far the curve is pulled along the way it goes at each of its ends.
    let pull = 4.0 / 3.0 * (step.to_radians() / 4.0).tan();
    (0..pieces as usize).fold(line, |line, n| {
        let begins = from + n as f64 * step;
        let ends = begins + step;
        let along = |degrees: f64, pull: f64| {
            let at = on(x, wide, high, degrees);
            let (sin, cos) = degrees.to_radians().sin_cos();
            Point::new(at.x - pull * wide * sin, at.y + pull * high * cos)
        };
        line.curve([along(begins, pull), along(ends, -pull), on(x, wide, high, ends)])
    })
}

#[cfg(test)]
mod tests {
    use objc2_core_foundation::CGRect;

    use super::*;
    use crate::brand;
    use crate::paint::holds;

    fn areas() -> [CGRect; 3] {
        logo().each_ref().map(|path| CGPath::path_bounding_box(Some(path)))
    }

    #[test]
    fn it_fills_its_room_and_all_of_it_stands_on_one_line() {
        let [dart, _, name] = areas();
        let near = |a: f64, b: f64| (a - b).abs() < 0.6;
        assert!(near(dart.min().x, 0.0) && near(name.max().x, WIDE), "{dart:?} {name:?}");
        assert!(near(name.min().y, 0.0) && near(name.max().y, HIGH), "{name:?}");
        assert!((dart.max().y - HIGH).abs() < 1.0, "{dart:?}");
    }

    #[test]
    fn its_letters_are_those_of_the_name() {
        assert_eq!(brand::NAME.to_lowercase(), "dardo", "another name needs other letters");
        let [.., name] = logo();
        let at = |letter: usize, x: f64, y: f64| holds(&name, Point::new(NAME_AT + NAME[letter].1 + x, y));
        for letter in [0, 1, 3, 4] {
            assert!(!at(letter, 50.0, MIDDLE), "a circle is empty");
            for degrees in (0..360).step_by(10) {
                let place = on(
                    NAME_AT + NAME[letter].1,
                    RADIUS - 10.0,
                    RADIUS - 10.0,
                    f64::from(degrees),
                );
                assert!(holds(&name, place), "letter {letter} at {degrees} degrees");
            }
        }
        let (up, down) = ((90.0, 20.0), (90.0, TALL - 4.0));
        let stems = [0, 1, 3, 4].map(|letter| [up, down].map(|(x, y)| at(letter, x, y)));
        assert_eq!(stems, [[true, false], [false, true], [true, false], [false, false]]);
        assert!(at(2, 10.0, TALL - 4.0) && at(2, 60.0, 57.0) && !at(2, 50.0, MIDDLE));
    }
}
