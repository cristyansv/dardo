//! So many seconds between two signs: one takes one away, and the other adds
//! one.

use std::cell::Cell;

use freefall_stage::lettering::Weight;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityIncrementorRole, NSAccessibilityPostNotification,
    NSAccessibilityValueChangedNotification, NSBezierPath, NSControl, NSDownArrowFunctionKey, NSEvent,
    NSLeftArrowFunctionKey, NSLineCapStyle, NSRightArrowFunctionKey, NSUpArrowFunctionKey,
    NSUserInterfaceLayoutDirection, NSView,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

use super::button::watch_closely;
use super::faces::{HEIGHT, pill};
use super::look::{DISABLED, INK, PRESSED, Theme};
use super::shapes::{area, capsule, fill};
use super::target::Target;
use super::words::Setting;
use crate::page::{Seconds, Style};

/// It is as wide whatever it says: its signs stay where they are.
const SIZE: NSSize = NSSize::new(104.0, HEIGHT);
/// So much of each end is a sign to press.
const END: f64 = 34.0;
/// From the middle of a sign to where its lines end, and how wide they are.
const REACH: f64 = 4.0;
const LINE: f64 = 1.5;

pub struct Ivars {
    seconds: Cell<Seconds>,
    /// How many the sign under the pointer adds, and the one that is pressed.
    near: Cell<Option<i8>>,
    down: Cell<Option<i8>>,
}

define_class!(
    // SAFETY: a control that draws itself, and leaves to the original what it
    // does not know.
    #[unsafe(super(NSControl))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    pub struct Stepper;

    impl Stepper {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let Ivars { seconds, near, down } = self.ivars();
            let (seconds, theme) = (seconds.get(), Theme::of(self));
            pill(self.bounds(), PRESSED[0], theme);
            for (by, end) in self.signs() {
                let leads = seconds.step(by).is_some();
                // With the ground under them they are as strong as on a button.
                let lit = [(down, PRESSED[1]), (near, PRESSED[0])];
                let lit = lit.into_iter().find(|(sign, _)| leads && sign.get() == Some(by));
                if let Some((_, shade)) = lit {
                    fill(&capsule(end), shade);
                }
                let ink = if leads { INK } else { INK.faded(DISABLED) };
                ink.color().setStroke();
                self.sign(by, end).stroke();
            }
            let words = Setting::of(Style::Body).weighing(Weight::Medium);
            let words = words.text(&seconds.short(), SIZE.width, theme);
            let width = words.size().width;
            words.paint_in(area((SIZE.width - width) / 2.0, 0.0, width, HEIGHT));
        }

        #[unsafe(method(intrinsicContentSize))]
        fn size(&self) -> NSSize {
            SIZE
        }

        #[unsafe(method(focusRingMaskBounds))]
        fn ring(&self) -> NSRect {
            self.bounds()
        }

        #[unsafe(method(drawFocusRingMask))]
        fn draw_ring(&self) {
            capsule(self.bounds()).fill();
        }

        #[unsafe(method(mouseMoved:))]
        fn moves(&self, event: &NSEvent) {
            self.light(&self.ivars().near, self.under(event));
        }

        #[unsafe(method(mouseExited:))]
        fn goes_away(&self, _: &NSEvent) {
            self.light(&self.ivars().near, None);
        }

        /// The click that brings the window to the front counts too.
        #[unsafe(method(acceptsFirstMouse:))]
        fn takes_the_first_click(&self, _: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn goes_down(&self, event: &NSEvent) {
            let sign = self.under(event);
            self.light(&self.ivars().down, sign);
            if let Some(by) = sign {
                self.step(by);
            }
        }

        #[unsafe(method(mouseUp:))]
        fn goes_up(&self, _: &NSEvent) {
            self.light(&self.ivars().down, None);
        }

        #[unsafe(method(keyDown:))]
        fn key_goes_down(&self, event: &NSEvent) {
            let arrows = [
                (NSUpArrowFunctionKey, 1),
                (NSDownArrowFunctionKey, -1),
                (NSRightArrowFunctionKey, self.right()),
                (NSLeftArrowFunctionKey, -self.right()),
            ];
            let key = event.charactersIgnoringModifiers().map(|key| key.to_string());
            let key = key.and_then(|key| key.chars().next()).map(u32::from);
            let Some((_, by)) = arrows.into_iter().find(|(arrow, _)| key == Some(*arrow)) else {
                // SAFETY: with what it was called with.
                return unsafe { msg_send![super(self), keyDown: event] };
            };
            self.step(by);
        }

        #[unsafe(method_id(accessibilityValue))]
        fn value(&self) -> Option<Retained<AnyObject>> {
            let words = NSString::from_str(&self.ivars().seconds.get().spoken());
            Some(words.into_super().into())
        }

        #[unsafe(method(accessibilityPerformIncrement))]
        fn one_more(&self) -> bool {
            self.step(1)
        }

        #[unsafe(method(accessibilityPerformDecrement))]
        fn one_less(&self) -> bool {
            self.step(-1)
        }
    }
);

