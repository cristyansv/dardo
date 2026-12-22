//! The logo: the dart, and the name in the letters of all our words.

use freefall_system::Point;
use objc2_core_foundation::CFRetained;
use objc2_core_graphics::CGPath;

use crate::brand::NAME;
use crate::dart::{dart, needle};
use crate::lettering::{Letters, Weight, font, written};
use crate::paint::{Typeset, laid};

/// How high the dart is, as a part of the capitals.
const DART: f64 = 1.16;
/// From the dart to the name, and how much closer its letters are than those
/// of a text: as parts of their size. Small ones need more room.
const GAP: f64 = 0.17;
const CLOSER: f64 = -0.05;
const SMALL_CLOSER: f64 = -0.038;
const SMALL: f64 = 32.0;

pub struct Logo {
    pub dart: CFRetained<CGPath>,
    /// The light in it.
    pub needle: CFRetained<CGPath>,
    pub name: CFRetained<CGPath>,
    /// The room they take, from their top left corner.
    pub wide: f64,
    pub high: f64,
}

/// With letters of that size, in points.
pub fn logo(points: f64) -> Logo {
    let closer = if points < SMALL { SMALL_CLOSER } else { CLOSER };
    let letters = Letters {
        points,
        pitch: points,
        tracking: closer * points,
    };
    let high = DART * letters.capitals();
    let shape = CGPath::path_bounding_box(Some(&dart()));
    let scale = high / shape.size.height;
    let corner = Point::new(shape.origin.x, shape.origin.y);
    let placed = |path: &CGPath| laid(path, corner, Point::default(), 0.0, scale);
    let stands = Point::new(
        scale * shape.size.width + GAP * points,
        (high + letters.capitals()) / 2.0,
    );
    let name = written(NAME, letters, &font(letters, Weight::Strong, false));
    let name = Typeset::new(&name).outline(stands);
    Logo {
        dart: placed(&dart()),
        needle: placed(&needle()),
        wide: CGPath::path_bounding_box(Some(&name)).max().x,
        high,
        name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_stands_beside_the_middle_of_the_dart() {
        for points in [18.0, 200.0] {
            let Logo {
                dart, name, wide, high, ..
            } = logo(points);
            let [dart, name] = [&dart, &name].map(|path| CGPath::path_bounding_box(Some(path)));
            let near = |a: f64, b: f64| assert!((a - b).abs() < 0.02 * points, "{dart:?} {name:?}: {a} {b}");
            near(dart.min().x, 0.0);
            near(dart.max().y, high);
            near(name.max().x, wide);
            assert!(name.min().y > 0.0 && name.max().y < high, "all of it is in its room");
            // A capital is flat at its top and at its bottom.
            near((name.min().y + name.max().y) / 2.0, high / 2.0);
            assert!(name.min().x > dart.max().x + GAP * points);
        }
    }

    #[test]
    fn small_letters_have_more_room_between_them() {
        let wide = |points: f64| logo(points).wide / points;
        assert!(wide(18.0) > wide(200.0) + 0.04, "{} {}", wide(18.0), wide(200.0));
    }
}
