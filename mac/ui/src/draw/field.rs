//! A place to write in: AppKit's own, with nothing around it.

use block2::RcBlock;
use freefall_stage::{letters_as_they_are, spoken};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAttributedStringAttachmentConveniences, NSColor, NSFocusRingType, NSImage, NSTextAttachment,
    NSTextField, NSTextFieldDelegate, NSTextView, NSView,
};
use objc2_foundation::{NSAttributedString, NSNotification, NSPoint, NSRect, NSString};

use super::look::{INK, PALE, Theme, lit};
use super::well::Well;
use super::words::Setting;
use crate::page::Style;

define_class!(
    /// It lights the well that it is in while it has the keyboard.
    // SAFETY: it calls the original of all methods it changes.
    #[unsafe(super(NSTextField))]
    #[thread_kind = MainThreadOnly]
    struct Field;

    impl Field {
        #[unsafe(method(becomeFirstResponder))]
        fn is_written_in(&self) -> bool {
            // SAFETY: with what it was called with.
            let is: bool = unsafe { msg_send![super(self), becomeFirstResponder] };
            light(self, is);
            is
        }

        #[unsafe(method(textDidEndEditing:))]
        fn is_left(&self, news: &NSNotification) {
            // SAFETY: with what it was called with.
            let () = unsafe { msg_send![super(self), textDidEndEditing: news] };
            light(self, false);
        }

        #[unsafe(method(drawRect:))]
        fn draw(&self, dirty: NSRect) {
            letters_as_they_are();
            // SAFETY: with what it was called with.
            unsafe { msg_send![super(self), drawRect: dirty] }
        }
    }
);

define_class!(
    /// Whoever writes in a field of a window writes in this, over the field.
    // SAFETY: it calls the original of the method it changes, and says another
    // colour.
    #[unsafe(super(NSTextView))]
    #[thread_kind = MainThreadOnly]
    struct Editor;

    impl Editor {
        #[unsafe(method(drawRect:))]
        fn draw(&self, dirty: NSRect) {
            letters_as_they_are();
            // SAFETY: with what it was called with.
            unsafe { msg_send![super(self), drawRect: dirty] }
        }

        #[unsafe(method_id(insertionPointColor))]
        fn caret(&self) -> Retained<NSColor> {
            lit()[1].color()
        }
    }
);

/// For all fields of a window.
pub fn editor(mtm: MainThreadMarker) -> Retained<NSTextView> {
    // SAFETY: `init` of an NSTextView.
    let editor: Retained<Editor> = unsafe { msg_send![Editor::alloc(mtm), init] };
    editor.setFieldEditor(true);
    editor.into_super()
}

fn light(field: &NSView, is_lit: bool) {
    // SAFETY: nobody takes them away while this looks at them.
    let mut around = unsafe { field.superview() };
    while let Some(view) = around {
        if let Some(well) = view.downcast_ref::<Well>() {
            return well.light(is_lit);
        }
        // SAFETY: as above.
        around = unsafe { view.superview() };
    }
}

pub fn make(tells: &ProtocolObject<dyn NSTextFieldDelegate>, mtm: MainThreadMarker) -> Retained<NSTextField> {
    // SAFETY: `init` of an NSTextField.
    let field: Retained<Field> = unsafe { msg_send![Field::alloc(mtm), init] };
    field.setBezeled(false);
    field.setDrawsBackground(false);
    field.setFocusRingType(NSFocusRingType::None);
    field.setUsesSingleLineMode(true);
    if let Some(cell) = field.cell() {
        cell.setScrollable(true);
    }
    field.setTextColor(Some(&INK.color()));
    field.setFont(Some(&setting().font()));
    // SAFETY: whoever has the field has whom it tells, too.
    unsafe { field.setDelegate(Some(tells)) };
    field.into_super()
}

/// `hint`: there while it is empty.
pub fn show(field: &NSTextField, text: &str, hint: &str) {
    if field.stringValue().to_string() != text {
        field.setStringValue(&NSString::from_str(text));
    }
    field.setPlaceholderAttributedString(Some(&pictured(hint, Theme::of(field))));
    field.setAccessibilityPlaceholderValue(Some(&NSString::from_str(&spoken(hint))));
}

/// AppKit puts it where the first letter will be, and knows no caps for keys:
/// it is a picture that stands on the line.
fn pictured(hint: &str, theme: Theme) -> Retained<NSAttributedString> {
    let text = setting().inked(PALE).text(hint, f64::from(u16::MAX), theme);
    let (size, down) = (text.size(), text.size().height - text.base());
    let draw = RcBlock::new(move |area: NSRect| {
        text.paint(area.origin);
        true.into()
    });
    let picture = NSTextAttachment::new();
    picture.setImage(Some(&NSImage::imageWithSize_flipped_drawingHandler(size, true, &draw)));
    picture.setBounds(NSRect::new(NSPoint::new(0.0, -down), size));
    NSAttributedString::attributedStringWithAttachment(&picture)
}

fn setting() -> Setting {
    Setting::of(Style::Body)
}
