//! A text to read: set as a page, to select from, to copy and to scroll.

mod scroll;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{ClassType, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSEvent, NSEventModifierFlags, NSTextView};
use objc2_foundation::{NSPoint, NSRect, NSSize};

use crate::paint::{CAP, Canvas, Capped, Inks, letters_as_they_are, page};
use crate::theme::Look;
pub use scroll::Scroll;

pub struct Reading {
    pub view: Retained<Scroll>,
    text: Retained<Text>,
    lines: Retained<Capped>,
}

impl Reading {
    /// So wide. `around`: what stays free at both sides of its lines, and over
    /// and under them.
    pub fn new(width: f64, around: NSSize, main: MainThreadMarker) -> Reading {
        // SAFETY: it makes one of the class that it is sent to, here on the
        // main thread.
        let text: Retained<Text> = unsafe { msg_send![Text::class(), textViewUsingTextLayoutManager: false] };
        text.setEditable(false);
        text.setDrawsBackground(false);
        text.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(width, 0.0)));
        // AppKit paints nothing beside the room of the lines, and a cap at the
        // start of one begins before its letters.
        text.setTextContainerInset(NSSize::new(around.width - CAP, around.height));
        let lines = Capped::new(Look::default());
        // SAFETY: the view keeps its room as long as it lives.
        let room = unsafe { text.textContainer() }.expect("a text view has one");
        room.replaceLayoutManager(&lines);
        room.setLineFragmentPadding(CAP);
        let view = Scroll::new(&text, main);
        Reading { view, text, lines }
    }

    /// `scale`: of the pixels of its display. Gives back how high all of it is.
    pub fn say(&self, words: &str, is_dark: bool, is_strong: bool, scale: f64) -> f64 {
        let look = Look {
            is_dark,
            is_strong,
            ..Look::default()
        };
        let canvas = Canvas {
            look,
            scale,
            still_at: None,
        };
        let inks = Inks {
            words: look.ink(),
            stressed: look.ink(),
            names: look.ink(),
            signs: look.accent(),
        };
        self.show(words, canvas, inks)
    }

    pub(crate) fn show(&self, words: &str, canvas: Canvas, inks: Inks) -> f64 {
        self.lines.wear(canvas.look);
        // SAFETY: the view keeps its parts as long as it lives.
        let (storage, room) = unsafe { (self.text.textStorage(), self.text.textContainer()) };
        if let Some(storage) = storage {
            storage.setAttributedString(&page(words, canvas, inks));
        }
        let height = room.map_or(0.0, |room| {
            self.lines.ensureLayoutForTextContainer(&room);
            self.lines.usedRectForTextContainer(&room).size.height
        });
        let height = height.ceil() + 2.0 * self.text.textContainerInset().height;
        let width = self.text.frame().size.width;
        self.text.setFrameSize(NSSize::new(width, height));
        height
    }

    /// Its first line shows.
    pub fn begin(&self) {
        self.text.scrollPoint(NSPoint::ZERO);
    }
}

define_class!(
    // SAFETY: a text view may have subclasses, and this one keeps nothing.
    #[unsafe(super(NSTextView))]
    #[thread_kind = MainThreadOnly]
    /// Words can be selected at once, although its window has not the
    /// keyboard yet.
    struct Text;

    impl Text {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw(&self, dirty: NSRect) {
            letters_as_they_are();
            // SAFETY: with what it was called with.
            unsafe { msg_send![super(self), drawRect: dirty] }
        }

        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            self.does(event)
        }
    }
);

impl Text {
    /// The menu bar may be that of another app, or have no such item. What
    /// somebody writes elsewhere in the window is not about it.
    fn does(&self, shortcut: &NSEvent) -> bool {
        type Held = NSEventModifierFlags;
        let any = Held::Command | Held::Shift | Held::Option | Held::Control;
        let is_asked = self
            .window()
            .and_then(|window| window.firstResponder())
            .is_some_and(|asked| {
                let this: &AnyObject = self;
                std::ptr::eq(&raw const *asked as *const AnyObject, this)
            });
        if !is_asked || shortcut.modifierFlags() & any != Held::Command {
            return false;
        }
        let key = shortcut.charactersIgnoringModifiers().map(|key| key.to_string());
        // SAFETY: nobody in particular asks for it.
        match key.as_deref() {
            Some("c") => unsafe { self.copy(None) },
            Some("a") => unsafe { self.selectAll(None) },
            _ => return false,
        }
        true
    }
}
