//! A text to read: as high as it is, up to a limit, and then it scrolls.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAutoresizingMaskOptions, NSScrollView, NSTextView, NSViewNoIntrinsicMetric};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::look;
use crate::page::Style;

const HIGHEST: f64 = 180.0;

define_class!(
    // SAFETY: only its size is another.
    #[unsafe(super(NSScrollView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Cell<f64>]
    pub struct Reading;

    impl Reading {
        #[unsafe(method(intrinsicContentSize))]
        fn size(&self) -> NSSize {
            // SAFETY: a constant of AppKit.
            NSSize::new(unsafe { NSViewNoIntrinsicMetric }, self.ivars().get())
        }
    }
);

impl Reading {
    pub fn new(room: f64, mtm: MainThreadMarker) -> Retained<Reading> {
        let reading = Reading::alloc(mtm).set_ivars(Cell::new(0.0));
        // SAFETY: `init` of an NSScrollView.
        let reading: Retained<Reading> = unsafe { msg_send![super(reading), init] };
        let text = NSTextView::initWithFrame(
            NSTextView::alloc(mtm),
            NSRect::new(NSPoint::ZERO, NSSize::new(room, 0.0)),
        );
        text.setEditable(false);
        text.setDrawsBackground(false);
        text.setFont(Some(&look::font(Style::Body)));
        text.setTextColor(Some(&look::ink(Style::Body)));
        text.setTextContainerInset(NSSize::ZERO);
        text.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        // SAFETY: the text view keeps its container.
        if let Some(container) = unsafe { text.textContainer() } {
            // Its edge is the one of the other rows.
            container.setLineFragmentPadding(0.0);
        }
        reading.setDrawsBackground(false);
        reading.setHasVerticalScroller(true);
        reading.setAutohidesScrollers(true);
        // The text takes its width from it, and is measured before it is laid out.
        reading.setFrameSize(NSSize::new(room, HIGHEST));
        reading.setDocumentView(Some(&text));
        reading
    }

    pub fn text(&self) -> Option<Retained<NSTextView>> {
        self.documentView()?.downcast().ok()
    }

    pub fn show(&self, words: &str) {
        let Some(text) = self.text() else { return };
        let goes_on = words.starts_with(&text.string().to_string());
        text.setString(&NSString::from_str(words));
        // SAFETY: the text view keeps both.
        let (manager, container) = unsafe { (text.layoutManager(), text.textContainer()) };
        if let (Some(manager), Some(container)) = (manager, container) {
            manager.ensureLayoutForTextContainer(&container);
            let height = manager.usedRectForTextContainer(&container).size.height;
            self.ivars().set(height.ceil().min(HIGHEST));
            self.invalidateIntrinsicContentSize();
        }
        if !goes_on {
            text.scrollPoint(NSPoint::ZERO);
            // One sees that there is more of it.
            self.flashScrollers();
        }
    }
}
