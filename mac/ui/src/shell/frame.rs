//! A window that is there until the app ends, and only closes meanwhile.

use std::cell::Cell;
use std::time::Instant;

use objc2::rc::Retained;
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSBackingStoreType, NSPopoverDelegate, NSWindow, NSWindowDelegate, NSWindowStyleMask};
use objc2_foundation::{NSNotification, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};

use super::Moved;

pub struct Ivars {
    is_open: Cell<bool>,
    closed: Cell<Option<Instant>>,
    /// It is gone as soon as the user is elsewhere.
    is_fleeting: bool,
    moved: Moved,
}

define_class!(
    /// Knows whether a window, or a popover, is open.
    // SAFETY: NSObject asks nothing of its subclasses.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    pub struct Watcher;

    unsafe impl NSObjectProtocol for Watcher {}

    unsafe impl NSWindowDelegate for Watcher {
        #[unsafe(method(windowWillClose:))]
        fn window_closes(&self, _: &NSNotification) {
            self.closes();
        }

        #[unsafe(method(windowDidResignKey:))]
        fn is_left(&self, news: &NSNotification) {
            let window = news.object().and_then(|window| window.downcast::<NSWindow>().ok());
            if let (true, Some(window)) = (self.ivars().is_fleeting, window) {
                window.close();
                self.closes();
            }
        }
    }

    unsafe impl NSPopoverDelegate for Watcher {
        #[unsafe(method(popoverDidClose:))]
        fn popover_closed(&self, _: &NSNotification) {
            self.closes();
        }
    }
);

impl Watcher {
    pub fn new(is_fleeting: bool, moved: Moved, mtm: MainThreadMarker) -> Retained<Watcher> {
        let watcher = Watcher::alloc(mtm).set_ivars(Ivars {
            is_open: Cell::new(false),
            closed: Cell::new(None),
            is_fleeting,
            moved,
        });
        // SAFETY: `init` of an NSObject.
        unsafe { msg_send![super(watcher), init] }
    }

    pub fn is_open(&self) -> bool {
        self.ivars().is_open.get()
    }

    pub fn opens(&self) {
        self.ivars().is_open.set(true);
    }

    /// AppKit says it only of a window that was on the screen.
    pub fn closes(&self) {
        if self.ivars().is_open.replace(false) {
            self.ivars().closed.set(Some(Instant::now()));
            (self.ivars().moved)();
        }
    }

    /// The last time. `None`: it never was open.
    pub fn closed(&self) -> Option<Instant> {
        self.ivars().closed.get()
    }
}

pub struct Frame {
    pub window: Retained<NSWindow>,
    watcher: Retained<Watcher>,
}

impl Frame {
    /// In the middle of the screen.
    pub fn new(title: &str, size: NSSize, moved: Moved, mtm: MainThreadMarker) -> Frame {
        // SAFETY: an ordinary window, which `Retained` releases, and not the
        // one who closes it.
        let window = unsafe {
            let window = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::ZERO, size),
                NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
                NSBackingStoreType::Buffered,
                true,
            );
            window.setReleasedWhenClosed(false);
            window
        };
        window.setTitle(&NSString::from_str(title));
        window.center();
        let watcher = Watcher::new(false, moved, mtm);
        window.setDelegate(Some(ProtocolObject::from_ref(&*watcher)));
        Frame { window, watcher }
    }

    pub fn is_open(&self) -> bool {
        self.watcher.is_open()
    }

    /// Somebody puts it to the front now.
    pub fn opens(&self) {
        self.watcher.opens();
    }

    pub fn close(&self) {
        self.window.close();
        self.watcher.closes();
    }
}