impl Stepper {
    pub fn new(seconds: Seconds, target: &Target, mtm: MainThreadMarker) -> Retained<Stepper> {
        let stepper = Stepper::alloc(mtm).set_ivars(Ivars {
            seconds: Cell::new(seconds),
            near: Cell::new(None),
            down: Cell::new(None),
        });
        // SAFETY: `init` of an NSControl.
        let stepper: Retained<Stepper> = unsafe { msg_send![super(stepper), init] };
        stepper.setAccessibilityElement(true);
        // SAFETY: a constant of AppKit.
        stepper.setAccessibilityRole(Some(unsafe { NSAccessibilityIncrementorRole }));
        // SAFETY: the target has that method, and whoever has the stepper has
        // the target too.
        unsafe {
            stepper.setTarget(Some(target));
            stepper.setAction(Some(sel!(act:)));
        }
        watch_closely(&stepper);
        stepper
    }

    pub fn show(&self, seconds: Seconds) {
        if self.ivars().seconds.replace(seconds) == seconds {
            return;
        }
        // SAFETY: it is an element, and has another value now.
        unsafe { NSAccessibilityPostNotification(self, NSAccessibilityValueChangedNotification) };
        NSView::setNeedsDisplay(self, true);
    }

    pub fn seconds(&self) -> u8 {
        self.ivars().seconds.get().now
    }

    /// `false`: it goes no further.
    fn step(&self, by: i8) -> bool {
        let Some(seconds) = self.ivars().seconds.get().step(by) else {
            return false;
        };
        self.show(seconds);
        // SAFETY: both were set together.
        unsafe { self.sendAction_to(self.action(), self.target().as_deref()) }
    }

    /// What is at the right adds one, unless one reads from there.
    fn right(&self) -> i8 {
        match self.userInterfaceLayoutDirection() {
            NSUserInterfaceLayoutDirection::RightToLeft => -1,
            _ => 1,
        }
    }

    /// How many each sign adds, and where it is.
    fn signs(&self) -> [(i8, NSRect); 2] {
        let at = |left: f64| area(left, 0.0, END, HEIGHT);
        [(-self.right(), at(0.0)), (self.right(), at(SIZE.width - END))]
    }

    /// Its lines go through the middle of a pixel: between two they are not
    /// sharp.
    fn sign(&self, by: i8, end: NSRect) -> Retained<NSBezierPath> {
        let pixels = self.window().map_or(1.0, |window| window.backingScaleFactor());
        let sharp = |place: f64| ((place * pixels).floor() + 0.5) / pixels;
        let (x, y) = (sharp(end.mid().x), sharp(end.mid().y));
        let sign = NSBezierPath::bezierPath();
        sign.moveToPoint(NSPoint::new(x - REACH, y));
        sign.lineToPoint(NSPoint::new(x + REACH, y));
        if by > 0 {
            sign.moveToPoint(NSPoint::new(x, y - REACH));
            sign.lineToPoint(NSPoint::new(x, y + REACH));
        }
        sign.setLineWidth(LINE);
        sign.setLineCapStyle(NSLineCapStyle::Round);
        sign
    }

    fn under(&self, event: &NSEvent) -> Option<i8> {
        let place = self.convertPoint_fromView(event.locationInWindow(), None);
        let sign = self.signs().into_iter().find(|(_, end)| self.mouse_inRect(place, *end));
        sign.map(|(by, _)| by)
    }

    fn light(&self, which: &Cell<Option<i8>>, sign: Option<i8>) {
        if which.replace(sign) != sign {
            NSView::setNeedsDisplay(self, true);
        }
    }
}
