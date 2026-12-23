//! So many seconds, set with the mouse, the keyboard or VoiceOver.

use std::cell::RefCell;

use freefall_ui::testing::Own;
use freefall_ui::testing::page::*;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityIncrementorRole, NSControl, NSEvent, NSEventModifierFlags, NSEventType,
    NSResponder, NSUserInterfaceLayoutDirection,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::look;
use super::sheet::Shown;

const NAME: &str = "Seconds to cancel";
const SIZE: NSSize = NSSize::new(104.0, 28.0);
/// Where the middle of each sign is.
const LEFT: f64 = 17.0;
const RIGHT: f64 = SIZE.width - LEFT;
const ARROWS: [char; 4] = ['\u{F700}', '\u{F701}', '\u{F702}', '\u{F703}'];

define_class!(
    /// Whoever gets the keys that a control does not want. Without anybody the
    /// Mac sounds its alert.
    // SAFETY: NSResponder asks nothing of its subclasses.
    #[unsafe(super(NSResponder))]
    #[thread_kind = MainThreadOnly]
    #[ivars = RefCell<String>]
    struct Next;

    impl Next {
        #[unsafe(method(keyDown:))]
        fn gets(&self, event: &NSEvent) {
            let key = event.characters().expect("a key");
            self.ivars().borrow_mut().push_str(&key.to_string());
        }
    }
);

impl Next {
    fn new(mtm: MainThreadMarker) -> Retained<Next> {
        let next = Next::alloc(mtm).set_ivars(RefCell::default());
        // SAFETY: `init` of an NSResponder.
        unsafe { msg_send![super(next), init] }
    }
}

/// From 1 to 10, and what somebody set.
struct Stepper {
    shown: Shown,
    view: Retained<NSControl>,
}

fn page(now: u8) -> Page {
    let set = |now, own: &mut Own| own.search += &format!("{now} ");
    Page::from([line(NAME).with(seconds(now, 1..=10, set))])
}

impl Stepper {
    fn new(now: u8, mtm: MainThreadMarker) -> Stepper {
        let shown = Shown::new(page(now), mtm);
        let view = shown.named(NAME);
        Stepper { shown, view }
    }

    /// Since the last time, one after the other.
    fn did(&self) -> String {
        std::mem::take(&mut self.shown.own.borrow_mut().search)
    }

    fn says(&self) -> String {
        let value = self.view.accessibilityValue().expect("it has a value");
        value.downcast::<NSString>().expect("in words").to_string()
    }

    fn event(&self, kind: NSEventType, x: f64) -> Retained<NSEvent> {
        let place = self.view.convertPoint_toView(NSPoint::new(x, SIZE.height / 2.0), None);
        let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
            kind, place, NSEventModifierFlags(0), 0.0, 0, None, 0, 1, 1.0,
        );
        event.expect("an event")
    }

    /// So far from its left end.
    fn click(&self, x: f64) {
        self.view.mouseDown(&self.event(NSEventType::LeftMouseDown, x));
        self.view.mouseUp(&self.event(NSEventType::LeftMouseUp, x));
    }

    fn key(&self, key: char) {
        let key = NSString::from_str(&key.to_string());
        let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown, NSPoint::ZERO, NSEventModifierFlags(0), 0.0, 0, None, &key, &key, false, 0,
        );
        self.view.keyDown(&event.expect("an event"));
    }

    fn is_read_from_the_right(&self) {
        self.view
            .setUserInterfaceLayoutDirection(NSUserInterfaceLayoutDirection::RightToLeft);
    }

    /// How much ink the sign so far from the left end has, in the line across.
    fn ink(&self, x: f64) -> f64 {
        let before_the_middle = NSRect::new(NSPoint::new(x - 4.0, 0.0), NSSize::new(3.0, SIZE.height));
        look::ink(&self.view, before_the_middle)
    }
}

