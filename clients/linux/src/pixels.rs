//! The pixels X11 and PipeWire hand over, as they are laid out there.

use freefall_picture::Picture;

/// How one pixel is laid out in the source image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelFormat {
    /// 24 or 32 (X11 depth 24 and 32 visuals use 32; some servers pack 24).
    pub bits_per_pixel: u8,
    pub red_mask: u32,
    pub green_mask: u32,
    pub blue_mask: u32,
    /// Image byte order: true for LSBFirst (little endian).
    pub lsb_first: bool,
}

impl PixelFormat {
    /// The common X11 TrueColor layout on little-endian machines (BGRX bytes).
    pub const BGRX: PixelFormat = PixelFormat {
        bits_per_pixel: 32,
        red_mask: 0x00ff_0000,
        green_mask: 0x0000_ff00,
        blue_mask: 0x0000_00ff,
        lsb_first: true,
    };
    /// PipeWire `RGBx` / `RGBA` (bytes R, G, B, X).
    pub const RGBX: PixelFormat = PixelFormat {
        bits_per_pixel: 32,
        red_mask: 0x0000_00ff,
        green_mask: 0x0000_ff00,
        blue_mask: 0x00ff_0000,
        lsb_first: true,
    };

    /// An image whose rows begin every `stride` bytes.
    pub fn read(self, [width, height]: [u32; 2], stride: usize, rows: &[u8]) -> Result<Picture, String> {
        let (width, height) = (width as usize, height as usize);
        let picture = match self {
            // Nearly all there is, and their colors need no masks.
            PixelFormat::BGRX => Picture::from_rows(width, height, stride, rows, |[b, g, r, _]| [*r, *g, *b]),
            PixelFormat::RGBX => Picture::from_rows(width, height, stride, rows, |[r, g, b, _]| [*r, *g, *b]),
            PixelFormat { bits_per_pixel: 32, .. } => {
                Picture::from_rows(width, height, stride, rows, |pixel: &[u8; 4]| self.color(pixel))
            }
            PixelFormat { bits_per_pixel: 24, .. } => {
                Picture::from_rows(width, height, stride, rows, |pixel: &[u8; 3]| self.color(pixel))
            }
            PixelFormat { bits_per_pixel, .. } => return Err(format!("unsupported pixel size: {bits_per_pixel} bits")),
        };
        picture.map_err(|why| why.to_string())
    }

    /// Red, green and blue of a pixel.
    fn color(&self, pixel: &[u8]) -> [u8; 3] {
        let shift_in = |word: u32, byte: &u8| word << 8 | u32::from(*byte);
        let word = match self.lsb_first {
            true => pixel.iter().rev().fold(0, shift_in),
            false => pixel.iter().fold(0, shift_in),
        };
        [self.red_mask, self.green_mask, self.blue_mask].map(|mask| channel(word, mask))
    }
}

fn channel(pixel: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let bits = (mask >> shift).count_ones();
    let v = (pixel & mask) >> shift;
    if bits >= 8 {
        (v >> (bits - 8)) as u8
    } else {
        ((v * 255) / ((1 << bits) - 1)) as u8
    }
}

/// X11 scanline length in bytes for a ZPixmap row.
pub fn x11_stride(width: u32, bits_per_pixel: u8, scanline_pad: u8) -> usize {
    let bits = width as usize * bits_per_pixel as usize;
    let pad = scanline_pad.max(8) as usize;
    bits.div_ceil(pad) * pad / 8
}

#[cfg(test)]
mod tests {
    use super::*;

    const RGB565: PixelFormat = PixelFormat {
        bits_per_pixel: 32,
        red_mask: 0xf800,
        green_mask: 0x07e0,
        blue_mask: 0x001f,
        lsb_first: true,
    };

    #[test]
    fn every_layout_is_read_as_red_green_and_blue() {
        let packed = PixelFormat {
            bits_per_pixel: 24,
            ..PixelFormat::BGRX
        };
        let big_endian = PixelFormat {
            lsb_first: false,
            ..PixelFormat::BGRX
        };
        for (format, rows, colors) in [
            (PixelFormat::BGRX, &[3, 2, 1, 9, 6, 5, 4, 9][..], [1, 2, 3, 4, 5, 6]),
            (PixelFormat::RGBX, &[1, 2, 3, 9, 4, 5, 6, 9], [1, 2, 3, 4, 5, 6]),
            (big_endian, &[9, 1, 2, 3, 9, 4, 5, 6], [1, 2, 3, 4, 5, 6]),
            (packed, &[3, 2, 1, 6, 5, 4], [1, 2, 3, 4, 5, 6]),
            (
                RGB565,
                &[0xff, 0xff, 0, 0, 0x00, 0xf8, 0, 0],
                [255, 255, 255, 255, 0, 0],
            ),
        ] {
            assert_eq!(format.read([2, 1], rows.len(), rows).unwrap().rgb, colors, "{format:?}");
        }
    }

    #[test]
    fn what_is_between_two_rows_is_left_out() {
        let rows = [3, 2, 1, 9, 77, 77, 6, 5, 4, 9];
        let picture = PixelFormat::BGRX.read([1, 2], 6, &rows).unwrap();
        assert_eq!(
            (picture.width, picture.height, picture.rgb),
            (1, 2, vec![1, 2, 3, 4, 5, 6])
        );
        assert!(PixelFormat::BGRX.read([1, 3], 6, &rows).is_err());
        let small = PixelFormat {
            bits_per_pixel: 16,
            ..PixelFormat::BGRX
        };
        assert!(small.read([1, 1], 6, &rows).is_err());
    }

    #[test]
    fn a_row_of_x11_ends_where_the_server_says() {
        assert_eq!(x11_stride(3, 32, 32), 12);
        assert_eq!(x11_stride(3, 24, 32), 12);
        assert_eq!(x11_stride(3, 24, 8), 9);
    }
}
