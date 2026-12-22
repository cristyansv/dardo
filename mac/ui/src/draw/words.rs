//! Words, set with care: how, and a label that has them.

use std::cell::RefCell;

use freefall_stage::lettering::{self, Weight};
use freefall_stage::{Text, spoken};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSAccessibility, NSAccessibilityStaticTextRole, NSFont, NSView};
use objc2_foundation::{NSRect, NSSize, NSString};

use super::look::{self, Shade, Theme};
use crate::page::Style;

/// How words are set.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Setting {
    pub style: Style,
    pub weight: Weight,
    pub ink: Shade,
    /// They go on in the next line. Otherwise what has no room is cut.
    pub wraps: bool,
}

impl Setting {
    pub fn of(style: Style) -> Setting {
        Setting {
            style,
            weight: look::letters(style).1,
            ink: look::ink(style),
            wraps: false,
        }
    }

    pub fn inked(self, ink: Shade) -> Setting {
        Setting { ink, ..self }
    }

    pub fn weighing(self, weight: Weight) -> Setting {
        Setting { weight, ..self }
    }

    pub fn wrapped(self, wraps: bool) -> Setting {
        Setting { wraps, ..self }
    }

    pub fn font(self) -> Retained<NSFont> {
        let letters = look::letters(self.style).0;
        match self.style {
            Style::Title | Style::Body => lettering::font(letters, self.weight, false),
            // Small numbers stand under each other, and some change.
            Style::Label => lettering::even_digits(letters, self.weight),
        }
    }

    /// In a room of that width.
    pub fn text(self, words: &str, width: f64, theme: Theme) -> Text {
        let how = freefall_stage::Setting {
            letters: look::letters(self.style).0,
            font: &self.font(),
            ink: &self.ink.on(theme.is_dark),
            wraps: self.wraps,
            is_dark: theme.is_dark,
            is_strong: theme.is_strong,
        };
        Text::new(words, &how, width)
    }

    /// Of the room that they need, up to that width.
    pub fn size(self, words: &str, widest: f64) -> NSSize {
        let size = self.text(words, widest, Theme::default()).size();
        // Words that fit to a hair are cut.
        NSSize::new(size.width.ceil() + 1.0, size.height)
    }

    /// On one line.
    pub fn width(self, words: &str) -> f64 {
        self.wrapped(false).size(words, f64::from(u16::MAX)).width
    }

    /// On one line, in the middle of the height of the room.
    pub fn write(self, words: &str, room: NSRect, theme: Theme) {
        self.text(words, room.size.width, theme).paint_in(room);
    }
}

pub struct Said {
    setting: Setting,
    /// They are never wider.
    widest: f64,
    /// They stand at the end of a row, and end where it ends.
    is_note: bool,
    words: RefCell<String>,
}

define_class!(
    // SAFETY: a view that draws itself, and calls the original of the other
    // method it changes.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Said]
    pub struct Label;

    impl Label {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let mut area = self.bounds();
            let text = self.text(area.size.width);
            if self.ivars().is_note {
                // Its room is a little wider than the words.
                area.origin.x += area.size.width - text.size().width;
            }
            match self.ivars().setting.wraps {
                true => text.paint(area.origin),
                false => text.paint_in(area),
            }
        }

        #[unsafe(method(intrinsicContentSize))]
        fn size(&self) -> NSSize {
            let Said {
                setting, widest, words, ..
            } = self.ivars();
            setting.size(&words.borrow(), *widest)
        }

        #[unsafe(method(setFrameSize:))]
        fn gets_room(&self, size: NSSize) {
            // SAFETY: with what it was called with.
            let () = unsafe { msg_send![super(self), setFrameSize: size] };
            self.tell_the_rest();
        }
    }
);

impl Label {
    pub fn new(setting: Setting, widest: f64, mtm: MainThreadMarker) -> Retained<Label> {
        Label::made(setting, widest, false, mtm)
    }

    pub fn note(widest: f64, mtm: MainThreadMarker) -> Retained<Label> {
        Label::made(Setting::of(Style::Label), widest, true, mtm)
    }

    fn made(setting: Setting, widest: f64, is_note: bool, mtm: MainThreadMarker) -> Retained<Label> {
        let label = Label::alloc(mtm).set_ivars(Said {
            setting,
            widest,
            is_note,
            words: RefCell::default(),
        });
        // SAFETY: `init` of an NSView.
        let label: Retained<Label> = unsafe { msg_send![super(label), init] };
        label.setAccessibilityElement(true);
        // SAFETY: a constant of AppKit.
        label.setAccessibilityRole(Some(unsafe { NSAccessibilityStaticTextRole }));
        label
    }

    pub fn say(&self, words: &str) {
        let was = self.ivars().words.replace(words.to_owned());
        if was == words {
            return;
        }
        // SAFETY: words are what a text has.
        unsafe { self.setAccessibilityValue(Some(&NSString::from_str(&spoken(words)))) };
        self.invalidateIntrinsicContentSize();
        self.setNeedsDisplay(true);
        self.tell_the_rest();
    }

    /// All of what is cut, under the pointer.
    fn tell_the_rest(&self) {
        let is_cut = self.text(self.bounds().size.width).is_cut();
        let words = is_cut.then(|| NSString::from_str(&spoken(&self.ivars().words.borrow())));
        self.setToolTip(words.as_deref());
    }

    fn text(&self, width: f64) -> Text {
        let Said { setting, words, .. } = self.ivars();
        setting.text(&words.borrow(), width, Theme::of(self))
    }
}
