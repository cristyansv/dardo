//! What this crate needs of places that `freefall-system` does not have.

use freefall_system::{Display, Point, Rect};
use objc2_core_foundation::CGPoint;

/// How large something is, wherever it goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Size {
    pub w: f64,
    pub h: f64,
}

impl Size {
    pub const fn new(w: f64, h: f64) -> Size {
        Size { w, h }
    }

    /// With its top left corner there.
    pub fn at(self, x: f64, y: f64) -> Rect {
        Rect::new(x, y, self.w, self.h)
    }

    /// With its middle there.
    pub fn around(self, center: Point) -> Rect {
        self.at(center.x - self.w / 2.0, center.y - self.h / 2.0)
    }

    pub fn times(self, by: f64) -> Size {
        Size::new(self.w * by, self.h * by)
    }
}

/// So far on the way from one to the other.
pub(crate) fn between(from: Size, to: Size, share: f64) -> Size {
    let mix = |from: f64, to: f64| from + (to - from) * share;
    Size::new(mix(from.w, to.w), mix(from.h, to.h))
}

pub(crate) fn moved(area: Rect, dx: f64, dy: f64) -> Rect {
    Rect::new(area.x + dx, area.y + dy, area.w, area.h)
}

/// A place on something so wide, seen from where one begins to read.
pub(crate) fn side(area: Rect, wide: f64, is_from_right: bool) -> Rect {
    match is_from_right {
        true => Rect {
            x: wide - area.right(),
            ..area
        },
        false => area,
    }
}

/// Where it is on something that is made so much larger.
pub(crate) fn larger(area: Rect, by: f64) -> Rect {
    Size::new(area.w, area.h).times(by).at(area.x * by, area.y * by)
}

/// The smallest one around it on whole points.
pub(crate) fn whole(area: Rect) -> Rect {
    let (x, y) = (area.x.floor(), area.y.floor());
    Rect::new(x, y, area.right().ceil() - x, area.bottom().ceil() - y)
}

/// The smallest area that holds them all.
pub(crate) fn around(points: &[Point]) -> Option<Rect> {
    points.iter().map(|point| Rect::at(*point)).reduce(Rect::with)
}

/// The display a place is on, or else the nearest one.
pub(crate) fn display_of(place: Point, displays: &[Display]) -> Option<Display> {
    let far = |display: &Display| {
        let area = display.area;
        let nearest = Point::new(
            place.x.clamp(area.x, area.right()),
            place.y.clamp(area.y, area.bottom()),
        );
        nearest.distance(place)
    };
    let holds = displays.iter().find(|display| display.area.contains(place));
    holds
        .or_else(|| displays.iter().min_by(|a, b| far(a).total_cmp(&far(b))))
        .copied()
}

/// AppKit's place, as the system counts them.
pub(crate) fn place_of(place: CGPoint, main: Rect) -> Point {
    Point::new(place.x, main.h - place.y)
}

/// The same place as AppKit counts, which is from the bottom of the main
/// display. And back.
pub(crate) fn turned_over(area: Rect, main: Rect) -> Rect {
    Rect::new(area.x, main.h - area.bottom(), area.w, area.h)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_off_every_display_belongs_to_the_nearest() {
        let display = |id, area| Display { id, area, scale: 2.0 };
        let displays = [
            display(1, Rect::new(0.0, 0.0, 1512.0, 982.0)),
            display(2, Rect::new(-1920.0, 100.0, 1920.0, 1080.0)),
            display(3, Rect::new(200.0, -1440.0, 2560.0, 1440.0)),
        ];
        for (x, y, id) in [
            (10.0, 10.0, 1),
            (0.0, 500.0, 1),
            (-1.0, 500.0, 2),
            (300.0, -5.0, 3),
            (-10.0, 50.0, 1),
            (-500.0, 5000.0, 2),
        ] {
            assert_eq!(display_of(Point::new(x, y), &displays).unwrap().id, id, "{x},{y}");
        }
        assert_eq!(display_of(Point::default(), &[]), None);
    }

    #[test]
    fn a_whole_area_holds_all_of_it() {
        let whole_one = Rect::new(-3.0, 4.0, 10.0, 20.0);
        assert_eq!(whole(whole_one), whole_one);
        assert_eq!(whole(Rect::new(-2.5, 4.25, 9.0, 19.0)), whole_one);
    }

    #[test]
    fn appkit_counts_from_the_bottom_of_the_main_display() {
        let main = Rect::new(0.0, 0.0, 1512.0, 982.0);
        for (area, theirs) in [
            (main, main),
            (
                Rect::new(-1920.0, 100.0, 1920.0, 1080.0),
                Rect::new(-1920.0, -198.0, 1920.0, 1080.0),
            ),
            (
                Rect::new(200.0, -1440.0, 2560.0, 1440.0),
                Rect::new(200.0, 982.0, 2560.0, 1440.0),
            ),
        ] {
            assert_eq!(turned_over(area, main), theirs);
            assert_eq!(turned_over(theirs, main), area);
        }
    }
}
