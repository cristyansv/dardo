//! The box: a panel of glass that opens under the dart in the menu bar, or
//! under the middle of the menu bar when nobody can see the dart.

use std::cell::Cell;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSFloatingWindowLevel, NSPanel, NSWindow, NSWindowAnimationBehavior,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use freefall_stage::brand::NAME;

use super::Moved;
use super::frame::Watcher;
use crate::draw::{Act, Button, Floor, Glass, Lie, Sheet, pane};
use crate::page::Page;
use crate::place::Display;

/// What a switch is for has two lines at most next to it.
const FLOOR: Floor = Floor {
    width: 300.0,
    top: 6.0,
    bottom: 6.0,
    edge: 16.0,
    pad: 0.0,
    lie: Lie::Menu,
};
/// Its corners go around those of what lights up in it.
const ROUND: f64 = 20.0;
/// To the middle of the dart that its first row begins with: it opens under
/// the one in the menu bar.
const DART: f64 = 25.0;
/// As long as a click takes.
const CLICK: Duration = Duration::from_millis(500);

define_class!(
    // SAFETY: nothing else of what NSPanel does is changed.
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    struct Panel;

    impl Panel {
        /// One without a title bar would not, and nobody could write in it.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_have_the_keyboard(&self) -> bool {
            true
        }
    }
);

pub struct MenuBox {
    sheet: Sheet,
    panel: Retained<Panel>,
    watcher: Retained<Watcher>,
    /// Where it opened last.
    display: Cell<Option<Display>>,
}

impl MenuBox {
    pub fn new(act: &Act, moved: Moved, mtm: MainThreadMarker) -> MenuBox {
        let sheet = Sheet::new(FLOOR, act, mtm);
        let panel = panel(mtm);
        panel.setContentView(Some(&pane(Glass::Panel(ROUND), sheet.view(), mtm)));
        // It is gone as soon as the user is elsewhere.
        let watcher = Watcher::new(true, moved, mtm);
        panel.setDelegate(Some(ProtocolObject::from_ref(&*watcher)));
        MenuBox {
            sheet,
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

    /// It has its page already, and somebody puts it to the front now.
    /// `under`: the icon, if one can see it.
    pub fn open(&self, under: Option<NSRect>, display: Display) -> &NSWindow {
        self.watcher.opens();
        self.place(under, display);
        &self.panel
    }

    /// Where it opens. Nobody sees it yet, and none of its rows is lit.
    pub fn place(&self, under: Option<NSRect>, display: Display) {
        self.display.set(Some(display));
        self.be_at(display.under_the_menu_bar(under, self.size(display), DART));
        self.panel.makeFirstResponder(None);
    }

    pub fn show(&self, page: Page, is_news: bool) {
        self.sheet.show(page, is_news);
        self.fit();
    }

    /// It grows downwards.
    fn fit(&self) {
        let Some(display) = self.display.get().filter(|_| self.is_open()) else {
            return;
        };
        let size = self.size(display);
        let now = self.panel.frame();
        let corner = NSPoint::new(now.min().x, now.max().y - size.height);
        self.be_at(display.inside(NSRect::new(corner, size)));
    }

    fn be_at(&self, frame: NSRect) {
        if frame != self.panel.frame() {
            self.panel.setFrame_display(frame, true);
            // Its shadow has the shape of what is drawn.
            self.panel.invalidateShadow();
        }
    }

    fn size(&self, display: Display) -> NSSize {
        NSSize::new(FLOOR.width, self.sheet.height().min(display.tallest()))
    }

    pub fn close(&self) {
        self.panel.close();
        self.watcher.closes();
    }

    /// With an arrow: the next row is lit, or the one before.
    pub fn step(&self, by: isize) {
        self.sheet.step(by);
    }

    /// Return is for the row that is lit. `false`: none is.
    pub fn press(&self) -> bool {
        let lit = self.panel.firstResponder();
        let lit = lit.and_then(|lit| lit.downcast::<Button>().ok());
        if let Some(lit) = &lit {
            // SAFETY: nobody else is told.
            unsafe { lit.performClick(None) };
        }
        lit.is_some()
    }
}

/// Over the other windows of every space.
fn panel(mtm: MainThreadMarker) -> Retained<Panel> {
    // SAFETY: the initializer of an NSPanel. `Retained` releases it, and not
    // the one who closes it.
    let panel: Retained<Panel> = unsafe {
        let panel: Retained<Panel> = msg_send![
            Panel::alloc(mtm),
            initWithContentRect: NSRect::new(NSPoint::ZERO, NSSize::new(FLOOR.width, FLOOR.width)),
            styleMask: NSWindowStyleMask::Borderless,
            backing: NSBackingStoreType::Buffered,
            defer: true,
        ];
        panel.setReleasedWhenClosed(false);
        panel
    };
    panel.setTitle(&NSString::from_str(NAME));
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setHasShadow(true);
    panel.setAnimationBehavior(NSWindowAnimationBehavior::UtilityWindow);
    panel.setLevel(NSFloatingWindowLevel);
    panel.setHidesOnDeactivate(false);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::MoveToActiveSpace | NSWindowCollectionBehavior::FullScreenAuxiliary,
    );
    panel
}
