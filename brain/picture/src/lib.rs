//! Reading, cutting and writing screenshots.

use std::fmt;

use jpeg_encoder::{ColorType, Encoder};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

/// Bytes for each pixel.
const RGB: usize = 3;

/// An RGB image, 8 bits per channel, rows from the top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}

/// A rectangle in pixels, the right and bottom edges left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadPicture(String);

impl fmt::Display for BadPicture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the image cannot be read: {}", self.0)
    }
}

impl std::error::Error for BadPicture {}

impl Area {
    /// `X Y W H` cut to an image of this size; `None` when nothing is left.
    pub fn within(x: i64, y: i64, w: i64, h: i64, width: usize, height: usize) -> Option<Area> {
        let clip = |v: i64, max: usize| usize::try_from(v.max(0)).unwrap_or(0).min(max);
        let area = Area {
            left: clip(x, width),
            top: clip(y, height),
            right: clip(x.saturating_add(w), width),
            bottom: clip(y.saturating_add(h), height),
        };
        (area.right > area.left && area.bottom > area.top).then_some(area)
    }

    pub fn width(&self) -> usize {
        self.right - self.left
    }

    pub fn height(&self) -> usize {
        self.bottom - self.top
    }
}

/// The width, the height and the pixels.
fn decode(jpeg: &[u8], colors: ColorSpace) -> Result<(usize, usize, Vec<u8>), BadPicture> {
    let options = DecoderOptions::default().jpeg_set_out_colorspace(colors);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(jpeg), options);
    let pixels = decoder.decode().map_err(|e| BadPicture(e.to_string()))?;
    let (width, height) = decoder
        .dimensions()
        .ok_or_else(|| BadPicture("it has no size".into()))?;
    if pixels.len() != width * height * colors.num_components() {
        return Err(BadPicture(format!("it has no {colors:?} pixels")));
    }
    Ok((width, height, pixels))
}

/// The width and the height of a JPEG, without decoding its pixels.
pub fn jpeg_size(jpeg: &[u8]) -> Result<(usize, usize), BadPicture> {
    let mut decoder = JpegDecoder::new(ZCursor::new(jpeg));
    decoder.decode_headers().map_err(|e| BadPicture(e.to_string()))?;
    decoder.dimensions().ok_or_else(|| BadPicture("it has no size".into()))
}

/// How bright each pixel is, rows from the top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gray {
    pub width: usize,
    pub height: usize,
    levels: Vec<u8>,
}

impl Gray {
    pub fn from_jpeg(jpeg: &[u8]) -> Result<Gray, BadPicture> {
        let (width, height, levels) = decode(jpeg, ColorSpace::Luma)?;
        Ok(Gray { width, height, levels })
    }

    pub fn whole(&self) -> Area {
        Area {
            left: 0,
            top: 0,
            right: self.width,
            bottom: self.height,
        }
    }

    /// The share of the area where a picture of the same size differs by more
    /// than `by` levels, 0 to 1.
    pub fn changed(&self, other: &Gray, area: Area, by: u8) -> f64 {
        let row = |gray: &Gray, y: usize| {
            let start = y * gray.width;
            start + area.left..start + area.right
        };
        let changed: usize = (area.top..area.bottom)
            .map(|y| {
                let (ours, theirs) = (&self.levels[row(self, y)], &other.levels[row(other, y)]);
                ours.iter().zip(theirs).filter(|(a, b)| a.abs_diff(**b) > by).count()
            })
            .sum();
        changed as f64 / (area.width() * area.height()) as f64
    }

    /// The smallest area with every pixel that differs by more than `by`
    /// levels from the one in a picture of the same size.
    pub fn difference(&self, other: &Gray, by: u8) -> Option<Area> {
        let mut area: Option<Area> = None;
        let rows = self
            .levels
            .chunks_exact(self.width)
            .zip(other.levels.chunks_exact(self.width));
        for (y, (ours, theirs)) in rows.enumerate() {
            let differs = |x: &usize| ours[*x].abs_diff(theirs[*x]) > by;
            let Some(left) = (0..self.width).find(differs) else {
                continue;
            };
            let right = (left..self.width).rfind(differs).unwrap_or(left) + 1;
            let above = area.unwrap_or(Area {
                left,
                top: y,
                right,
                bottom: y,
            });
            area = Some(Area {
                left: above.left.min(left),
                top: above.top,
                right: above.right.max(right),
                bottom: y + 1,
            });
        }
        area
    }

