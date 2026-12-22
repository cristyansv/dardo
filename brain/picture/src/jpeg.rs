//! Pictures as files.

use jpeg_encoder::{ColorType, Encoder};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;

use crate::{BadPicture, Picture};

/// The width, the height and the pixels.
pub(crate) fn decode(jpeg: &[u8], colors: ColorSpace) -> Result<(usize, usize, Vec<u8>), BadPicture> {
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

impl Picture {
    pub fn from_jpeg(jpeg: &[u8]) -> Result<Picture, BadPicture> {
        let (width, height, rgb) = decode(jpeg, ColorSpace::RGB)?;
        Ok(Picture { width, height, rgb })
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Area;
    use crate::testing::picture;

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
