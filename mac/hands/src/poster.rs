//! Events on their way to the Mac or to one of its processes.

use std::collections::HashMap;
use std::sync::Arc;

use freefall_lines::Button;
use freefall_lines::keys::{Key, is_media};
use freefall_system::{Desk, EVENT_TAG, Point, Window, address};
use objc2::rc::autoreleasepool;
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSEventType};
use objc2_core_foundation::{CFRetained, CGPoint};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation, CGEventType,
    CGMouseButton, CGScrollEventUnit,
};

use crate::keys::media_code;
use crate::layout::{Layout, Stroke};
use crate::order::Refusal;
use crate::plan::{Event, Input, To};

pub trait Poster {
    fn post(&mut self, event: &Event, to: To) -> Result<(), Refusal>;
    /// The keys that menus have for these on the user's keyboard. `None`: the
    /// same ones.
    fn in_menus(&self, keys: &[Key]) -> Option<Vec<Key>>;
}

pub struct Quartz {
    source: Option<CFRetained<CGEventSource>>,
    desk: Arc<dyn Desk>,
    layout: Layout,
    /// The keys that are down: they go up as they went down, also when the
    /// user changes the keyboard meanwhile.
    down: HashMap<Key, Stroke>,
    /// The window of a process that the button went down in: all of a drag is
    /// for that one, wherever the pointer goes.
    pressed: Option<Window>,
}

