//! Where things are on the picture that the model saw.

use std::fmt::{self, Display, Formatter};

use freefall_text::text::round;

use crate::element::Target;

/// `X Y`, in pixels of the picture.
pub type Point = (i64, i64);

/// `X Y W H`, in the same pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Area {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

impl Area {
    pub fn center(self) -> Point {
        let middle = |start: i64, length: i64| start.saturating_add(length.div_euclid(2));
        (middle(self.x, self.w), middle(self.y, self.h))
    }

    pub fn contains(self, (x, y): Point) -> bool {
        let holds = |start: i64, length: i64, at| (start..start.saturating_add(length)).contains(&at);
        holds(self.x, self.w, x) && holds(self.y, self.h, y)
    }
}

/// Where a line shows something.
#[derive(Debug, Clone, PartialEq)]
pub enum Place {
    /// Nowhere in particular.
    Anywhere,
    At(Point),
    In(Area),
    /// By its middle and its radius.
    Around(Point, i64),
    Between(Point, Point),
    /// Through all of them.
    Along(Vec<Point>),
    On(Target),
}

/// What the numbers of a line count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scale {
    /// Pixels of a picture of any size.
    #[default]
    Unknown,
    /// Pixels of a picture, by its width and height.
    Pixels(i64, i64),
    /// Thousandths of its width and height.
    Grid(i64, i64),
}

/// The last number of the grid, across and down.
pub const GRID: i64 = 1000;

impl Scale {
    /// The first numbers that are outside, across and down.
    pub(crate) fn ends(self) -> (i64, i64) {
        match self {
            Scale::Unknown => (i64::MAX, i64::MAX),
            Scale::Pixels(w, h) => (w, h),
            Scale::Grid(..) => (GRID + 1, GRID + 1),
        }
    }

    pub(crate) fn pixel(self, (x, y): Point) -> Result<Point, String> {
        let (right, bottom) = self.ends();
        if !(0..right).contains(&x) || !(0..bottom).contains(&y) {
            return Err(format!("point {x},{y} outside screenshot"));
        }
        Ok(match self {
            Scale::Grid(w, h) => (pixel(x, w), pixel(y, h)),
            _ => (x, y),
        })
    }

    /// The pixel in the middle of the picture, when its size is known.
    pub(crate) fn middle(self) -> Option<Point> {
        match self {
            Scale::Unknown => None,
            Scale::Pixels(w, h) | Scale::Grid(w, h) => Some((w / 2, h / 2)),
        }
    }

    /// The numbers of a line for this pixel.
    pub(crate) fn written(self, (x, y): Point) -> Point {
        let number = |pixel: i64, size: i64| round(pixel as f64 * GRID as f64 / size.max(1) as f64);
        match self {
            Scale::Grid(w, h) => (number(x, w), number(y, h)),
            _ => (x, y),
        }
    }

    /// As much of it as the picture has.
    pub(crate) fn area(self, area: Area) -> Area {
        let Scale::Grid(w, h) = self else { return area };
        let (x, y) = (pixel(area.x, w), pixel(area.y, h));
        Area {
            x,
            y,
            w: length(area.w, w).min(w - x),
            h: length(area.h, h).min(h - y),
        }
    }

    pub(crate) fn radius(self, radius: i64) -> i64 {
        match self {
            Scale::Grid(w, h) => length(radius, round((w + h) as f64 / 2.0)),
            _ => radius,
        }
    }
}

fn pixel(number: i64, size: i64) -> i64 {
    let share = number.clamp(0, GRID - 1) as f64 / GRID as f64;
    ((share * size as f64) as i64).min(size - 1).max(0)
}

/// At least one pixel.
fn length(number: i64, size: i64) -> i64 {
    round(number.clamp(0, GRID) as f64 / GRID as f64 * size as f64).max(1)
}

impl Display for Area {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} {} {}", self.x, self.y, self.w, self.h)
    }
}

impl Display for Place {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Place::Anywhere => Ok(()),
            Place::At((x, y)) => write!(f, "{x} {y}"),
            Place::In(area) => write!(f, "{area}"),
            Place::Around((x, y), radius) => write!(f, "{x} {y} {radius}"),
            Place::Between((x1, y1), (x2, y2)) => write!(f, "{x1} {y1} {x2} {y2}"),
            Place::Along(points) => f.write_str(&numbers(points)),
            Place::On(target) => write!(f, "{target}"),
        }
    }
}

/// `X1 Y1 X2 Y2 ...`.
pub(crate) fn numbers(points: &[Point]) -> String {
    let pairs: Vec<String> = points.iter().map(|(x, y)| format!("{x} {y}")).collect();
    pairs.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_grid_covers_the_whole_picture() {
        let grid = Scale::Grid(1280, 800);
        for (number, pixel) in [((0, 0), (0, 0)), ((500, 500), (640, 400)), ((1000, 1000), (1278, 799))] {
            assert_eq!(grid.pixel(number), Ok(pixel));
        }
        assert!(grid.pixel((GRID + 1, 0)).is_err());
        let area = Area {
            x: 500,
            y: 0,
            w: 1000,
            h: 0,
        };
        assert_eq!(
            grid.area(area),
            Area {
                x: 640,
                y: 0,
                w: 640,
                h: 1
            }
        );
        assert_eq!(grid.radius(100), 104, "of the mean of width and height");
    }

    #[test]
    fn pixels_stay_and_end_with_the_picture() {
        let area = Area { x: 1, y: 2, w: 3, h: 4 };
        for scale in [Scale::Unknown, Scale::Pixels(10, 20)] {
            assert_eq!(
                (scale.pixel((9, 19)), scale.area(area), scale.radius(5)),
                (Ok((9, 19)), area, 5)
            );
            assert_eq!(scale.pixel((-1, 0)), Err("point -1,0 outside screenshot".into()));
        }
        assert!(Scale::Unknown.pixel((99_999, 0)).is_ok() && Scale::Pixels(10, 20).pixel((10, 0)).is_err());
    }
}
