//! Memory to paint in, as the screen takes it.

use std::ptr::null_mut;

use objc2_core_foundation::CFRetained;
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImageAlphaInfo, CGImageByteOrderInfo, kCGColorSpaceSRGB,
};

use crate::geometry::Size;

/// Clear, and in points: `scale` says how many pixels one has. It counts from
/// its bottom.
pub(crate) fn bitmap(size: Size, scale: f64) -> CFRetained<CGContext> {
    let pixels = |points: f64| ((points * scale).round() as usize).max(1);
    let kind = CGImageAlphaInfo::PremultipliedFirst.0 | CGImageByteOrderInfo::Order32Little.0;
    // SAFETY: Core Graphics makes and keeps the memory, and the name is a
    // constant of it.
    let context = unsafe {
        let space = CGColorSpace::with_name(Some(kCGColorSpaceSRGB));
        CGBitmapContextCreate(null_mut(), pixels(size.w), pixels(size.h), 8, 0, space.as_deref(), kind)
    };
    let context = context.expect("no memory for a picture");
    CGContext::scale_ctm(Some(&context), scale, scale);
    context
}
