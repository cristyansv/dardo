//! A picture as a JPEG. ScreenCaptureKit already gives the colours a JPEG has
//! (BT.601, one for every two by two pixels), so nothing is converted: the
//! rows go into the encoder as they are, painted.

use jpeg_encoder::{Encoder, ImageBuffer, JpegColorType, SamplingFactor};

use crate::pixels::Painted;

/// `quality`: 1 to 100, as libjpeg counts. `None`: no JPEG is that large.
pub(crate) fn encode(picture: &Painted, quality: u8) -> Option<Vec<u8>> {
    let rows = Rows {
        width: picture.width().try_into().ok()?,
        height: picture.height().try_into().ok()?,
        picture,
    };
    let mut jpeg = Vec::new();
    let mut encoder = Encoder::new(&mut jpeg, quality);
    encoder.set_sampling_factor(SamplingFactor::F_2_2);
    encoder.encode_image(rows).ok()?;
    Some(jpeg)
}

struct Rows<'a, 'b> {
    picture: &'a Painted<'b>,
    width: u16,
    height: u16,
}

impl ImageBuffer for Rows<'_, '_> {
    fn get_jpeg_color_type(&self) -> JpegColorType {
        JpegColorType::Ycbcr
    }

    fn width(&self) -> u16 {
        self.width
    }

    fn height(&self) -> u16 {
        self.height
    }

    fn fill_buffers(&self, y: u16, buffers: &mut [Vec<u8>; 4]) {
        let [light, blue, red, _] = buffers;
        self.picture.light(y.into(), light);
        self.picture.colours(y.into(), blue, red);
    }
}

#[cfg(test)]
mod tests {
    use freefall_picture::Picture;
    use freefall_system::{Mapping, Rect};

    use super::*;
    use crate::pixels::testing::Drawing;
    use crate::pixels::{Cover, windows_in};

    const WINDOW: Rect = Rect::new(1052.0, 670.0, 420.0, 272.0);
    const CROP: Mapping = Mapping {
        width: 872,
        height: 576,
        display: 1,
        area: Rect::new(1044.0, 662.0, 436.0, 288.0),
    };
    const WHOLE: Mapping = Mapping {
        width: 1280,
        height: 831,
        display: 1,
        area: Rect::new(0.0, 0.0, 1512.0, 982.0),
    };

    /// A dark window with a light edge and a white line of text, and around it
    /// all that must not leave: its shadow, the pointer, other windows.
    fn scene(picture: Mapping) -> Drawing {
        let window = windows_in(&[WINDOW], picture)[0];
        let (right, bottom) = (window.x + window.w, window.y + window.h);
        Drawing::new(picture.width as usize, picture.height as usize, |x, y| {
            let inside = (window.x..right).contains(&x) && (window.y..bottom).contains(&y);
            let edge = x == window.x || x == right - 1 || y == window.y || y == bottom - 1;
            let text = (window.y + 40..window.y + 60).contains(&y) && (window.x + 40..window.x + 200).contains(&x);
            match inside {
                true if edge => 120,
                true if text => 235,
                true => 35,
                false if (right..right + 20).contains(&x) => 250,
                false => 220,
            }
        })
    }

    /// The JPEG as somebody else reads it: how bright each pixel is.
    fn seen(
        drawing: &Drawing,
        picture: Mapping,
        windows: &[Rect],
        secrets: &[Rect],
    ) -> impl Fn(usize, usize) -> u32 + use<> {
        let cover = Cover::new(picture, Some(windows), secrets);
        let jpeg = encode(&Painted::new(drawing.planes(), &cover).unwrap(), 91).unwrap();
        let read = Picture::from_jpeg(&jpeg).unwrap();
        assert_eq!((read.width, read.height), (drawing.width, drawing.height));
        move |x, y| {
            let pixel = &read.rgb[(y * read.width + x) * 3..][..3];
            pixel.iter().map(|level| u32::from(*level)).sum::<u32>() / 3
        }
    }

    #[test]
    fn only_the_window_is_left_of_everything_around_it() {
        for picture in [CROP, WHOLE] {
            let window = windows_in(&[WINDOW], picture)[0];
            let light = seen(&scene(picture), picture, &[WINDOW], &[]);
            for y in 0..picture.height as usize {
                for x in 0..picture.width as usize {
                    let near = (window.x - 1..=window.x + window.w).contains(&x)
                        && (window.y - 1..=window.y + window.h).contains(&y);
                    assert!(near || light(x, y) <= 40, "light at {x}, {y}");
                }
            }
            assert!(light(window.x + 100, window.y + 50) > 180, "its own text is there");
        }
    }

    #[test]
    fn a_password_is_not_in_the_jpeg() {
        let text = Rect::new(1052.0 + 20.0, 670.0 + 20.0, 80.0, 10.0);
        let light = seen(&scene(CROP), CROP, &[WINDOW], &[text]);
        for y in 56..76 {
            for x in 56..216 {
                assert!(light(x, y) <= 40, "light at {x}, {y}");
            }
        }
    }

    #[test]
    fn the_colours_are_those_of_the_screen() {
        let grey = Drawing::new(64, 48, |_, _| 128);
        let whole = Mapping {
            width: 64,
            height: 48,
            display: 1,
            area: Rect::new(0.0, 0.0, 64.0, 48.0),
        };
        let cover = Cover::new(whole, None, &[]);
        let jpeg = encode(&Painted::new(grey.planes(), &cover).unwrap(), 91).unwrap();
        // Grey of that light, with less blue and more red.
        let pixel = &Picture::from_jpeg(&jpeg).unwrap().rgb[..3];
        for (level, expected) in pixel.iter().zip([173, 118, 61]) {
            assert!(level.abs_diff(expected) <= 3, "{pixel:?}");
        }
    }

    #[test]
    fn no_jpeg_is_that_large() {
        let wide = Drawing::blank(70_000, 2);
        let mapping = Mapping {
            width: 70_000,
            height: 2,
            ..WHOLE
        };
        let cover = Cover::new(mapping, None, &[]);
        assert!(encode(&Painted::new(wide.planes(), &cover).unwrap(), 91).is_none());
    }
}
