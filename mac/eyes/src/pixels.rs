//! The pixels of a picture, and which of them are black before anybody else
//! sees them. [`Painted`] is the only way to read any: nothing that encodes,
//! compares or hands on a picture can get at what is hidden in it.

use freefall_system::{Mapping, Rect};

/// Black around a password field, for one that is not quite where
/// accessibility says it is.
const MARGIN: f64 = 2.0;
const NO_LIGHT: u8 = 0;
const NO_COLOUR: u8 = 128;

/// A part of a picture, in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Area {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

impl Area {
    /// What of it is in a picture of that size, from its sides in pixels.
    fn between(left: f64, top: f64, right: f64, bottom: f64, picture: Mapping) -> Option<Area> {
        let inside = |side: f64, most: u32| side.clamp(0.0, f64::from(most)) as usize;
        let (x, y) = (inside(left, picture.width), inside(top, picture.height));
        let (right, bottom) = (inside(right, picture.width), inside(bottom, picture.height));
        (right > x && bottom > y).then(|| Area {
            x,
            y,
            w: right - x,
            h: bottom - y,
        })
    }

    fn has_row(self, y: usize) -> bool {
        (self.y..self.y + self.h).contains(&y)
    }

    pub fn numbers(self) -> [i64; 4] {
        [self.x, self.y, self.w, self.h].map(|side| side as i64)
    }
}

/// Where windows are in a picture, in pixels. Those on another display, or
/// outside of what it shows, are left out.
pub(crate) fn windows_in(windows: &[Rect], picture: Mapping) -> Vec<Area> {
    let (across, down) = scale(picture);
    let area = |window: &Rect| {
        let seen = window.common(picture.area)?;
        let left = ((seen.x - picture.area.x) * across).floor();
        let top = ((seen.y - picture.area.y) * down).floor();
        let (right, bottom) = (left + (seen.w * across).ceil(), top + (seen.h * down).ceil());
        Area::between(left, top, right, bottom, picture)
    };
    windows.iter().filter_map(area).collect()
}

/// Accessibility also hands out places that are none.
pub(crate) fn is_somewhere(area: &Rect) -> bool {
    [area.x, area.y, area.w, area.h].iter().all(|side| side.is_finite()) && area.w > 0.0 && area.h > 0.0
}

/// Pixels to a point.
fn scale(picture: Mapping) -> (f64, f64) {
    let Mapping {
        width, height, area, ..
    } = picture;
    (f64::from(width) / area.w, f64::from(height) / area.h)
}

/// Which pixels of a picture are black.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Cover {
    /// Only these show something. `None`: all of it does.
    windows: Option<Vec<Area>>,
    /// Black in any case.
    secrets: Vec<Area>,
}

impl Cover {
    /// Of an app its windows only; of a screen (`None`) everything. Never what
    /// is in the password fields.
    pub fn new(picture: Mapping, windows: Option<&[Rect]>, secrets: &[Rect]) -> Cover {
        let (across, down) = scale(picture);
        let area = |field: &Rect| {
            if !is_somewhere(field) {
                return None;
            }
            let left = (field.x - picture.area.x) * across - MARGIN;
            let top = (field.y - picture.area.y) * down - MARGIN;
            let right = left + field.w * across + 2.0 * MARGIN;
            let bottom = top + field.h * down + 2.0 * MARGIN;
            Area::between(left.floor(), top.floor(), right.ceil(), bottom.ceil(), picture)
        };
        Cover {
            windows: windows.map(|windows| windows_in(windows, picture)),
            secrets: secrets.iter().filter_map(area).collect(),
        }
    }

    /// How many windows of the app it leaves to see. `None`: of a screen.
    pub fn windows(&self) -> Option<usize> {
        self.windows.as_ref().map(Vec::len)
    }

    /// Makes everything black that is hidden in that row of the picture.
    fn paint(&self, y: usize, row: &mut [u8], black: u8) {
        if let Some(windows) = &self.windows {
            let mut seen: Vec<_> = windows.iter().filter(|window| window.has_row(y)).collect();
            seen.sort_unstable_by_key(|window| window.x);
            let mut done = 0;
            for window in seen {
                if window.x > done {
                    row[done..window.x].fill(black);
                }
                done = done.max(window.x + window.w);
            }
            row[done..].fill(black);
        }
        for secret in self.secrets.iter().filter(|secret| secret.has_row(y)) {
            row[secret.x..secret.x + secret.w].fill(black);
        }
    }
}

/// Pixels as ScreenCaptureKit writes them: how bright each one is, then the
/// blue and the red of every two by two.
pub(crate) struct Planes<'a> {
    pub width: usize,
    pub height: usize,
    pub light: Plane<'a>,
    pub colours: Plane<'a>,
}

pub(crate) struct Plane<'a> {
    pub bytes: &'a [u8],
    /// From the start of a row to that of the next one.
    pub stride: usize,
}