pub fn a_click_on_a_sign_takes_a_second_away_or_adds_one(mtm: MainThreadMarker) {
    let stepper = Stepper::new(3, mtm);
    assert_eq!(stepper.view.frame().size, SIZE);
    for (x, says, sets) in [
        (LEFT, "2 seconds", "2 "),
        (LEFT, "1 second", "1 "),
        (LEFT, "1 second", ""),
        (RIGHT, "2 seconds", "2 "),
        (SIZE.width / 2.0, "2 seconds", ""),
    ] {
        stepper.click(x);
        assert_eq!((&*stepper.says(), &*stepper.did()), (says, sets), "at {x}");
    }
    let stepper = Stepper::new(9, mtm);
    stepper.click(RIGHT);
    stepper.click(RIGHT);
    assert_eq!((&*stepper.says(), &*stepper.did()), ("10 seconds", "10 "));
}

pub fn the_arrows_set_the_seconds_and_other_keys_go_on(mtm: MainThreadMarker) {
    let next = Next::new(mtm);
    let stepper = Stepper::new(3, mtm);
    // SAFETY: it lives longer than the view.
    unsafe { stepper.view.setNextResponder(Some(&next)) };
    let [up, down, left, right] = ARROWS;
    for key in [up, right, '\t', down, left, 'a'] {
        stepper.key(key);
    }
    assert_eq!(stepper.did(), "4 5 4 3 ");
    assert_eq!(*next.ivars().borrow(), "\ta");
}

pub fn voice_over_says_the_seconds_and_sets_them(mtm: MainThreadMarker) {
    let stepper = Stepper::new(9, mtm);
    let view = &stepper.view;
    assert!(view.isAccessibilityElement());
    // SAFETY: a constant of AppKit.
    let role = unsafe { NSAccessibilityIncrementorRole };
    assert_eq!(view.accessibilityRole().as_deref(), Some(role));
    assert!(view.accessibilityPerformIncrement());
    assert_eq!(stepper.says(), "10 seconds");
    assert!(!view.accessibilityPerformIncrement(), "there are no more");
    assert!(view.accessibilityPerformDecrement());
    assert_eq!((&*stepper.says(), &*stepper.did()), ("9 seconds", "10 9 "));
}

pub fn who_reads_from_the_right_has_more_at_the_left(mtm: MainThreadMarker) {
    let stepper = Stepper::new(3, mtm);
    stepper.is_read_from_the_right();
    stepper.click(LEFT);
    stepper.click(RIGHT);
    let [up, down, left, right] = ARROWS;
    for key in [left, right, up, down] {
        stepper.key(key);
    }
    assert_eq!(stepper.did(), "4 3 4 3 4 3 ");
}

pub fn a_sign_that_leads_nowhere_is_grey(mtm: MainThreadMarker) {
    let inks = |now: u8, is_read_from_the_right: bool| {
        let stepper = Stepper::new(now, mtm);
        if is_read_from_the_right {
            stepper.is_read_from_the_right();
        }
        [LEFT, RIGHT].map(|x| stepper.ink(x) > 0.7)
    };
    assert_eq!(inks(3, false), [true, true]);
    assert_eq!(inks(1, false), [false, true]);
    assert_eq!(inks(10, false), [true, false]);
    assert_eq!(inks(1, true), [true, false]);
}

/// A line between two pixels is two pale ones.
pub fn both_signs_are_sharp_also_with_few_pixels(mtm: MainThreadMarker) {
    let stepper = Stepper::new(3, mtm);
    for pixels in [1.0, 2.0] {
        stepper.shown.window.has_pixels(pixels);
        let inks = [LEFT, RIGHT].map(|x| stepper.ink(x));
        assert!(inks.iter().all(|ink| *ink > 0.95), "{pixels}: {inks:?}");
    }
}

pub fn the_seconds_stay_as_the_user_set_them_until_there_is_news(mtm: MainThreadMarker) {
    let stepper = Stepper::new(3, mtm);
    stepper.click(RIGHT);
    stepper.shown.sheet.show(page(3), false);
    assert_eq!(stepper.says(), "4 seconds", "the app has not answered yet");
    stepper.shown.sheet.show(page(3), true);
    assert_eq!(stepper.says(), "3 seconds", "they stay so, says the app");
}
