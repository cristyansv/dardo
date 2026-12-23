//! What one presses: AppKit's own button, with a face of ours.

use std::cell::{Cell, RefCell};
use std::ptr;

use objc2::rc::Retained;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilitySwitchSubrole, NSButton, NSButtonType, NSControlStateValueOff,
    NSControlStateValueOn, NSEvent, NSFocusRingType, NSTrackingArea, NSTrackingAreaOptions, NSView,
};
use objc2_foundation::{NSEdgeInsets, NSRect, NSSize, NSString, ns_string};

use super::faces::{Face, On, State};
use super::look::Theme;
use super::target::Target;
use crate::page::Light;

pub struct Ivars {
    face: Face,
    /// AppKit has no words of ours: it would draw them too.
    on: RefCell<On>,
    /// Than one that has only its words.
    taller: Cell<f64>,
    is_near: Cell<bool>,
}

define_class!(
    // SAFETY: a button that draws itself. It calls the originals of the other
    // methods it changes.
    #[unsafe(super(NSButton))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    pub struct Button;

    impl Button {
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let state = State {
                is_on: self.state() == NSControlStateValueOn,
                is_near: self.is_lit(),
                is_down: self.isHighlighted(),
                is_enabled: self.isEnabled(),
                theme: Theme::of(self),
            };
            self.ivars().face.draw(self.bounds(), &self.ivars().on.borrow(), state);
        }

        #[unsafe(method(wantsUpdateLayer))]
        fn draws_no_layer(&self) -> bool {
            false
        }

        #[unsafe(method(intrinsicContentSize))]
        fn size(&self) -> NSSize {
            let Ivars { face, on, taller, .. } = self.ivars();
            let NSSize { width, height } = face.size(&on.borrow());
            NSSize::new(width, height + taller.get())
        }

        #[unsafe(method(alignmentRectInsets))]
        fn insets(&self) -> NSEdgeInsets {
            let beyond = self.ivars().face.beyond();
            NSEdgeInsets { top: 0.0, left: beyond, bottom: 0.0, right: beyond }
        }

        #[unsafe(method(focusRingMaskBounds))]
        fn ring(&self) -> NSRect {
            self.bounds()
        }

        #[unsafe(method(drawFocusRingMask))]
        fn draw_ring(&self) {
            self.ivars().face.outline(self.bounds()).fill();
        }

        #[unsafe(method(mouseEntered:))]
        fn comes_near(&self, _: &NSEvent) {
            self.is_near(true);
        }

        #[unsafe(method(mouseExited:))]
        fn goes_away(&self, _: &NSEvent) {
            self.is_near(false);
        }

        #[unsafe(method(becomeFirstResponder))]
        fn gets_keyboard(&self) -> bool {
            NSView::setNeedsDisplay(self, true);
            // SAFETY: with what it was called with.
            unsafe { msg_send![super(self), becomeFirstResponder] }
        }

        #[unsafe(method(resignFirstResponder))]
        fn loses_keyboard(&self) -> bool {
            NSView::setNeedsDisplay(self, true);
            // SAFETY: with what it was called with.
            unsafe { msg_send![super(self), resignFirstResponder] }
        }

        /// The click that brings the window to the front counts too.
        #[unsafe(method(acceptsFirstMouse:))]
        fn takes_the_first_click(&self, _: Option<&NSEvent>) -> bool {
            true
        }
    }
);

