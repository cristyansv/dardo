//! A picture as a text, for where AppKit takes nothing else.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2_app_kit::{NSAttributedStringAttachmentConveniences, NSImage, NSTextAttachment};
use objc2_foundation::{NSAttributedString, NSPoint, NSRect, NSSize};

/// `down`: how far it goes under the line that letters stand on. It is drawn
/// again when a window gets dark, or light.
pub fn pictured(size: NSSize, down: f64, draw: impl Fn(NSRect) + 'static) -> Retained<NSAttributedString> {
    let draw = RcBlock::new(move |area: NSRect| {
        draw(area);
        true.into()
    });
    let picture = NSTextAttachment::new();
    picture.setImage(Some(&NSImage::imageWithSize_flipped_drawingHandler(size, true, &draw)));
    picture.setBounds(NSRect::new(NSPoint::new(0.0, -down), size));
    NSAttributedString::attributedStringWithAttachment(&picture)
}
