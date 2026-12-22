//! A window over the others, which never makes Freefall the app in front.

use std::rc::Rc;

use freefall_system::{Display, EVENT_TAG, OwnWindows, Rect};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSEvent, NSEventType, NSPanel, NSScreenSaverWindowLevel, NSView,
    NSWindowAnimationBehavior, NSWindowCollectionBehavior, NSWindowLevel, NSWindowSharingType, NSWindowStyleMask,
};
use objc2_core_graphics::{CGEvent, CGEventField};

use crate::geometry::{turned_over, whole};
use crate::paint::{Canvas, rect};
use crate::theme::Look;

/// The key code of Esc.
const ESCAPE: u16 = 53;

/// Which lies over which, from the bottom to the top.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Level {
    Drawings,
    Answer,
    Companion,
    /// What takes the user's clicks.
    Catcher,
}

impl Level {
    /// Over the menu bar and full-screen apps.
    fn number(self) -> NSWindowLevel {
        NSScreenSaverWindowLevel - 2 + self as isize
    }
}

define_class!(
    // SAFETY: a panel may have subclasses, and this one is not dropped in a
    // way of its own.
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    /// What Esc does while it has the keyboard. `None`: it never has it.
    #[ivars = Option<Box<dyn Fn()>>]
    struct Panel;

    impl Panel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            self.ivars().is_some()
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main(&self) -> bool {
            false
        }

        #[unsafe(method(sendEvent:))]
        fn send_event(&self, event: &NSEvent) {
            let kind = event.r#type();
            if is_input(kind) && is_posted(event.CGEvent().as_deref()) {
                return;
            }
            match self.ivars() {
                Some(escape) if kind == NSEventType::KeyDown && event.keyCode() == ESCAPE => escape(),
                // SAFETY: this is how a window gets its events.
                _ => unsafe { msg_send![super(self), sendEvent: event] },
            }
        }

        /// Shortcuts come this way first. Those of the agent end here: they
        /// are for an app, and in the menu of this one "cmd+q" means Freefall.
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            is_posted(event.CGEvent().as_deref())
                || self.isKeyWindow()
                    // SAFETY: this is how a window gets its shortcuts.
                    && unsafe { msg_send![super(self), performKeyEquivalent: event] }
        }
    }
);

/// What could answer a question, or change what is shown.
fn is_input(kind: NSEventType) -> bool {
    [
        NSEventType::KeyDown,
        NSEventType::KeyUp,
        NSEventType::FlagsChanged,
        NSEventType::LeftMouseDown,
        NSEventType::LeftMouseUp,
        NSEventType::RightMouseDown,
        NSEventType::RightMouseUp,
        NSEventType::OtherMouseDown,
        NSEventType::OtherMouseUp,
    ]
    .contains(&kind)
}

/// By Freefall itself, for the agent.
pub(super) fn is_posted(event: Option<&CGEvent>) -> bool {
    event.is_some_and(|event| CGEvent::integer_value_field(Some(event), CGEventField::EventSourceUserData) == EVENT_TAG)
}

/// What every window here has to know.
#[derive(Clone)]
pub(super) struct Setting {
    pub marker: MainThreadMarker,
    pub own: OwnWindows,
    pub look: Look,
    /// The main one first.
    pub displays: Rc<[Display]>,
    /// For a test: they are made, and never shown.
    pub is_unseen: bool,
}

impl Setting {
    /// Where the main display is: AppKit counts from its bottom.
    pub fn main(&self) -> Rect {
        self.displays.first().map(|main| main.area).unwrap_or_default()
    }

    pub fn canvas(&self, display: Display) -> Canvas {
        Canvas {
            look: self.look,
            scale: display.scale,
            still_at: None,
        }
    }
}

/// It closes when it is dropped.
pub(super) struct Window {
    setting: Setting,
    panel: Retained<Panel>,
    /// AppKit puts a window on whole points.
    area: Rect,
    is_shown: bool,
    is_seen: bool,
}

