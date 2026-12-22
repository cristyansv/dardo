//! A layer as a picture file, without a window: to look at it, and nothing
//! of the screen gets into it.

use freefall_system::Rect;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep};
use objc2_core_foundation::CGSize;
use objc2_core_graphics::CGBitmapContextCreateImage;
use objc2_foundation::NSDictionary;
use objc2_quartz_core::CALayer;

use super::bitmap::bitmap;
use super::canvas::Canvas;
#[cfg(test)]
use super::place::rect;
use crate::colour::Colour;
use crate::geometry::Size;

impl Canvas {
    /// A wallpaper to lay the others on. It is so soft that it looks the same
    /// through glass, which cannot blur anything here. Else they lie on
    /// nothing.
    pub fn desk(self, area: Rect, is_there: bool) -> Retained<CALayer> {
        let colours = match self.look.is_dark {
            true => [0x0B1026, 0x2A1E5C, 0x6B2E6E],
            false => [0x9CC2FF, 0xC9B2F6, 0xFFCDB8],
        };
        let desk = self.gradient(
            Rect::new(0.0, 0.0, area.w, area.h),
            &colours.map(|colour| Colour::hex(colour).faded(f64::from(u8::from(is_there)))),
            (0.0, 1.0),
            (1.0, 0.0),
        );
        desk.into_super()
    }
}

/// A PNG of all in it, at that many pixels to a point. The layers are only for
/// this picture.
pub(crate) fn picture(layer: &CALayer, scale: f64) -> Vec<u8> {
    scale_shadows(layer, scale);
    let CGSize { width, height } = layer.bounds().size;
    let context = bitmap(Size::new(width, height), scale);
    layer.renderInContext(&context);
    let image = CGBitmapContextCreateImage(Some(&context)).expect("no memory for a picture");
    let image = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &image);
    // SAFETY: a PNG needs no properties.
    let file = unsafe { image.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) };
    file.expect("a picture that is no picture").to_vec()
}

/// How much of each pixel is covered by a layer on a sheet of that size, row by
/// row from the top, and how many of them there are in a row.
#[cfg(test)]
pub(crate) fn covered(layer: &CALayer, size: Size, scale: f64) -> (Vec<u8>, usize) {
    let (pixels, wide) = coloured(layer, size, scale);
    (pixels.into_iter().map(|[.., covered]| covered).collect(), wide)
}

/// The same with the colours: red, green and blue, and how much is covered.
#[cfg(test)]
pub(crate) fn coloured(layer: &CALayer, size: Size, scale: f64) -> (Vec<[u8; 4]>, usize) {
    use objc2_core_graphics::{CGBitmapContextGetBytesPerRow, CGBitmapContextGetData, CGBitmapContextGetWidth};
    let [whole, sheet] = [(); 2].map(|()| {
        let sheet = CALayer::layer();
        sheet.setFrame(rect(size.at(0.0, 0.0)));
        sheet
    });
    // A picture counts from its bottom.
    sheet.setGeometryFlipped(true);
    whole.addSublayer(&sheet);
    sheet.addSublayer(layer);
    let context = bitmap(size, scale);
    whole.renderInContext(&context);
    let (data, row) = (
        CGBitmapContextGetData(Some(&context)),
        CGBitmapContextGetBytesPerRow(Some(&context)),
    );
    let (wide, high) = (
        CGBitmapContextGetWidth(Some(&context)),
        (size.h * scale).round() as usize,
    );
    // SAFETY: the memory is that of the bitmap as long as that lives, and has
    // four bytes for each pixel.
    let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), row * high) };
    let pixels = bytes.chunks(row).flat_map(|row| row[..4 * wide].as_chunks().0);
    (pixels.copied().collect(), wide)
}

/// Core Graphics scales all but the shadows. The screen scales them too.
fn scale_shadows(layer: &CALayer, scale: f64) {
    let CGSize { width, height } = layer.shadowOffset();
    layer.setShadowOffset(CGSize::new(width * scale, height * scale));
    layer.setShadowRadius(layer.shadowRadius() * scale);
    // SAFETY: nobody else changes the layers of a picture.
    let parts = unsafe { layer.sublayers() };
    for part in parts.iter().flatten() {
        scale_shadows(&part, scale);
    }
}
