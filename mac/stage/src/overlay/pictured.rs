//! A view as a layer, for a picture that no window has shown.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSBackingStoreType, NSBitmapImageRep, NSDeviceRGBColorSpace, NSView, NSWindow, NSWindowStyleMask};
use objc2_quartz_core::CALayer;

use crate::geometry::Size;
use crate::paint::{Canvas, rect};

/// A view is only painted in a window. This one is never shown.
pub(super) fn windowed(main: MainThreadMarker, view: &NSView, size: Size) -> Retained<NSWindow> {
    // SAFETY: a window that is not released when it closes belongs to who
    // holds it.
    let window = unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(main),
            rect(size.at(0.0, 0.0)),
            NSWindowStyleMask::Borderless,
            NSBackingStoreType::Buffered,
            false,
        );
        window.setReleasedWhenClosed(false);
        window
    };
    window.setContentView(Some(view));
    window
}

/// At the bottom of whatever it is put on.
pub(super) fn pictured(view: &NSView, canvas: Canvas) -> Retained<CALayer> {
    let area = view.bounds();
    let [wide, high] = [area.size.width, area.size.height].map(|points| (canvas.scale * points) as isize);
    // SAFETY: a bitmap is made with these.
    let bitmap = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), std::ptr::null_mut(), wide, high, 8, 4, true, false, NSDeviceRGBColorSpace, 0, 0,
        )
    };
    let bitmap = bitmap.expect("no memory for a picture");
    bitmap.setSize(area.size);
    view.cacheDisplayInRect_toBitmapImageRep(area, &bitmap);
    let image = bitmap.CGImage().expect("a picture that is no picture");
    let layer = canvas.group();
    layer.setFrame(rect(Size::new(area.size.width, area.size.height).at(0.0, 0.0)));
    let image: &AnyObject = (*image).as_ref();
    // SAFETY: an image can be the contents of a layer.
    unsafe { layer.setContents(Some(image)) };
    layer
}
