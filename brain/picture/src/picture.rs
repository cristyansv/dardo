//! A picture, and what can be cut out of it or put over it.

use crate::{Area, BadPicture, RGB};

/// An RGB image, 8 bits per channel, rows from the top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}

impl Picture {
    pub fn black(width: usize, height: usize) -> Picture {
        Picture {
            width,
            height,
            rgb: vec![0; width * height * RGB],
        }
    }

    /// Of the pixels of a screen, `N` bytes each, in rows that begin every
    /// `stride` bytes. `color` says how red, green and blue one is.
    pub fn from_rows<const N: usize>(
        width: usize,
        height: usize,
        stride: usize,
        rows: &[u8],
        color: impl Fn(&[u8; N]) -> [u8; RGB],
    ) -> Result<Picture, BadPicture> {
        let row = width * N;
        if row == 0 || height == 0 || stride < row || rows.len() < stride * (height - 1) + row {
            return Err(BadPicture("its rows are cut off".into()));
        }
        let mut picture = Picture::black(width, height);
        for (line, from) in picture.rgb.chunks_exact_mut(width * RGB).zip(rows.chunks(stride)) {
            for (pixel, from) in line.as_chunks_mut().0.iter_mut().zip(from.as_chunks().0) {
                *pixel = color(from);
            }
        }
        Ok(picture)
    }

    /// Puts another one over it with its corner at `at`, but only inside
    /// `clip` (`X Y W H`). Returns how many pixels that were.
    pub fn paste(&mut self, other: &Picture, at: [i64; 2], clip: [i64; 4]) -> usize {
        let overlap = |axis: usize, ours: usize, theirs: usize| {
            let start = at[axis].max(clip[axis]).max(0);
            let end = at[axis].saturating_add(theirs as i64).min(ours as i64);
            start..end.min(clip[axis].saturating_add(clip[axis + 2])).max(start)
        };
        let columns = overlap(0, self.width, other.width);
        let rows = overlap(1, self.height, other.height);
        let width = (columns.end - columns.start) as usize;
        for y in rows.clone().filter(|_| width > 0) {
            let from = ((y - at[1]) as usize * other.width + (columns.start - at[0]) as usize) * RGB;
            let to = (y as usize * self.width + columns.start as usize) * RGB;
            self.rgb[to..to + width * RGB].copy_from_slice(&other.rgb[from..from + width * RGB]);
        }
        width * (rows.end - rows.start) as usize
    }

    fn row(&self, area: Area, y: usize) -> &[u8] {
        let start = (y * self.width + area.left) * RGB;
        &self.rgb[start..start + area.width() * RGB]
    }

    pub fn crop(&self, area: Area) -> Picture {
        let rgb = (area.top..area.bottom)
            .flat_map(|y| self.row(area, y))
            .copied()
            .collect();
        Picture {
            width: area.width(),
            height: area.height(),
            rgb,
        }
    }

    /// The same pixels in both pictures.
    pub fn same_in(&self, other: &Picture, area: Area) -> bool {
        (area.top..area.bottom).all(|y| self.row(area, y) == other.row(area, y))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::picture;

    #[test]
    fn a_screen_is_read_row_by_row() {
        let rows = [3, 2, 1, 0, 9, 9, 6, 5, 4, 0];
        let read = |width, height, stride| {
            Picture::from_rows(width, height, stride, &rows, |[blue, green, red, _]| {
                [*red, *green, *blue]
            })
        };
        let picture = read(1, 2, 6).unwrap();
        assert_eq!(
            (picture.width, picture.height, picture.rgb),
            (1, 2, vec![1, 2, 3, 4, 5, 6])
        );
        for (width, height, stride) in [(1, 3, 6), (2, 2, 6), (0, 2, 6), (1, 0, 6)] {
            assert!(read(width, height, stride).is_err());
        }
    }

    /// One row of pixels, each with that much of every color.
    fn row(grays: &[u8]) -> Picture {
        Picture {
            width: grays.len(),
            height: 1,
            rgb: grays.iter().flat_map(|gray| [*gray; RGB]).collect(),
        }
    }

    #[test]
    fn only_what_is_inside_the_clip_is_pasted() {
        let paste = |at, clip| {
            let mut picture = Picture::black(5, 1);
            (picture.paste(&row(&[1, 2, 3]), at, clip), picture)
        };
        assert_eq!(paste([1, 0], [0, 0, 5, 1]), (3, row(&[0, 1, 2, 3, 0])));
        assert_eq!(paste([1, 0], [2, 0, 1, 1]), (1, row(&[0, 0, 2, 0, 0])));
        assert_eq!(paste([-1, 0], [-9, -9, 99, 99]), (2, row(&[2, 3, 0, 0, 0])));
        assert_eq!(paste([4, 0], [-9, -9, i64::MAX, 99]), (1, row(&[0, 0, 0, 0, 1])));
        let elsewhere = [
            ([5, 0], [0, 0, 9, 9]),
            ([-3, 0], [-9, -9, 99, 99]),
            ([0, 1], [0, 0, 9, 9]),
            ([0, 0], [3, 0, 2, 1]),
            ([0, 0], [0, 0, 0, 1]),
        ];
        for (at, clip) in elsewhere {
            assert_eq!(paste(at, clip), (0, Picture::black(5, 1)), "{at:?} {clip:?}");
        }
    }

    #[test]
    fn what_is_pasted_later_covers_what_is_below() {
        let mut picture = Picture::black(4, 3);
        let of = |gray| Picture {
            width: 2,
            height: 2,
            rgb: vec![gray; 4 * RGB],
        };
        assert_eq!(picture.paste(&of(7), [0, 0], [0, 0, 4, 3]), 4);
        assert_eq!(picture.paste(&of(9), [1, 1], [0, 0, 4, 3]), 4);
        let grays: Vec<u8> = picture.rgb.iter().step_by(RGB).copied().collect();
        assert_eq!(grays, [7, 7, 0, 0, 7, 9, 9, 0, 0, 9, 9, 0]);
    }

    #[test]
    fn compares_only_the_area() {
        let plain = picture(40, 40, None);
        let spot = picture(
            40,
            40,
            Some(Area {
                left: 30,
                top: 30,
                right: 31,
                bottom: 31,
            }),
        );
        assert!(plain.same_in(
            &spot,
            Area {
                left: 0,
                top: 0,
                right: 30,
                bottom: 40
            }
        ));
        assert!(!plain.same_in(
            &spot,
            Area {
                left: 0,
                top: 0,
                right: 31,
                bottom: 40
            }
        ));
    }
}