impl Poster for Quartz {
    fn post(&mut self, event: &Event, to: To) -> Result<(), Refusal> {
        let made = self.make(event, to);
        for event in made.ok_or_else(|| Refusal::told("this Mac cannot make that event"))? {
            match to {
                To::System => CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event)),
                To::Process(pid) => CGEvent::post_to_pid(pid, Some(&event)),
                To::Nowhere => {}
            }
        }
        Ok(())
    }

    fn in_menus(&self, keys: &[Key]) -> Option<Vec<Key>> {
        self.layout.in_menus(keys)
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
            pressed: None,
        }
    }

    fn make(&mut self, event: &Event, to: To) -> Option<Vec<Made>> {
        let mut flags = event.flags;
        let window = self.window_of(&event.input, to);
        let window = window.as_ref();
        let made = match &event.input {
            Input::Move(at) => vec![self.mouse(CGEventType::MouseMoved, *at, Button::Left, window)?],
            Input::Drag(button, at) => vec![self.mouse(dragged(*button), *at, *button, window)?],
            Input::Down { button, at, count } => {
                vec![counted(self.mouse(pressed(*button), *at, *button, window)?, *count)]
            }
            Input::Up { button, at, count } => {
                vec![counted(self.mouse(released(*button), *at, *button, window)?, *count)]
            }
            Input::Scroll { at, across, down } => vec![self.scroll(*at, *across, *down, window)?],
            Input::KeyDown(key) if is_media(key) => vec![media(key, true)?],
            Input::KeyUp(key) if is_media(key) => vec![media(key, false)?],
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
            Input::Rest(_) | Input::Taken => vec![],
        };
        for event in &made {
            set(event, CGEventField::EventSourceUserData, EVENT_TAG);
            CGEvent::set_flags(Some(event), CGEventFlags(flags));
        }
        Some(made)
    }

    fn mouse(&self, kind: CGEventType, at: Point, button: Button, window: Option<&Window>) -> Option<Made> {
        let number = match button {
            Button::Left => CGMouseButton::Left,
            Button::Right => CGMouseButton::Right,
            Button::Middle => CGMouseButton::Center,
        };
        let event = CGEvent::new_mouse_event(self.source.as_deref(), kind, quartz(at), number)?;
        window.iter().for_each(|window| address(&event, window, at));
        Some(event)
    }

    fn scroll(&self, at: Point, across: i32, down: i32, window: Option<&Window>) -> Option<Made> {
        // A line is as long as each app likes, and mostly short.
        let points = CGScrollEventUnit::Pixel;
        let event = CGEvent::new_scroll_wheel_event2(self.source.as_deref(), points, 2, down, across, 0)?;
        CGEvent::set_location(Some(&event), quartz(at));
        window.iter().for_each(|window| address(&event, window, at));
        Some(event)
    }

    /// The window that an event is for. `None`: the Mac finds it.
    fn window_of(&mut self, input: &Input, to: To) -> Option<Window> {
        let To::Process(pid) = to else { return None };
        match input {
            Input::Move(at) | Input::Scroll { at, .. } => self.window(pid, *at),
            Input::Down { at, .. } => {
                self.pressed = self.window(pid, *at);
                self.pressed.clone()
            }
            Input::Drag(..) | Input::Up { .. } => {
                let pressed = self.pressed.as_ref()?;
                let mut windows = self.desk.windows().into_iter();
                // It may have moved along, or be gone.
                windows.find(|window| window.id == pressed.id).or(self.pressed.clone())
            }
            _ => None,
        }
    }

    /// The window of an app that takes a click at that place, or would if no
    /// other app covered it. None of them is there: its front one.
    fn window(&self, pid: i32, at: Point) -> Option<Window> {
        let (hit, windows) = (self.desk.hit(at), self.desk.windows());
        // Clicks go through the ones that lie over it.
        let first = windows.iter().position(|window| Some(window.id) == hit).unwrap_or(0);
        let its_own = |window: &&Window| window.pid == pid;
        let mut below = windows[first..].iter().filter(its_own);
        let front = || windows.iter().filter(its_own).find(|window| window.layer == 0);
        below.find(|window| window.area.contains(at)).or_else(front).cloned()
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

/// The key for the sound, the brightness or the music. It has no place on the keyboard: the Mac hears of it in an event
/// of another kind.
fn media(key: Key, down: bool) -> Option<Made> {
    /// `NX_SUBTYPE_AUX_CONTROL_BUTTONS`.
    const MEDIA_KEYS: i16 = 8;
    let state = if down { 0xA } else { 0xB };
    let what = isize::from(media_code(key)?) << 16 | state << 8;
    autoreleasepool(|_| {
        let event =
            NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
                NSEventType::SystemDefined,
                CGPoint::ZERO,
                NSEventModifierFlags::empty(),
                0.0,
                0,
                None,
                MEDIA_KEYS,
                what,
                -1,
            );
        event?.CGEvent().map(Into::into)
    })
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
    use crate::shortcuts::Shortcuts;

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
        Quartz::new(Arc::new(desk), Layout::of([('/', slash)], Shortcuts::default()))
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
    fn an_event_for_a_process_names_its_window() {
        let mut quartz = quartz();
        let mut window = |input, to| {
            let events = made(&mut quartz, input, to);
            field(&events[0], CGEventField::MouseEventWindowUnderMousePointer)
        };
        let app = To::Process(42);
        assert_eq!(window(Input::Move(AT), app), 8);
        assert_eq!(window(Input::Move(Point::new(10.0, 10.0)), app), 7);
        assert_eq!(window(Input::Move(Point::new(900.0, 900.0)), app), 8, "its front one");
        assert_eq!(window(Input::Move(AT), To::System), 0, "the Mac finds it");
    }

    /// A panel or a menu lies over the ordinary window of the same app.
    #[test]
    fn an_event_over_a_panel_does_not_name_the_window_beneath() {
        let desk = FakeDesk::new();
        desk.open_window(8, 42, Rect::new(100.0, 100.0, 50.0, 50.0));
        desk.float_window(10, 42, Rect::new(110.0, 110.0, 30.0, 30.0));
        desk.float_window(11, 42, Rect::new(0.0, 0.0, 1440.0, 900.0));
        desk.let_through(11);
        let mut quartz = Quartz::new(Arc::new(desk), Layout::default());
        let mut window = |input| {
            let events = made(&mut quartz, input, To::Process(42));
            field(&events[0], CGEventField::MouseEventWindowUnderMousePointer)
        };
        assert_eq!(window(Input::Move(AT)), 10);
        assert_eq!(window(Input::Move(Point::new(105.0, 105.0))), 8, "beside it");
    }

    #[test]
    fn all_of_a_drag_is_for_the_window_it_began_in() {
        let desk = Arc::new(FakeDesk::new());
        let (area, moved) = (Rect::new(100.0, 100.0, 50.0, 50.0), Rect::new(300.0, 100.0, 50.0, 50.0));
        desk.open_window(8, 42, Rect::new(0.0, 0.0, 900.0, 900.0));
        desk.float_window(10, 42, area);
        let mut quartz = Quartz::new(desk.clone(), Layout::default());
        let mut window = |input| {
            quartz
                .window_of(&input, To::Process(42))
                .map(|window| (window.id, window.area))
        };
        let (button, count, to) = (Button::Left, 1, Point::new(320.0, 130.0));
        assert_eq!(window(Input::Down { button, at: AT, count }), Some((10, area)));
        assert_eq!(window(Input::Drag(button, to)), Some((10, area)), "over the other one");
        desk.close_window(10);
        desk.float_window(10, 42, moved);
        assert_eq!(window(Input::Drag(button, to)), Some((10, moved)), "it moved along");
        desk.close_window(10);
        let up = Input::Up { button, at: to, count };
        assert_eq!(window(up), Some((10, area)), "it is gone");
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
        let refused = quartz.post(&event, To::Nowhere).unwrap_err();
        assert_eq!(
            refused.error, "this Mac cannot make that event",
            "the text of another could be a password"
        );
    }

    #[test]
    fn a_key_for_the_mac_itself_is_another_kind_of_event_and_still_ours() {
        for (input, state) in [(Input::KeyDown("nexttrack"), 0xA), (Input::KeyUp("nexttrack"), 0xB)] {
            let events = made(&mut quartz(), input, To::System);
            assert_eq!(field(&events[0], CGEventField::EventSourceUserData), EVENT_TAG);
            let event = NSEvent::eventWithCGEvent(&events[0]).unwrap();
            assert_eq!((event.r#type(), event.subtype().0), (NSEventType::SystemDefined, 8));
            assert_eq!(event.data1(), 17 << 16 | state << 8);
        }
    }

    /// As an app reads it: in points, and not in lines of whatever length.
    #[test]
    fn a_scroll_is_where_it_was_told_and_as_far() {
        for (across, down) in [(2, -3), (0, -190), (0, 14_000), (0, -240_000)] {
            let scroll = Input::Scroll { at: AT, across, down };
            let events = made(&mut quartz(), scroll, To::System);
            assert_eq!(CGEvent::location(Some(&events[0])), super::quartz(AT));
            let event = NSEvent::eventWithCGEvent(&events[0]).unwrap();
            assert!(event.hasPreciseScrollingDeltas());
            let far = (event.scrollingDeltaX(), event.scrollingDeltaY());
            assert_eq!(far, (across.into(), down.into()));
        }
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