impl Window {
    /// Around a view, and not shown yet. `escape`: what Esc does there, for
    /// one that takes the keyboard when its words are selected.
    pub fn new(setting: &Setting, level: Level, view: &NSView, area: Rect, escape: Option<Box<dyn Fn()>>) -> Window {
        let area = whole(area);
        let panel = Panel::alloc(setting.marker).set_ivars(escape);
        // SAFETY: a panel is made with these.
        let panel: Retained<Panel> = unsafe {
            msg_send![
                super(panel),
                initWithContentRect: rect(turned_over(area, setting.main())),
                styleMask: NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
                backing: NSBackingStoreType::Buffered,
                defer: false,
            ]
        };
        // SAFETY: it belongs to whoever holds it, also when it is closed.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setLevel(level.number());
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHidesOnDeactivate(false);
        // "Hide Others" is about apps, and nobody would find this one again.
        panel.setCanHide(false);
        panel.setBecomesKeyOnlyIfNeeded(true);
        panel.setMovable(false);
        panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        panel.setSharingType(NSWindowSharingType::None);
        panel.setHasShadow(level == Level::Answer);
        let takes_clicks = matches!(level, Level::Answer | Level::Catcher);
        // Also said to the ones that take them: left alone, a window lets
        // clicks through where it paints nothing.
        panel.setIgnoresMouseEvents(!takes_clicks);
        panel.setContentView(Some(view));
        let window = Window {
            setting: setting.clone(),
            panel,
            area,
            is_shown: false,
            is_seen: false,
        };
        if !takes_clicks {
            setting.own.click_through([window.number()]);
        }
        window
    }

    /// Over the others of its level, once what is in it is ready.
    pub fn show(&mut self) {
        if !std::mem::replace(&mut self.is_shown, true) && !self.setting.is_unseen {
            self.panel.orderFrontRegardless();
        }
    }

    pub fn number(&self) -> u32 {
        self.panel.windowNumber() as u32
    }

    pub fn area(&self) -> Rect {
        self.area
    }

    pub fn place(&mut self, area: Rect) {
        let area = whole(area);
        if self.area != area {
            self.area = area;
            self.panel
                .setFrame_display(rect(turned_over(area, self.setting.main())), false);
        }
    }

    pub fn fade(&self, opacity: f64) {
        if self.panel.alphaValue() != opacity {
            self.panel.setAlphaValue(opacity);
        }
    }

    /// Whoever had the keyboard before gets it back.
    pub fn give_back_keyboard(&self) {
        if self.panel.isKeyWindow() {
            // AppKit gives it to another window only when this one goes.
            self.panel.orderOut(None);
            self.panel.orderFrontRegardless();
        }
    }

    /// Whether it may be in a picture of the screen.
    pub fn let_see(&mut self, is_seen: bool) {
        if self.is_seen != is_seen {
            self.is_seen = is_seen;
            self.panel.setSharingType(if is_seen {
                NSWindowSharingType::ReadOnly
            } else {
                NSWindowSharingType::None
            });
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        // Its number may go to another window, which takes clicks.
        self.setting.own.forget([self.number()]);
        self.panel.close();
    }
}

#[cfg(test)]
mod tests {
    use objc2_core_foundation::CGPoint;
    use objc2_core_graphics::{CGEventType, CGMouseButton};

    use super::*;

    #[test]
    fn a_key_or_a_click_that_freefall_posted_answers_nothing() {
        let click = |kind| CGEvent::new_mouse_event(None, kind, CGPoint::new(1.0, 1.0), CGMouseButton::Left);
        let events = [
            (CGEvent::new_keyboard_event(None, 36, true), NSEventType::KeyDown),
            (CGEvent::new_keyboard_event(None, 36, false), NSEventType::KeyUp),
            (click(CGEventType::LeftMouseDown), NSEventType::LeftMouseDown),
            (click(CGEventType::LeftMouseUp), NSEventType::LeftMouseUp),
            (click(CGEventType::RightMouseDown), NSEventType::RightMouseDown),
            (click(CGEventType::OtherMouseUp), NSEventType::OtherMouseUp),
        ];
        for (event, kind) in events {
            assert!(is_input(kind), "{kind:?}");
            assert!(!is_posted(event.as_deref()), "{kind:?} of the user");
            CGEvent::set_integer_value_field(event.as_deref(), CGEventField::EventSourceUserData, EVENT_TAG);
            assert!(is_posted(event.as_deref()), "{kind:?}");
        }
        assert!(!is_posted(None));
        assert!(!is_input(NSEventType::ScrollWheel), "the agent may scroll an answer");
    }
}
