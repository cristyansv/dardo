//! What AppKit says of the windows here.

use objc2::rc::{Retained, autoreleasepool};
use objc2::{MainThreadMarker, Message};
use objc2_app_kit::{NSAccessibility, NSAccessibilityElement, NSApplication, NSTextView, NSView, NSWindow};

/// All of the app that nobody has closed.
pub fn windows(marker: MainThreadMarker) -> Vec<Retained<NSWindow>> {
    // The list holds them: it has to go for the closed ones to go.
    autoreleasepool(|_| NSApplication::sharedApplication(marker).windows().to_vec())
}

pub fn parts_of(whole: &(impl NSAccessibility + Message)) -> Vec<Retained<NSAccessibilityElement>> {
    let parts = whole
        .accessibilityChildren()
        .map(|parts| parts.to_vec())
        .unwrap_or_default();
    parts.into_iter().map(|part| part.downcast().unwrap()).collect()
}

pub fn words(part: &NSAccessibilityElement) -> String {
    part.accessibilityLabel().unwrap().to_string()
}

pub fn text_in(view: &NSView) -> Option<Retained<NSTextView>> {
    let parts = view.subviews().to_vec();
    parts.into_iter().find_map(|part| {
        let inside = text_in(&part);
        inside.or_else(|| part.downcast().ok())
    })
}
