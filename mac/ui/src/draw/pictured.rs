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

#[cfg(test)]
mod tests {
    use objc2_app_kit::{NSAttributedStringNSStringDrawing as _, NSBitmapImageRep};

    use super::super::look::KNOB;
    use super::super::shapes::{capsule, cast, within};
    use super::*;

    #[test]
    fn a_shadow_falls_down_also_in_a_picture_that_is_a_text() {
        let size = NSSize::new(40.0, 40.0);
        let text = pictured(size, 0.0, move |all| {
            cast(within(all, 12.0), capsule, KNOB, 0.0, 4.0);
        });
        let draw = RcBlock::new(move |_: NSRect| {
            text.drawAtPoint(NSPoint::ZERO);
            true.into()
        });
        let picture = NSImage::imageWithSize_flipped_drawingHandler(size, false, &draw);
        let picture = NSBitmapImageRep::imageRepWithData(&picture.TIFFRepresentation().unwrap()).unwrap();
        let ink = |y: isize| picture.colorAtX_y(20, y).unwrap().alphaComponent();
        let lines: Vec<isize> = (0..40).filter(|y| ink(*y) > 0.5).collect();
        assert!(lines.len() == 4 && lines.iter().all(|y| *y > 20), "{lines:?}");
    }
}
