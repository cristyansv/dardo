//! What of a window of this program gets what is typed, as AppKit says. The
//! window is never shown.
//!
//! `cargo test -p freefall-hands --test frames`

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    use std::thread;
    use std::time::Duration;

    use freefall_hands::{Focus, Frames, MacFrames};
    use objc2::{MainThreadMarker, MainThreadOnly};
    use objc2_app_kit::{
        NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSFloatingWindowLevel, NSResponder,
        NSTextField, NSTextView, NSWindow, NSWindowStyleMask,
    };
    use objc2_foundation::{NSDate, NSPoint, NSRect, NSRunLoop, NSSize, ns_string};

    let main = MainThreadMarker::new().expect("a program begins on its main thread");
    let app = NSApplication::sharedApplication(main);
    app.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
    let area = NSRect::new(NSPoint::ZERO, NSSize::new(200.0, 100.0));
    let (titled, buffered) = (NSWindowStyleMask::Titled, NSBackingStoreType::Buffered);
    // SAFETY: `init` of a window, and AppKit does not free it when it closes.
    let window = unsafe {
        let window = NSWindow::alloc(main);
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(window, area, titled, buffered, true);
        window.setReleasedWhenClosed(false);
        window
    };
    let field = NSTextField::textFieldWithString(ns_string!("A word"), main);
    let text = NSTextView::initWithFrame(NSTextView::alloc(main), area);
    text.setEditable(false);
    let content = window.contentView().unwrap();
    content.addSubview(&field);
    content.addSubview(&text);

    let has = |first: Option<&NSResponder>| {
        assert!(window.makeFirstResponder(first));
        Focus::of(Some(&window))
    };
    assert_eq!(has(None), Focus::Window, "nothing in it has them");
    assert_eq!(has(Some(&text)), Focus::Window, "it can only be copied");
    assert_eq!(has(Some(&field)), Focus::Field);
    window.setLevel(NSFloatingWindowLevel);
    assert_eq!(has(Some(&field)), Focus::Elsewhere, "the box of the menu");
    window.setLevel(0);

    // The hands ask from a thread of their own.
    let asked = thread::spawn(|| {
        MacFrames.step_aside();
        MacFrames.focus()
    });
    while !asked.is_finished() {
        NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(
            Duration::from_millis(20).as_secs_f64(),
        ));
    }
    assert_eq!(asked.join().unwrap(), Focus::Nothing, "no window here is shown");
    assert!(!window.isVisible(), "what is closed stays closed");
    println!("who gets the keys of Freefall itself: ok");
}