    /// Smaller, if need be, so that the longest side has at most so many pixels.
    pub fn shrunk(self, longest: usize) -> Gray {
        let Some((width, height)) = smaller(self.width, self.height, longest) else {
            return self;
        };
        let levels = shrink::<1>(&self.levels, (self.width, self.height), (width, height));
        Gray { width, height, levels }
    }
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

    pub fn from_jpeg(jpeg: &[u8]) -> Result<Picture, BadPicture> {
        let (width, height, rgb) = decode(jpeg, ColorSpace::RGB)?;
        Ok(Picture { width, height, rgb })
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

    /// Bigger, for a model to read small text. `scale` is at least 1.
    pub fn enlarged(&self, scale: f64) -> Picture {
        let size = |n: usize| ((n as f64 * scale) as usize).max(1);
        let (width, height) = (size(self.width), size(self.height));
        let (columns, rows) = (Taps::new(self.width, width), Taps::new(self.height, height));
        let mut wide = Vec::with_capacity(width * self.height * RGB);
        for row in self.rgb.chunks_exact(self.width * RGB) {
            for x in 0..width {
                wide.extend((0..RGB).map(|c| columns.sum(x, |i| row[i * RGB + c].into())));
            }
        }
        let mut rgb = Vec::with_capacity(width * height * RGB);
        for y in 0..height {
            rgb.extend((0..width * RGB).map(|i| rows.sum(y, |row| wide[row * width * RGB + i]).round() as u8));
        }
        Picture { width, height, rgb }
    }

    /// Smaller, if need be, so that the longest side has at most so many pixels.
    pub fn shrunk(self, longest: usize) -> Picture {
        let Some((width, height)) = smaller(self.width, self.height, longest) else {
            return self;
        };
        let rgb = shrink::<RGB>(&self.rgb, (self.width, self.height), (width, height));
        Picture { width, height, rgb }
    }

    pub fn to_jpeg(&self, quality: u8) -> Vec<u8> {
        let mut out = vec![];
        let (width, height) = self.size_u16();
        Encoder::new(&mut out, quality)
            .encode(&self.rgb, width, height, ColorType::Rgb)
            .expect("the size matches the pixels and memory never fails to write");
        out
    }

    fn size_u16(&self) -> (u16, u16) {
        let side = |n: usize| u16::try_from(n).expect("a screenshot side fits a JPEG");
        (side(self.width), side(self.height))
    }

    pub fn to_png(&self) -> Vec<u8> {
        let mut out = vec![];
        let mut encoder = png::Encoder::new(&mut out, self.width as u32, self.height as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let write = |e: png::Encoder<_>| e.write_header()?.write_image_data(&self.rgb);
        write(encoder).expect("the size matches the pixels and memory never fails to write");
        out
    }
}

/// The size with this longest side. `None`: it is no longer already.
fn smaller(width: usize, height: usize, longest: usize) -> Option<(usize, usize)> {
    let old = width.max(height);
    let side = |n: usize| ((n * longest + old / 2) / old).max(1);
    (old > longest).then(|| (side(width), side(height)))
}

/// Each new pixel is the mean of the old ones it covers. A pixel has `N`
/// numbers.
fn shrink<const N: usize>(values: &[u8], old: (usize, usize), new: (usize, usize)) -> Vec<u8> {
    let columns = shares(old.0, new.0);
    let mut small = Vec::with_capacity(new.0 * new.1 * N);
    let mut sums = vec![0.0; new.0 * N];
    for row in shares(old.1, new.1) {
        sums.fill(0.0);
        for (y, height) in row {
            let line = &values[y * old.0 * N..][..old.0 * N];
            for (sums, column) in sums.chunks_exact_mut(N).zip(&columns) {
                for &(x, width) in column {
                    for (sum, value) in sums.iter_mut().zip(&line[x * N..][..N]) {
                        *sum += height * width * f32::from(*value);
                    }
                }
            }
        }
        small.extend(sums.iter().map(|sum| sum.round() as u8));
    }
    small
}

/// For each new pixel along one side, the old ones it covers and which share
/// of it each of them is.
fn shares(old: usize, new: usize) -> Vec<Vec<(usize, f32)>> {
    let covers = old as f64 / new as f64;
    let share = |i: usize| {
        let (start, end) = (i as f64 * covers, (i + 1) as f64 * covers);
        let part = move |x: usize| end.min(x as f64 + 1.0) - start.max(x as f64);
        let covered = start as usize..(end.ceil() as usize).min(old);
        covered.map(move |x| (x, (part(x) / covers) as f32)).collect()
    };
    (0..new).map(share).collect()
}

/// Bicubic interpolation (a = -0.5) along one side: for each new pixel, the
/// four old ones around it and their weights.
struct Taps(Vec<[(usize, f64); 4]>);

impl Taps {
    fn new(old: usize, new: usize) -> Taps {
        let scale = old as f64 / new as f64;
        let taps = (0..new).map(|i| {
            let at = (i as f64 + 0.5) * scale - 0.5;
            let first = at.floor() - 1.0;
            std::array::from_fn(|k| {
                let from = first + k as f64;
                (from.clamp(0.0, old as f64 - 1.0) as usize, bicubic(at - from))
            })
        });
        Taps(taps.collect())
    }

    fn sum(&self, i: usize, value: impl Fn(usize) -> f64) -> f64 {
        self.0[i]
            .iter()
            .map(|&(from, weight)| value(from) * weight)
            .sum::<f64>()
            .clamp(0.0, 255.0)
    }
}

fn bicubic(distance: f64) -> f64 {
    let d = distance.abs();
    if d < 1.0 {
        (1.5 * d - 2.5) * d * d + 1.0
    } else if d < 2.0 {
        ((-0.5 * d + 2.5) * d - 4.0) * d + 2.0
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gray by default, white inside `area`.
    fn picture(width: usize, height: usize, area: Option<Area>) -> Picture {
        let white = |x, y| area.is_some_and(|a| (a.left..a.right).contains(&x) && (a.top..a.bottom).contains(&y));
        let pixels = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        let rgb = pixels
            .flat_map(|(x, y)| [if white(x, y) { 255 } else { 90 }; RGB])
            .collect();
        Picture { width, height, rgb }
    }

    #[test]
    fn an_area_is_cut_to_the_picture() {
        let area = |x, y, w, h| Area::within(x, y, w, h, 100, 50);
        assert_eq!(
            area(-5, 40, 20, 20),
            Some(Area {
                left: 0,
                top: 40,
                right: 15,
                bottom: 50
            })
        );
        assert_eq!(area(i64::MAX, 0, i64::MAX, 1), None);
        assert_eq!(
            (area(100, 0, 5, 5), area(5, 5, 0, 5), area(-9, 0, 5, 5)),
            (None, None, None)
        );
    }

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
    fn a_crop_survives_a_jpeg() {
        let spot = Area {
            left: 16,
            top: 8,
            right: 48,
            bottom: 40,
        };
        let read = Picture::from_jpeg(&picture(64, 48, Some(spot)).to_jpeg(95)).unwrap();
        let crop = read.crop(Area {
            left: 20,
            top: 12,
            right: 40,
            bottom: 30,
        });
        assert_eq!((crop.width, crop.height, crop.rgb.len()), (20, 18, 20 * 18 * 3));
        assert!(crop.rgb.iter().all(|&v| v > 245), "{:?}", &crop.rgb[..9]);
        assert!(Picture::from_jpeg(b"not a jpeg").is_err());
    }

    #[test]
    fn the_header_is_enough_for_the_size() {
        let jpeg = picture(64, 48, None).to_jpeg(90);
        assert_eq!(jpeg_size(&jpeg), Ok((64, 48)));
        assert_eq!(jpeg_size(&jpeg[..jpeg.len() - 40]), Ok((64, 48)));
        assert!(jpeg_size(b"not a jpeg").is_err() && jpeg_size(b"").is_err());
    }

    #[test]
    fn says_how_much_of_an_area_changed() {
        let spot = Area::within(16, 8, 32, 32, 64, 48).unwrap();
        let gray = |area| Gray::from_jpeg(&picture(64, 48, area).to_jpeg(95)).unwrap();
        let (before, after) = (gray(None), gray(Some(spot)));
        let share = |area| before.changed(&after, area, 24);
        assert_eq!((before.width, before.height), (64, 48));
        assert_eq!(share(spot), 1.0);
        assert_eq!(share(Area::within(0, 0, 16, 48, 64, 48).unwrap()), 0.0);
        assert!(
            (share(before.whole()) - 1.0 / 3.0).abs() < 0.01,
            "{}",
            share(before.whole())
        );
        assert_eq!(before.changed(&before, before.whole(), 0), 0.0);
        assert!(Gray::from_jpeg(b"not a jpeg").is_err());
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

    #[test]
    fn enlarging_keeps_flat_areas_flat_and_edges_in_place() {
        let half = picture(
            10,
            4,
            Some(Area {
                left: 5,
                top: 0,
                right: 10,
                bottom: 4,
            }),
        )
        .enlarged(4.0);
        assert_eq!((half.width, half.height), (40, 16));
        let row: Vec<u8> = half.rgb.chunks(3).take(40).map(|p| p[0]).collect();
        assert!(
            row[..12].iter().all(|&v| v == 90) && row[28..].iter().all(|&v| v == 255),
            "{row:?}"
        );
        assert!(row[19] < 172 && row[20] > 172, "{row:?}");
    }

    #[test]
    fn a_smaller_copy_keeps_its_light_and_its_edges() {
        let half = |width, height| {
            let right = Area::within(width as i64 / 2, 0, width as i64, height as i64, width, height);
            picture(width, height, right)
        };
        for (from, longest, to) in [
            ((60, 40), 30, (30, 20)),
            ((60, 40), 40, (40, 27)),
            ((40, 60), 40, (27, 40)),
            ((60, 40), 60, (60, 40)),
            ((60, 40), 90, (60, 40)),
            ((60, 1), 6, (6, 1)),
        ] {
            let small = half(from.0, from.1).shrunk(longest);
            assert_eq!(
                (small.width, small.height, small.rgb.len()),
                (to.0, to.1, to.0 * to.1 * 3)
            );
            let row: Vec<u8> = small.rgb.chunks(3).take(to.0).map(|p| p[0]).collect();
            let middle = to.0 / 2;
            assert!(row[..middle].iter().all(|&v| v == 90), "{to:?}: {row:?}");
            assert!(row[to.0 - middle..].iter().all(|&v| v == 255), "{to:?}: {row:?}");
        }
        // A thin line is not skipped, wherever it falls.
        for x in 0..6 {
            let line = picture(6, 6, Area::within(x, 0, 1, 6, 6, 6)).shrunk(4);
            let light: i64 = line.rgb.chunks(3).take(4).map(|p| i64::from(p[0]) - 90).sum();
            assert!((light - 165 * 4 / 6).abs() <= 1, "{x}: {light}");
        }
    }

    #[test]
    fn says_where_two_pictures_differ() {
        let gray = |area| Gray::from_jpeg(&picture(64, 48, area).to_jpeg(95)).unwrap();
        let spot = Area::within(16, 8, 24, 32, 64, 48);
        assert_eq!(gray(None).difference(&gray(spot), 24), spot);
        assert_eq!(gray(spot).difference(&gray(None), 24), spot);
        assert_eq!(gray(spot).difference(&gray(spot), 0), None);
        let small = |area| gray(area).shrunk(8);
        assert_eq!((small(None).width, small(None).height), (8, 6));
        assert_eq!(small(None).difference(&small(spot), 24), Area::within(2, 1, 3, 4, 8, 6));
    }

    #[test]
    fn a_png_keeps_every_pixel() {
        let picture = picture(
            7,
            5,
            Some(Area {
                left: 1,
                top: 1,
                right: 3,
                bottom: 2,
            }),
        );
        let png = picture.to_png();
        let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
        let mut back = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut back).unwrap();
        assert_eq!(back, picture.rgb);
    }
}
