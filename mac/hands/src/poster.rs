//! Events on their way to the Mac or to one of its processes.

use std::collections::HashMap;
use std::sync::Arc;

use freefall_lines::Button;
use freefall_lines::keys::Key;
use freefall_system::{Desk, EVENT_TAG, Point};
use objc2_core_foundation::{CFRetained, CGPoint};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation, CGEventType,
    CGMouseButton, CGScrollEventUnit,
};

use crate::layout::{Layout, Stroke};
use crate::order::Refusal;
use crate::plan::{Event, Input, To};

pub trait Poster {
    fn post(&mut self, event: &Event, to: To) -> Result<(), Refusal>;
}

pub struct Quartz {
    source: Option<CFRetained<CGEventSource>>,
    desk: Arc<dyn Desk>,
    layout: Layout,
    /// The keys that are down: they go up as they went down, also when the
    /// user changes the keyboard meanwhile.
    down: HashMap<Key, Stroke>,
}

impl Poster for Quartz {
    fn post(&mut self, event: &Event, to: To) -> Result<(), Refusal> {
        let made = self.make(event, to);
        for event in made.ok_or_else(|| Refusal::new(format!("this Mac cannot make the event {:?}", event.input)))? {
            match to {
                To::System => CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event)),
                To::Process(pid) => CGEvent::post_to_pid(pid, Some(&event)),
                To::Nowhere => {}
            }
        }
        Ok(())
    }
}

type Made = CFRetained<CGEvent>;

impl Quartz {
    pub fn new(desk: Arc<dyn Desk>, layout: Layout) -> Quartz {
        // Of its own: the keys the user holds do not mix with ours.
        let source = CGEventSource::new(CGEventSourceStateID::Private);
        // Else the Mac drops ours for a moment after the user's.
        CGEventSource::set_local_events_suppression_interval(source.as_deref(), 0.0);
        Quartz {
            source,
            desk,
            layout,
            down: HashMap::new(),
        }
    }

    fn make(&mut self, event: &Event, to: To) -> Option<Vec<Made>> {
        let mut flags = event.flags;
        let made = match &event.input {
            Input::Move(at) => vec![self.mouse(CGEventType::MouseMoved, *at, Button::Left, to)?],
            Input::Drag(button, at) => vec![self.mouse(dragged(*button), *at, *button, to)?],
            Input::Down { button, at, count } => {
                vec![counted(self.mouse(pressed(*button), *at, *button, to)?, *count)]
            }
            Input::Up { button, at, count } => {
                vec![counted(self.mouse(released(*button), *at, *button, to)?, *count)]
            }
            Input::Scroll { at, across, down } => vec![self.scroll(*at, *across, *down)?],
            Input::KeyDown(key) => {
                let stroke = self.layout.stroke(key)?;
                self.down.insert(key, stroke);
                flags |= stroke.flags;
                vec![self.key(stroke.code, true)?]
            }
            Input::KeyUp(key) => {
                let stroke = self.down.remove(key).or_else(|| self.layout.stroke(key))?;
                flags |= stroke.flags;
                vec![self.key(stroke.code, false)?]
            }
            Input::Text(text) => vec![self.text(text, true)?, self.text(text, false)?],
            Input::Rest(_) => vec![],
        };
        for event in &made {
            set(event, CGEventField::EventSourceUserData, EVENT_TAG);
            CGEvent::set_flags(Some(event), CGEventFlags(flags));
        }
        Some(made)
    }

    fn mouse(&self, kind: CGEventType, at: Point, button: Button, to: To) -> Option<Made> {
        let number = match button {
            Button::Left => CGMouseButton::Left,
            Button::Right => CGMouseButton::Right,
            Button::Middle => CGMouseButton::Center,
        };
        let event = CGEvent::new_mouse_event(self.source.as_deref(), kind, quartz(at), number)?;
        if let To::Process(pid) = to
            && let Some(window) = self.window(pid, at)
        {
            // Nobody looks for the window of an event that goes straight to a
            // process, and without one AppKit does not know whose click it is.
            let (under, takes) = (
                CGEventField::MouseEventWindowUnderMousePointer,
                CGEventField::MouseEventWindowUnderMousePointerThatCanHandleThisEvent,
            );
            set(&event, under, window.into());
            set(&event, takes, window.into());
        }
        Some(event)
    }

    /// The window of the app at that place, else its front one.
    fn window(&self, pid: i32, at: Point) -> Option<u32> {
        let mut windows = self.desk.windows();
        windows.retain(|window| window.pid == pid && window.layer == 0);
        let there = windows.iter().find(|window| window.area.contains(at));
        there.or(windows.first()).map(|window| window.id)
    }

    fn scroll(&self, at: Point, across: i32, down: i32) -> Option<Made> {
        let lines = CGScrollEventUnit::Line;
        let event = CGEvent::new_scroll_wheel_event2(self.source.as_deref(), lines, 2, down, across, 0)?;
        CGEvent::set_location(Some(&event), quartz(at));
        Some(event)
    }

    fn key(&self, code: u16, down: bool) -> Option<Made> {
        CGEvent::new_keyboard_event(self.source.as_deref(), code, down)
    }

    fn text(&self, text: &str, down: bool) -> Option<Made> {
        let units: Vec<u16> = text.encode_utf16().collect();
        let event = self.key(0, down)?;
        // SAFETY: there are as many units there as it is told.
        unsafe { CGEvent::keyboard_set_unicode_string(Some(&event), units.len() as _, units.as_ptr()) };
        Some(event)
    }
}

