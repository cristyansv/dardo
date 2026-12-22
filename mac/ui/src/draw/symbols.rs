//! Apple's symbols, in a colour of ours.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSCompositingOperation, NSFontWeightMedium, NSImage, NSImageSymbolConfiguration, NSRectFillUsingOperation,
};
use objc2_foundation::{NSRect, NSString};

use super::look::Shade;
use super::shapes;

/// `points`: as large as letters of that size.
pub fn symbol(name: &str, points: f64) -> Option<Retained<NSImage>> {
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None)?;
    // SAFETY: a constant of AppKit.
    let weight = unsafe { NSFontWeightMedium };
    let look = NSImageSymbolConfiguration::configurationWithPointSize_weight(points, weight);
    image.imageWithSymbolConfiguration(&look)
}

/// In the middle of an area.
pub fn put(symbol: &Retained<NSImage>, ink: Shade, area: NSRect) {
    let size = symbol.size();
    let middle = area.mid();
    let place = shapes::area(
        middle.x - size.width / 2.0,
        middle.y - size.height / 2.0,
        size.width,
        size.height,
    );
    let symbol = symbol.clone();
    let draw = RcBlock::new(move |area: NSRect| {
        symbol.drawInRect(area);
        ink.color().set();
        NSRectFillUsingOperation(area, NSCompositingOperation::SourceIn);
        true.into()
    });
    NSImage::imageWithSize_flipped_drawingHandler(size, false, &draw).drawInRect(place);
}
