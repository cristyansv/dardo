//! A small window under the pointer, where there is something to press: all
//! the others over the screen let clicks through.

use std::rc::Rc;

use freefall_system::Rect;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSMenu, NSMenuItem, NSView};
use objc2_foundation::{NSRect, NSString, ns_string};

use super::call::Call;
use super::panel::{Level, Setting, Window};
use super::watching::hear_moves;
use crate::touch::Touch;

/// What the user does with the mouse there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Click {
    Down,
    Up,
    /// A right click, or one with ctrl held.
    ForMenu,
}

pub(super) type Clicked = Rc<dyn Fn(Click, &NSEvent, &NSView)>;

pub(super) struct Catcher {
    clicked: Clicked,
    window: Option<Window>,
}

impl Catcher {
    pub fn new(clicked: Clicked) -> Catcher {
        Catcher { clicked, window: None }
    }

    /// `None`: nothing there can be pressed.
    pub fn lie(&mut self, setting: &Setting, area: Option<Rect>) {
        match (&mut self.window, area) {
            (window, None) => *window = None,
            (Some(window), Some(area)) => window.place(area),
            (window, Some(area)) => {
                let view = Net::new(setting.marker, self.clicked.clone());
                window
                    .insert(Window::new(setting, Level::Catcher, &view, area, None))
                    .show();
            }
        }
    }
}

define_class!(
    // SAFETY: a view may have subclasses, and this one is not dropped in a
    // way of its own.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Clicked]
    struct Net;

    impl Net {
        /// Its window never has the keyboard.
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let click = if event.modifierFlags().contains(NSEventModifierFlags::Control) {
                Click::ForMenu
            } else {
                Click::Down
            };
            (self.ivars())(click, event, self);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            (self.ivars())(Click::Up, event, self);
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, event: &NSEvent) {
            (self.ivars())(Click::ForMenu, event, self);
        }
    }
);

impl Net {
    fn new(marker: MainThreadMarker, clicked: Clicked) -> Retained<Net> {
        let net = Net::alloc(marker).set_ivars(clicked);
        // SAFETY: a view is made with its frame.
        let net: Retained<Net> = unsafe { msg_send![super(net), initWithFrame: NSRect::ZERO] };
        hear_moves(&net);
        net
    }
}

/// Shown at once, and gone when this returns. `tell` hears what was chosen.
pub(super) fn open_menu(
    marker: MainThreadMarker,
    items: Vec<(&'static str, Touch)>,
    tell: &Rc<dyn Fn(Touch)>,
    event: &NSEvent,
    view: &NSView,
) {
    NSMenu::popUpContextMenu_withEvent_forView(&menu(marker, items, tell), event, view);
}

fn menu(marker: MainThreadMarker, items: Vec<(&'static str, Touch)>, tell: &Rc<dyn Fn(Touch)>) -> Retained<NSMenu> {
    let menu = NSMenu::new(marker);
    for (title, touch) in items {
        let tell = tell.clone();
        let call = Call::new(marker, move || tell(touch.clone()));
        // SAFETY: the target has this method. An item holds its target
        // weakly, so it holds it once more as what it stands for.
        let item = unsafe {
            let item = NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(marker),
                &NSString::from_str(title),
                Some(Call::method()),
                ns_string!(""),
            );
            item.setTarget(Some(&call));
            item.setRepresentedObject(Some(&call));
            item
        };
        menu.addItem(&item);
    }
    menu
}