/// A picture as it may leave the Mac.
pub(crate) struct Painted<'a> {
    planes: Planes<'a>,
    cover: &'a Cover,
}

impl<'a> Painted<'a> {
    /// `None`: there are fewer pixels than it says.
    pub fn new(planes: Planes<'a>, cover: &'a Cover) -> Option<Painted<'a>> {
        let holds = |plane: &Plane, rows: usize, length: usize| {
            plane.stride >= length && rows > 0 && plane.bytes.len() >= (rows - 1) * plane.stride + length
        };
        let (width, height) = (planes.width, planes.height);
        let whole = width > 0
            && holds(&planes.light, height, width)
            && holds(&planes.colours, height.div_ceil(2), width.div_ceil(2) * 2);
        whole.then_some(Painted { planes, cover })
    }

    pub fn width(&self) -> usize {
        self.planes.width
    }

    pub fn height(&self) -> usize {
        self.planes.height
    }

    /// Adds to `light` how bright the pixels of that row are.
    pub fn light(&self, y: usize, light: &mut Vec<u8>) {
        let (start, plane) = (light.len(), &self.planes.light);
        light.extend_from_slice(&plane.bytes[y * plane.stride..][..self.width()]);
        self.cover.paint(y, &mut light[start..], NO_LIGHT);
    }

    /// Adds the colours of that row, one of each for every pixel.
    pub fn colours(&self, y: usize, blue: &mut Vec<u8>, red: &mut Vec<u8>) {
        let plane = &self.planes.colours;
        let pairs = &plane.bytes[y / 2 * plane.stride..][..self.width().div_ceil(2) * 2];
        for (row, which) in [(blue, 0), (red, 1)] {
            let start = row.len();
            row.extend(pairs.chunks_exact(2).flat_map(|pair| [pair[which]; 2]));
            row.truncate(start + self.width());
            self.cover.paint(y, &mut row[start..], NO_COLOUR);
        }
    }
}

#[cfg(test)]
pub(crate) mod testing {
    use std::cell::Cell;
    use std::rc::Rc;

    use super::*;

    /// A picture that a test paints itself, with room between its rows as the
    /// real ones have.
    #[derive(Clone)]
    pub(crate) struct Drawing {
        pub width: usize,
        pub height: usize,
        light: Vec<u8>,
        colours: Vec<u8>,
        /// How often somebody read it.
        pub reads: Rc<Cell<usize>>,
    }

    impl Drawing {
        const GAP: usize = 24;
        pub const BLUE: u8 = 90;
        pub const RED: u8 = 160;

        pub fn new(width: usize, height: usize, light: impl Fn(usize, usize) -> u8) -> Drawing {
            let stride = width + Drawing::GAP;
            let pairs = (width.div_ceil(2) * 2 + Drawing::GAP) * height.div_ceil(2) / 2;
            let mut drawing = Drawing {
                width,
                height,
                light: vec![255; stride * height],
                colours: [Drawing::BLUE, Drawing::RED].repeat(pairs),
                reads: Rc::default(),
            };
            for y in 0..height {
                for x in 0..width {
                    drawing.light[y * stride + x] = light(x, y);
                }
            }
            drawing
        }

        pub fn blank(width: usize, height: usize) -> Drawing {
            Drawing::new(width, height, |_, _| 240)
        }

        pub fn fill(&mut self, area: Area, light: u8) {
            for y in area.y..area.y + area.h {
                self.light[y * (self.width + Drawing::GAP) + area.x..][..area.w].fill(light);
            }
        }

