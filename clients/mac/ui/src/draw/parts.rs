//! What has several colours: a bar of parts, and words.

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityImageRole, NSBezierPath, NSFontAttributeName, NSForegroundColorAttributeName,
    NSView,
};
use objc2_foundation::{
    NSAttributedString, NSAttributedStringKey, NSDictionary, NSMutableAttributedString, NSPoint, NSRect, NSSize,
    NSString,
};

use super::look;
use crate::page::{Paint, Style};

const HEIGHT: f64 = 8.0;
const ROUND: f64 = 2.0;

define_class!(
    // SAFETY: a view that draws itself.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = RefCell<Vec<(Paint, f64)>>]
    pub struct Parts;

    impl Parts {
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let area = self.bounds();
            let bottom = (area.size.height - HEIGHT) / 2.0;
            let mut left = 0.0;
            for (paint, share) in &*self.ivars().borrow() {
                let width = share * area.size.width;
                let part = NSRect::new(NSPoint::new(left, bottom), NSSize::new(width, HEIGHT));
                look::paint(*paint).setFill();
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(part, ROUND, ROUND).fill();
                left += width;
            }
        }
    }
);

impl Parts {
    pub fn new(mtm: MainThreadMarker) -> Retained<Parts> {
        let bar = Parts::alloc(mtm).set_ivars(RefCell::default());
        // SAFETY: `init` of an NSView.
        let bar: Retained<Parts> = unsafe { msg_send![super(bar), init] };
        bar.setAccessibilityElement(true);
        // SAFETY: a constant of AppKit.
        bar.setAccessibilityRole(Some(unsafe { NSAccessibilityImageRole }));
        bar
    }

    pub fn show(&self, parts: &[(Paint, f64)]) {
        *self.ivars().borrow_mut() = parts.into();
        self.setNeedsDisplay(true);
    }
}

pub fn painted(words: &[(Paint, String)]) -> Retained<NSAttributedString> {
    let font = look::font(Style::Label);
    // SAFETY: constants of AppKit.
    let names: [&NSAttributedStringKey; 2] = unsafe { [NSFontAttributeName, NSForegroundColorAttributeName] };
    let all = NSMutableAttributedString::new();
    for (paint, words) in words {
        let color = look::paint(*paint);
        let looks: [&AnyObject; 2] = [&font, &color];
        let looks = NSDictionary::from_slices(&names, &looks);
        let words = NSString::from_str(words);
        // SAFETY: the values are what these names ask for.
        let words =
            unsafe { NSAttributedString::initWithString_attributes(NSAttributedString::alloc(), &words, Some(&looks)) };
        all.appendAttributedString(&words);
    }
    Retained::into_super(all)
}
