//! A layer as a picture file, without a window: to look at it, and nothing
//! of the screen gets into it.

use std::ptr::null_mut;

use freefall_system::Rect;
use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep};
use objc2_core_foundation::CGSize;
use objc2_core_graphics::{
    CGBitmapContextCreate, CGBitmapContextCreateImage, CGColorSpace, CGContext, CGImageAlphaInfo, kCGColorSpaceSRGB,
};
use objc2_foundation::NSDictionary;
use objc2_quartz_core::CALayer;

use super::canvas::Canvas;
use crate::colour::Colour;

impl Canvas {
    /// A wallpaper to lay the others on. It is so soft that it looks the same
    /// through glass, which cannot blur anything here.
    pub fn desk(self, area: Rect) -> Retained<CALayer> {
        let colours = match self.look.is_dark {
            true => [0x0B1026, 0x2A1E5C, 0x6B2E6E],
            false => [0x9CC2FF, 0xC9B2F6, 0xFFCDB8],
        };
        let desk = self.gradient(
            Rect::new(0.0, 0.0, area.w, area.h),
            &colours.map(Colour::hex),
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
    let size = layer.bounds().size;
    // SAFETY: Core Graphics makes and keeps the memory of the picture, and the
    // name is a constant of it.
    let context = unsafe {
        let space = CGColorSpace::with_name(Some(kCGColorSpaceSRGB));
        let (w, h) = ((size.width * scale) as usize, (size.height * scale) as usize);
        CGBitmapContextCreate(
            null_mut(),
            w,
            h,
            8,
            0,
            space.as_deref(),
            CGImageAlphaInfo::PremultipliedLast.0,
        )
    };
    let context = context.expect("no memory for a picture");
    CGContext::scale_ctm(Some(&context), scale, scale);
    layer.renderInContext(&context);
    let image = CGBitmapContextCreateImage(Some(&context)).expect("no memory for a picture");
    let image = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &image);
    // SAFETY: a PNG needs no properties.
    let file = unsafe { image.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) };
    file.expect("a picture that is no picture").to_vec()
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
