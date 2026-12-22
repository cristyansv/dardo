//! Places on the screens, in the system's points: (0, 0) is the top left
//! corner of the main screen and y goes down. The other screens lie around
//! it, so a place can be negative.

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Point {
        Point { x, y }
    }

    pub fn distance(self, other: Point) -> f64 {
        (self.x - other.x).hypot(self.y - other.y)
    }

    /// `share` 0 is here, 1 is `other`.
    pub fn toward(self, other: Point, share: f64) -> Point {
        Point {
            x: self.x + (other.x - self.x) * share,
            y: self.y + (other.y - self.y) * share,
        }
    }

    pub fn moved(self, dx: f64, dy: f64) -> Point {
        Point {
            x: self.x + dx,
            y: self.y + dy,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }

    /// Of no size.
    pub fn at(point: Point) -> Rect {
        Rect::new(point.x, point.y, 0.0, 0.0)
    }

    pub fn right(self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(self) -> f64 {
        self.y + self.h
    }

    pub fn center(self) -> Point {
        Point::new(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }

    pub fn surface(self) -> f64 {
        self.w * self.h
    }

    /// The left and top edges belong to it, the others do not.
    pub fn contains(self, point: Point) -> bool {
        (self.x..self.right()).contains(&point.x) && (self.y..self.bottom()).contains(&point.y)
    }

    /// `None` when they only touch.
    pub fn common(self, other: Rect) -> Option<Rect> {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (right, bottom) = (self.right().min(other.right()), self.bottom().min(other.bottom()));
        (right > x && bottom > y).then(|| Rect::new(x, y, right - x, bottom - y))
    }

    /// The smallest one that holds both.
    pub fn with(self, other: Rect) -> Rect {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        let (right, bottom) = (self.right().max(other.right()), self.bottom().max(other.bottom()));
        Rect::new(x, y, right - x, bottom - y)
    }

    /// By that much on every side; a negative one makes it smaller.
    pub fn grown(self, by: f64) -> Rect {
        Rect::new(self.x - by, self.y - by, self.w + 2.0 * by, self.h + 2.0 * by)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Display {
    pub id: u32,
    pub area: Rect,
    /// Pixels to a point.
    pub scale: f64,
}

impl Display {
    /// The size of a picture of `area`, a part of this display, whose longer
    /// side has at most `longest` pixels.
    pub fn picture_of(self, area: Rect, longest: u32) -> Mapping {
        let (w, h) = (area.w * self.scale, area.h * self.scale);
        let share = (f64::from(longest) / w.max(h)).min(1.0);
        let pixels = |side: f64| ((side * share).round() as u32).max(1);
        Mapping {
            width: pixels(w),
            height: pixels(h),
            display: self.id,
            area,
        }
    }
}

/// Where the pixels of a picture are on the screens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mapping {
    pub width: u32,
    pub height: u32,
    pub display: u32,
    /// What the picture shows.
    pub area: Rect,
}

impl Mapping {
    /// The middle of a pixel, to a tenth of a point. A place outside of the
    /// picture is its nearest pixel.
    pub fn on_screen(self, x: f64, y: f64) -> Point {
        let place = |pixel: f64, pixels: u32, start: f64, length: f64| {
            let pixel = pixel.clamp(0.0, f64::from(pixels - 1));
            let place = start + (pixel + 0.5) * length / f64::from(pixels);
            (place * 10.0).round() / 10.0
        };
        Point {
            x: place(x, self.width, self.area.x, self.area.w),
            y: place(y, self.height, self.area.y, self.area.h),
        }
    }

    /// `None`: the picture does not show that place.
    pub fn in_picture(self, point: Point) -> Option<(i64, i64)> {
        self.area.contains(point).then(|| {
            let x = (point.x - self.area.x) * f64::from(self.width) / self.area.w;
            let y = (point.y - self.area.y) * f64::from(self.height) / self.area.h;
            (x as i64, y as i64)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAPTOP: Display = Display {
        id: 1,
        area: Rect::new(0.0, 0.0, 1512.0, 982.0),
        scale: 2.0,
    };

    #[test]
    fn a_rect_holds_its_left_and_top_edges_only() {
        let rect = Rect::new(10.0, 20.0, 30.0, 40.0);
        assert!(rect.contains(Point::new(10.0, 20.0)));
        assert!(rect.contains(Point::new(39.9, 59.9)));
        assert!(!rect.contains(Point::new(40.0, 30.0)));
        assert!(!rect.contains(Point::new(20.0, 60.0)));
        assert_eq!(rect.center(), Point::new(25.0, 40.0));
        assert_eq!(rect.grown(5.0), Rect::new(5.0, 15.0, 40.0, 50.0));
    }

    #[test]
    fn rects_that_only_touch_have_nothing_in_common() {
        let rect = Rect::new(0.0, 0.0, 10.0, 10.0);
        let beside = Rect::new(10.0, 0.0, 10.0, 10.0);
        assert_eq!(rect.common(beside), None);
        assert_eq!(rect.with(beside), Rect::new(0.0, 0.0, 20.0, 10.0));
        let over = Rect::new(5.0, -5.0, 10.0, 10.0);
        assert_eq!(rect.common(over), Some(Rect::new(5.0, 0.0, 5.0, 5.0)));
    }

    #[test]
    fn a_picture_is_never_larger_than_the_screen_nor_than_asked() {
        let whole = LAPTOP.picture_of(LAPTOP.area, 1280);
        assert_eq!((whole.width, whole.height), (1280, 831));
        let button = LAPTOP.picture_of(Rect::new(100.0, 100.0, 40.0, 20.0), 1280);
        assert_eq!((button.width, button.height), (80, 40));
        let line = LAPTOP.picture_of(Rect::new(0.0, 0.0, 1512.0, 0.1), 1280);
        assert_eq!(line.height, 1);
    }

    #[test]
    fn a_pixel_and_its_place_are_the_same_spot() {
        let left = Display {
            id: 2,
            area: Rect::new(-1920.0, -200.0, 1920.0, 1080.0),
            scale: 1.0,
        };
        let picture = left.picture_of(left.area, 1280);
        assert_eq!(picture.on_screen(0.0, 0.0), Point::new(-1919.3, -199.3));
        assert_eq!(picture.on_screen(1279.0, 719.0), Point::new(-0.8, 879.3));
        for pixel in [(0, 0), (640, 360), (1279, 719)] {
            let place = picture.on_screen(pixel.0 as f64, pixel.1 as f64);
            assert_eq!(picture.in_picture(place), Some(pixel));
        }
        assert_eq!(picture.on_screen(5000.0, -3.0), Point::new(-0.8, -199.3));
        assert_eq!(picture.in_picture(Point::new(10.0, 10.0)), None);
    }
}
