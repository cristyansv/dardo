//! The dart in the menu bar.

use std::cell::Cell;

use freefall_app::Status;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSApplication, NSCellImagePosition, NSEventMask, NSEventModifierFlags, NSEventType, NSMenu,
    NSStatusBarButton, NSStatusItem, NSView, NSWindowOcclusionState,
};
use objc2_foundation::{NSPoint, NSRect, NSString};

use super::menu;
use crate::draw::{Act, Sign, Target, icon};
use crate::own::Todo;
use crate::page::button;
use crate::place::Display;

pub struct Icon {
    button: Retained<NSStatusBarButton>,
    menu: Retained<NSMenu>,
    status: Cell<Option<Status>>,
    /// They are there for as long as somebody holds them.
    _held: (Retained<NSStatusItem>, Retained<Target>),
}

impl Icon {
    pub fn new(item: Retained<NSStatusItem>, act: &Act, mtm: MainThreadMarker) -> Option<Icon> {
        let shown = item.button(mtm)?;
        let click = button("Freefall", |own| own.todo.push(Todo::Toggle));
        let target = Target::new(click.kind, act.clone(), mtm);
        // SAFETY: the target has that method, and is held next to the button.
        unsafe {
            shown.setTarget(Some(&target));
            shown.setAction(Some(sel!(act:)));
        }
        shown.sendActionOn(NSEventMask::LeftMouseUp | NSEventMask::RightMouseUp);
        shown.setImagePosition(NSCellImagePosition::ImageOnly);
        Some(Icon {
            button: shown,
            menu: menu::of_the_icon(act, mtm),
            status: Cell::new(None),
            _held: (item, target),
        })
    }

    pub fn show(&self, status: Status) {
        if self.status.replace(Some(status)) == Some(status) {
            return;
        }
        self.button.setImage(Some(&icon(sign(status))));
        let words = format!("Freefall, {}", status.words().to_lowercase());
        self.button.setAccessibilityLabel(Some(&NSString::from_str(&words)));
    }

    pub fn view(&self) -> &NSView {
        &self.button
    }

    /// Where the user can see it, and on which display. `None`: macOS had no
    /// room for it.
    pub fn place(&self, all: &[Display]) -> Option<(NSRect, Display)> {
        let window = self.button.window()?;
        if !window.occlusionState().contains(NSWindowOcclusionState::Visible) {
            return None;
        }
        let place = self.button.convertRect_toView(self.button.bounds(), None);
        let place: NSRect = window.convertRectToScreen(place);
        let display = all.iter().find(|display| display.shows(place))?;
        Some((place, *display))
    }

    /// The other button of the mouse, or Control.
    pub fn is_menu_wanted(&self) -> bool {
        let event = NSApplication::sharedApplication(self.button.mtm()).currentEvent();
        event.is_some_and(|event| {
            let is_click = event.r#type() == NSEventType::LeftMouseUp;
            let has_control = event.modifierFlags().contains(NSEventModifierFlags::Control);
            event.r#type() == NSEventType::RightMouseUp || (is_click && has_control)
        })
    }

    pub fn show_menu(&self) {
        let below = NSPoint::new(0.0, self.button.bounds().size.height + 4.0);
        self.menu
            .popUpMenuPositioningItem_atLocation_inView(None, below, Some(&self.button));
    }
}

fn sign(status: Status) -> Sign {
    match status {
        Status::Ready => Sign::Ready,
        Status::Listening => Sign::Hears,
        Status::Thinking | Status::Working => Sign::Works,
        Status::NeedsYou | Status::Asking => Sign::Waits,
        Status::Starting | Status::Paused => Sign::Off,
    }
}

#[cfg(test)]
mod tests {
    use freefall_app::{Talk, View};
    use freefall_protocol::Label;

    use super::*;

    #[test]
    fn it_says_how_things_are() {
        let live = Talk::Live {
            with: "Gemini".into(),
            fps: None,
        };
        for (doing, talk, says) in [
            (Label::Listening, Talk::Off, Sign::Ready),
            (Label::Listening, Talk::Held, Sign::Hears),
            (Label::Paused, live, Sign::Hears),
            (Label::Thinking, Talk::Off, Sign::Works),
            (Label::Working, Talk::Off, Sign::Works),
            (Label::Asking, Talk::Off, Sign::Waits),
            (Label::Paused, Talk::Off, Sign::Off),
        ] {
            let doing = Some(doing);
            let view = View {
                doing,
                talk,
                ..View::default()
            };
            assert_eq!(sign(view.status()), says, "{doing:?}");
        }
        assert_eq!(sign(Status::NeedsYou), Sign::Waits);
        assert_eq!(sign(View::default().status()), Sign::Off, "it starts");
    }
}
