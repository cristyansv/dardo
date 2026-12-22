//! The box: it hangs from the icon in the menu bar, or floats under the menu
//! bar when nobody can see the icon.

use std::cell::Cell;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSFloatingWindowLevel, NSPanel, NSPopover, NSPopoverBehavior, NSTextInputClient, NSTextView,
    NSView, NSViewController, NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{NSPoint, NSRect, NSRectEdge, NSSize, ns_string};

use super::Moved;
use super::frame::Watcher;
use crate::draw::{Act, Sheet};
use crate::page::Page;
use crate::place::Display;

const WIDTH: f64 = 360.0;
/// As long as a click takes.
const CLICK: Duration = Duration::from_millis(500);

pub struct CommandBox {
    sheet: Sheet,
    holder: Retained<NSViewController>,
    popover: Retained<NSPopover>,
    panel: Retained<NSPanel>,
    watcher: Retained<Watcher>,
    /// Where it opened last.
    display: Cell<Option<Display>>,
}

impl CommandBox {
    pub fn new(act: &Act, moved: Moved, mtm: MainThreadMarker) -> CommandBox {
        let sheet = Sheet::new(WIDTH, act.clone(), mtm);
        let holder = NSViewController::new(mtm);
        holder.setView(sheet.view());
        // A click elsewhere closes a popover, and a panel that loses the
        // keyboard closes too.
        let watcher = Watcher::new(true, moved, mtm);
        let popover = NSPopover::new(mtm);
        popover.setBehavior(NSPopoverBehavior::Transient);
        popover.setAnimates(false);
        popover.setDelegate(Some(ProtocolObject::from_ref(&*watcher)));
        let panel = panel(mtm);
        panel.setDelegate(Some(ProtocolObject::from_ref(&*watcher)));
        CommandBox {
            sheet,
            holder,
            popover,
            panel,
            watcher,
            display: Cell::new(None),
        }
    }

    pub fn is_open(&self) -> bool {
        self.watcher.is_open()
    }

    /// The click that closed it could open it again.
    pub fn has_just_closed(&self) -> bool {
        self.watcher.closed().is_some_and(|then| then.elapsed() < CLICK)
    }

    /// It has its page already. `false`: there is no room for all of it.
    pub fn hang(&self, icon: &NSView, display: Display) -> bool {
        self.display.set(Some(display));
        self.panel.setContentViewController(None);
        self.popover.setContentViewController(Some(&self.holder));
        self.watcher.opens();
        self.fit();
        self.popover
            .showRelativeToRect_ofView_preferredEdge(icon.bounds(), icon, NSRectEdge::MinY);
        let view = self.sheet.view();
        let Some(window) = view.window() else { return false };
        let place = window.convertRectToScreen(view.convertRect_toView(view.bounds(), None));
        if !display.holds(place) {
            self.close();
            return false;
        }
        window.makeKeyWindow();
        self.sheet.focus();
        true
    }

    /// Somebody puts the window to the front now.
    pub fn float(&self, display: Display) -> &NSWindow {
        self.watcher.opens();
        self.place(display);
        &self.panel
    }

    /// Where it floats, and one can write in it. Nobody sees it yet.
    pub fn place(&self, display: Display) {
        self.display.set(Some(display));
        self.popover.setContentViewController(None);
        self.panel.setContentViewController(Some(&self.holder));
        let size = self.size(display);
        self.panel.setFrame_display(display.under_the_menu_bar(size), true);
        self.sheet.focus();
    }

    pub fn show(&self, page: Page, is_news: bool) {
        self.sheet.show(page, is_news);
        self.fit();
    }

    /// It grows downwards: where one writes stays there.
    fn fit(&self) {
        let Some(display) = self.display.get().filter(|_| self.is_open()) else {
            return;
        };
        let size = self.size(display);
        if self.popover.contentViewController().is_some() {
            return self.popover.setContentSize(size);
        }
        let now = self.panel.frame();
        let corner = NSPoint::new(now.min().x, now.max().y - size.height);
        let frame = display.inside(NSRect::new(corner, size));
        if frame != now {
            self.panel.setFrame_display(frame, true);
        }
    }

    /// With the frame of the panel.
    fn size(&self, display: Display) -> NSSize {
        let page = NSSize::new(WIDTH, self.sheet.height());
        let is_panel = self.popover.contentViewController().is_none();
        let size = match is_panel {
            true => {
                self.panel
                    .frameRectForContentRect(NSRect::new(NSPoint::ZERO, page))
                    .size
            }
            false => page,
        };
        NSSize::new(size.width, size.height.min(display.tallest()))
    }

    pub fn close(&self) {
        self.popover.close();
        self.panel.close();
        self.watcher.closes();
    }

    /// A letter is half written, as in Japanese: Esc is about that.
    pub fn is_composing(&self) -> bool {
        let writer = self.sheet.view().window().and_then(|window| window.firstResponder());
        let editor = writer.and_then(|writer| writer.downcast::<NSTextView>().ok());
        editor.is_some_and(|editor| editor.hasMarkedText())
    }
}

/// Over the other windows of every space, with nothing in its title bar but
/// the button that closes it.
fn panel(mtm: MainThreadMarker) -> Retained<NSPanel> {
    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(mtm),
        NSRect::new(NSPoint::ZERO, NSSize::new(WIDTH, WIDTH)),
        NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
        NSBackingStoreType::Buffered,
        true,
    );
    // SAFETY: `Retained` releases it, and not the one who closes it.
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setTitle(ns_string!("Freefall"));
    panel.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    panel.setTitlebarAppearsTransparent(true);
    panel.setLevel(NSFloatingWindowLevel);
    panel.setHidesOnDeactivate(false);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::MoveToActiveSpace | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    panel
}