fn pressed(button: Button) -> CGEventType {
    match button {
        Button::Left => CGEventType::LeftMouseDown,
        Button::Right => CGEventType::RightMouseDown,
        Button::Middle => CGEventType::OtherMouseDown,
    }
}

fn released(button: Button) -> CGEventType {
    match button {
        Button::Left => CGEventType::LeftMouseUp,
        Button::Right => CGEventType::RightMouseUp,
        Button::Middle => CGEventType::OtherMouseUp,
    }
}

fn dragged(button: Button) -> CGEventType {
    match button {
        Button::Left => CGEventType::LeftMouseDragged,
        Button::Right => CGEventType::RightMouseDragged,
        Button::Middle => CGEventType::OtherMouseDragged,
    }
}

fn quartz(at: Point) -> CGPoint {
    CGPoint { x: at.x, y: at.y }
}

fn counted(event: Made, count: u8) -> Made {
    set(&event, CGEventField::MouseEventClickState, count.into());
    event
}

fn set(event: &CGEvent, field: CGEventField, value: i64) {
    CGEvent::set_integer_value_field(Some(event), field, value);
}

#[cfg(test)]
mod tests {
    use freefall_system::Rect;
    use freefall_system::testing::FakeDesk;

    use super::*;
    use crate::keys::flags_of;

    const AT: Point = Point::new(120.0, 130.0);

    fn quartz() -> Quartz {
        let desk = FakeDesk::new();
        desk.open_window(7, 42, Rect::new(0.0, 0.0, 50.0, 50.0));
        desk.open_window(8, 42, Rect::new(100.0, 100.0, 50.0, 50.0));
        desk.open_window(9, 43, Rect::new(100.0, 100.0, 50.0, 50.0));
        let slash = Stroke {
            code: 26,
            flags: flags_of(["shift"]),
        };
        Quartz::new(Arc::new(desk), Layout::of([('/', slash)]))
    }

    fn made(quartz: &mut Quartz, input: Input, to: To) -> Vec<Made> {
        let flags = flags_of(["cmd"]);
        quartz.make(&Event { input, flags }, to).unwrap()
    }

    fn field(event: &Made, field: CGEventField) -> i64 {
        CGEvent::integer_value_field(Some(event), field)
    }

    #[test]
    fn an_event_says_that_it_is_ours_and_what_is_held() {
        let click = Input::Down {
            button: Button::Right,
            at: AT,
            count: 2,
        };
        let events = made(&mut quartz(), click, To::System);
        let [event] = &events[..] else { panic!("one event") };
        assert_eq!(CGEvent::r#type(Some(event)), CGEventType::RightMouseDown);
        assert_eq!(CGEvent::location(Some(event)), super::quartz(AT));
        assert_eq!(field(event, CGEventField::EventSourceUserData), EVENT_TAG);
        assert_eq!(field(event, CGEventField::MouseEventClickState), 2);
        assert_eq!(CGEvent::flags(Some(event)).0, flags_of(["cmd"]));
    }

    #[test]
    fn a_click_for_a_process_names_its_window() {
        let mut quartz = quartz();
        let mut window = |at| {
            let events = made(&mut quartz, Input::Move(at), To::Process(42));
            field(
                &events[0],
                CGEventField::MouseEventWindowUnderMousePointerThatCanHandleThisEvent,
            )
        };
        assert_eq!(window(AT), 8);
        assert_eq!(window(Point::new(10.0, 10.0)), 7);
        assert_eq!(window(Point::new(900.0, 900.0)), 8, "its front one");
    }

    #[test]
    fn a_character_brings_the_modifiers_it_needs_and_goes_up_as_it_went_down() {
        let mut quartz = quartz();
        let down = made(&mut quartz, Input::KeyDown("/"), To::System);
        assert_eq!(field(&down[0], CGEventField::KeyboardEventKeycode), 26);
        assert_eq!(CGEvent::flags(Some(&down[0])).0, flags_of(["cmd", "shift"]));
        quartz.layout = Layout::default();
        let up = made(&mut quartz, Input::KeyUp("/"), To::System);
        assert_eq!(CGEvent::r#type(Some(&up[0])), CGEventType::KeyUp);
        assert_eq!(field(&up[0], CGEventField::KeyboardEventKeycode), 26);
        let event = Event {
            input: Input::KeyDown("/"),
            flags: 0,
        };
        assert!(quartz.make(&event, To::System).is_none(), "no key types it now");
    }

    #[test]
    fn a_scroll_is_where_it_was_told() {
        let scroll = Input::Scroll {
            at: AT,
            across: 2,
            down: -3,
        };
        let events = made(&mut quartz(), scroll, To::System);
        assert_eq!(CGEvent::location(Some(&events[0])), super::quartz(AT));
        assert_eq!(field(&events[0], CGEventField::ScrollWheelEventDeltaAxis1), -3);
        assert_eq!(field(&events[0], CGEventField::ScrollWheelEventDeltaAxis2), 2);
    }

    #[test]
    fn a_text_goes_down_and_up() {
        let events = made(&mut quartz(), Input::Text("ñ🍎".into()), To::System);
        let kinds: Vec<_> = events.iter().map(|event| CGEvent::r#type(Some(event))).collect();
        assert_eq!(kinds, [CGEventType::KeyDown, CGEventType::KeyUp]);
        let mut length = 0;
        let mut units = [0; 8];
        // SAFETY: there is room for as many as it is told.
        unsafe {
            CGEvent::keyboard_get_unicode_string(Some(&events[0]), 8, &raw mut length, units.as_mut_ptr());
        }
        assert_eq!(String::from_utf16_lossy(&units[..length as usize]), "ñ🍎");
    }
}