        pub fn planes(&self) -> Planes<'_> {
            Planes {
                width: self.width,
                height: self.height,
                light: Plane {
                    bytes: &self.light,
                    stride: self.width + Drawing::GAP,
                },
                colours: Plane {
                    bytes: &self.colours,
                    stride: self.width.div_ceil(2) * 2 + Drawing::GAP,
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::Drawing;
    use super::*;

    const LAPTOP: Mapping = Mapping {
        width: 1280,
        height: 831,
        display: 1,
        area: Rect::new(0.0, 0.0, 1512.0, 982.0),
    };
    /// 8 points around a window at 1052, 670 of 420 x 272, two pixels to each.
    const CROP: Mapping = Mapping {
        width: 872,
        height: 576,
        display: 1,
        area: Rect::new(1044.0, 662.0, 436.0, 288.0),
    };

    fn area(x: usize, y: usize, w: usize, h: usize) -> Area {
        Area { x, y, w, h }
    }

    #[test]
    fn windows_are_found_in_the_pixels_of_a_picture() {
        let windows = [
            Rect::new(1052.0, 570.0, 420.0, 372.0),
            Rect::new(1400.0, 900.0, 300.0, 300.0), // partly off this display
            Rect::new(-1600.0, 0.0, 800.0, 600.0),  // on another one
        ];
        let seen = windows_in(&windows, LAPTOP);
        assert_eq!(seen, [area(890, 482, 356, 315), area(1185, 761, 95, 70)]);
        assert!(windows_in(&[], LAPTOP).is_empty());

        let windows = [
            Rect::new(1052.0, 670.0, 420.0, 272.0),
            Rect::new(100.0, 100.0, 300.0, 200.0),
        ];
        assert_eq!(windows_in(&windows, CROP), [area(16, 16, 840, 544)]);
    }

    #[test]
    fn a_password_field_is_black_with_a_margin_rounded_outward() {
        let secret = |field| Cover::new(CROP, None, &[field]).secrets;
        assert_eq!(secret(Rect::new(1100.0, 700.0, 100.0, 20.0)), [area(110, 74, 204, 44)]);
        assert_eq!(secret(Rect::new(1100.3, 700.3, 100.0, 20.0)), [area(110, 74, 205, 45)]);
        assert_eq!(
            secret(Rect::new(1000.0, 600.0, 60.0, 70.0)),
            [area(0, 0, 34, 18)],
            "half outside"
        );
        for nowhere in [
            Rect::new(0.0, 0.0, 100.0, 20.0),
            Rect::new(f64::NAN, 700.0, 100.0, 20.0),
            Rect::new(1100.0, 700.0, f64::INFINITY, 20.0),
            Rect::new(1100.0, 700.0, 0.0, 20.0),
        ] {
            assert!(secret(nowhere).is_empty(), "{nowhere:?}");
        }
    }

    /// Every pixel against the plain rule: black unless a window has it, and
    /// black in a password field whatever has it.
    #[test]
    fn nothing_hidden_is_left_in_any_row() {
        let picture = Mapping {
            width: 61,
            height: 40,
            display: 1,
            area: Rect::new(0.0, 0.0, 61.0, 40.0),
        };
        let windows = [
            Rect::new(50.0, 0.0, 30.0, 8.0),
            Rect::new(15.0, 10.0, 30.0, 10.0),
            Rect::new(5.0, 5.0, 20.0, 20.0),
            Rect::new(16.0, 12.0, 4.0, 4.0),
        ];
        let secrets = [Rect::new(20.0, 13.0, 12.0, 4.0), Rect::new(58.0, 1.0, 9.0, 2.0)];
        let drawing = Drawing::new(61, 40, |x, y| 1 + ((x * 7 + y * 13) % 250) as u8);
        for shown in [None, Some(&windows[..])] {
            let cover = Cover::new(picture, shown, &secrets);
            let painted = Painted::new(drawing.planes(), &cover).unwrap();
            for y in 0..40 {
                let (mut light, mut blue, mut red) = (vec![7], vec![7], vec![7]);
                painted.light(y, &mut light);
                painted.colours(y, &mut blue, &mut red);
                assert_eq!([light.len(), blue.len(), red.len()], [62; 3]);
                for x in 0..61 {
                    let has = |area: &Area| area.has_row(y) && (area.x..area.x + area.w).contains(&x);
                    let hidden = cover.secrets.iter().any(has)
                        || cover.windows.as_ref().is_some_and(|windows| !windows.iter().any(has));
                    let expected = match hidden {
                        true => [0, 128, 128],
                        false => [1 + ((x * 7 + y * 13) % 250) as u8, Drawing::BLUE, Drawing::RED],
                    };
                    assert_eq!([light[x + 1], blue[x + 1], red[x + 1]], expected, "at {x}, {y}");
                }
            }
        }
    }

    #[test]
    fn an_app_without_a_window_in_the_picture_shows_nothing() {
        let far = Rect::new(10.0, 10.0, 200.0, 100.0);
        assert_eq!(Cover::new(CROP, Some(&[far]), &[]).windows(), Some(0));
        assert_eq!(Cover::new(CROP, Some(&[]), &[]).windows(), Some(0));
        assert_eq!(Cover::new(CROP, None, &[]).windows(), None);
        let cover = Cover::new(CROP, Some(&[]), &[]);
        let drawing = Drawing::blank(872, 576);
        let mut row = Vec::new();
        Painted::new(drawing.planes(), &cover).unwrap().light(100, &mut row);
        assert!(row.iter().all(|light| *light == 0));
    }

    #[test]
    fn pixels_that_are_not_there_are_never_read() {
        let cover = Cover::new(CROP, None, &[]);
        let drawing = Drawing::blank(20, 10);
        let planes = |width, height| Planes {
            width,
            height,
            ..drawing.planes()
        };
        assert!(Painted::new(planes(20, 10), &cover).is_some());
        assert!(Painted::new(planes(20, 12), &cover).is_none());
        assert!(Painted::new(planes(60, 10), &cover).is_none());
        assert!(Painted::new(planes(0, 10), &cover).is_none() && Painted::new(planes(20, 0), &cover).is_none());
    }
}