impl Button {
    pub fn new(face: Face, target: &Target, mtm: MainThreadMarker) -> Retained<Button> {
        let button = Button::alloc(mtm).set_ivars(Ivars {
            face,
            on: RefCell::default(),
            taller: Cell::new(0.0),
            is_near: Cell::new(false),
        });
        // SAFETY: `init` of an NSButton.
        let button: Retained<Button> = unsafe { msg_send![super(button), init] };
        // What it does, and what VoiceOver says it is.
        button.setButtonType(match face {
            Face::Switch | Face::Turn => NSButtonType::Switch,
            _ => NSButtonType::MomentaryPushIn,
        });
        if matches!(face, Face::Switch | Face::Turn) {
            // SAFETY: a constant of AppKit.
            button.setAccessibilitySubrole(Some(unsafe { NSAccessibilitySwitchSubrole }));
        }
        if face == Face::Primary {
            button.setKeyEquivalent(ns_string!("\r"));
        }
        if face.is_row() {
            // What it lies on then says it.
            button.setFocusRingType(NSFocusRingType::None);
        }
        button.setBordered(false);
        button.setTitle(ns_string!(""));
        // SAFETY: the target has that method, and is there for as long as the
        // button: whoever has the one has the other.
        unsafe {
            button.setTarget(Some(target));
            button.setAction(Some(sel!(act:)));
        }
        watch(&button);
        button
    }

    pub fn say(&self, words: &str) {
        words.clone_into(&mut self.ivars().on.borrow_mut().words);
        self.invalidateIntrinsicContentSize();
        NSView::setNeedsDisplay(self, true);
    }

    pub fn mark(&self, dart: Option<Light>) {
        self.ivars().on.borrow_mut().dart = dart;
        NSView::setNeedsDisplay(self, true);
    }

    pub fn note(&self, note: &str) {
        note.clone_into(&mut self.ivars().on.borrow_mut().note);
        NSView::setNeedsDisplay(self, true);
    }

    /// `inside`: the room of the row, with the switch.
    pub fn explain(&self, about: &str, inside: f64) {
        let Ivars { face, on, taller, .. } = self.ivars();
        about.clone_into(&mut on.borrow_mut().about);
        taller.set(face.taller(about, inside));
        let help = (!about.is_empty()).then(|| NSString::from_str(&about.replace('\n', " ")));
        self.setAccessibilityHelp(help.as_deref());
        self.invalidateIntrinsicContentSize();
        NSView::setNeedsDisplay(self, true);
    }

    pub fn turn(&self, is_on: bool) {
        let state = match is_on {
            true => NSControlStateValueOn,
            false => NSControlStateValueOff,
        };
        if self.state() != state {
            self.setState(state);
        }
    }

    /// It is all of a row, as in a menu.
    pub fn is_row(&self) -> bool {
        self.ivars().face.is_row()
    }

    pub fn has_keyboard(&self) -> bool {
        let writer = self.window().and_then(|window| window.firstResponder());
        writer.is_some_and(|writer| ptr::eq(&raw const *writer, (&raw const *self).cast()))
    }

    fn is_lit(&self) -> bool {
        match self.is_row() {
            true => self.has_keyboard(),
            false => self.ivars().is_near.get(),
        }
    }

    /// The keyboard goes on from the row under the pointer, so that no other
    /// one is lit.
    fn is_near(&self, is_near: bool) {
        self.ivars().is_near.set(is_near);
        NSView::setNeedsDisplay(self, true);
        if let Some(window) = self.window().filter(|_| self.is_row()) {
            window.makeFirstResponder(is_near.then_some(self));
        }
    }
}

/// It hears when the pointer comes and goes.
pub fn watch(view: &NSView) {
    track(view, NSTrackingAreaOptions::empty());
}

/// And each time that it moves meanwhile.
pub fn watch_closely(view: &NSView) {
    track(view, NSTrackingAreaOptions::MouseMoved);
}

fn track(view: &NSView, more: NSTrackingAreaOptions) {
    let options = NSTrackingAreaOptions::MouseEnteredAndExited
        | NSTrackingAreaOptions::ActiveInActiveApp
        | NSTrackingAreaOptions::InVisibleRect
        | more;
    // SAFETY: the owner takes these events, and it lives as long as its area.
    // Nothing goes with them.
    let area = unsafe {
        NSTrackingArea::initWithRect_options_owner_userInfo(
            NSTrackingArea::alloc(),
            view.bounds(),
            options,
            Some(view),
            None,
        )
    };
    view.addTrackingArea(&area);
}
