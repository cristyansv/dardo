//! A text to read: set as a page, to select from, to copy and to scroll.

mod scroll;

use freefall_system::Rect;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{ClassType, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSBezierPath, NSEvent, NSEventModifierFlags, NSTextView};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize};

use crate::geometry::{Size, moved};
use crate::paint::{Bar, CAP, Canvas, Capped, Inks, letters_as_they_are, page, rect, underlines};
use crate::sheet::Sheet;
use crate::theme::Look;
use crate::underline::Underline;
pub use scroll::Scroll;

pub(crate) struct Reading {
    pub view: Retained<Scroll>,
    /// Has the text, and under it the lines of what that is about.
    page: Retained<Sheet>,
    text: Retained<Text>,
    lines: Retained<Capped>,
    bars: Vec<Bar>,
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
        let page = Sheet::new(main, Size::new(width, 0.0));
        page.addSubview(&text);
        Reading {
            view: Scroll::new(&page, main),
            page,
            text,
            lines,
            bars: Vec::new(),
        }
    }

    /// Its first line ends so much before the others. To be said before the
    /// text is there.
    pub fn shorten(&self, by: f64, is_from_right: bool) {
        // SAFETY: the view keeps its room as long as it lives.
        let room = unsafe { self.text.textContainer() };
        let Some(room) = room.filter(|_| by > 0.0) else { return };
        let left = if is_from_right { 0.0 } else { room.size().width - by };
        // Only one line is that high up.
        let taken = Size::new(by, 1.0).at(left, 0.0);
        let taken = NSBezierPath::bezierPathWithRect(rect(taken));
        room.setExclusionPaths(&NSArray::from_retained_slice(&[taken]));
    }

    /// Once. Gives back how high all of it is.
    pub fn show(&mut self, words: &str, canvas: Canvas, inks: Inks) -> f64 {
        self.lines.wear(canvas.look);
        // SAFETY: the view keeps its parts as long as it lives.
        let (storage, room) = unsafe { (self.text.textStorage(), self.text.textContainer()) };
        if let Some(storage) = storage {
            storage.setAttributedString(&page(words, canvas, inks));
        }
        let (height, under) = room.map_or((0.0, Vec::new()), |room| {
            self.lines.ensureLayoutForTextContainer(&room);
            let height = self.lines.usedRectForTextContainer(&room).size.height;
            (height, underlines(&self.lines))
        });
        let around = self.text.textContainerInset();
        for line in under {
            let area = moved(line.area, around.width, around.height);
            let bar = Bar::new(canvas, Underline { area, ..line });
            self.page.show(&bar.layer);
            self.bars.push(bar);
        }
        let height = canvas.whole(height) + 2.0 * around.height;
        let size = NSSize::new(self.text.frame().size.width, height);
        self.text.setFrameSize(size);
        self.page.setFrameSize(size);
        height
    }

    /// Into that room. What fits there ends a point before it, which nobody
    /// sees. The system moves the edge of a room to where that is sharp, and
    /// what is a little higher than that would scroll.
    pub fn fit(&self, room: Rect) {
        self.view.setFrame(rect(room));
        let all = self.page.frame().size;
        if all.height <= room.h {
            self.page.setFrameSize(NSSize::new(all.width, room.h - 1.0));
        }
    }

    /// So much of each line under what the text is about.
    pub fn underline(&self, share: f64) {
        self.bars.iter().for_each(|bar| bar.show(share));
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

        /// The system moves it to a whole point, and the first line has to be
        /// as far down as what is beside it.
        #[unsafe(method(textContainerOrigin))]
        fn text_container_origin(&self) -> NSPoint {
            let around = self.textContainerInset();
            NSPoint::new(around.width, around.height)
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
