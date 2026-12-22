//! A button on an answer's card.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSAccessibility, NSButton, NSEvent, NSTrackingArea, NSTrackingAreaOptions};
use objc2_foundation::NSString;
use objc2_quartz_core::CALayer;

use crate::geometry::Size;
use crate::layout::Row;
use crate::paint::{Canvas, Style, Words, colour, rect};

pub(super) const HEIGHT: f64 = 22.0;

pub(super) struct State {
    canvas: Canvas,
    press: Box<dyn Fn(&Button)>,
}

define_class!(
    // SAFETY: a button may have subclasses, and this one is not dropped in a
    // way of its own.
    #[unsafe(super(NSButton))]
    #[thread_kind = MainThreadOnly]
    #[ivars = State]
    pub(super) struct Button;

    impl Button {
        #[unsafe(method(press:))]
        fn press(&self, _from: Option<&AnyObject>) {
            (self.ivars().press)(self);
        }

        /// Its window is seldom the one with the keyboard.
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.shade(0.12);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.shade(0.06);
        }
    }
);

impl Button {
    /// `says`: to who hears it, and to who wonders what it does.
    pub fn new(
        main: MainThreadMarker,
        canvas: Canvas,
        says: &str,
        press: impl Fn(&Button) + 'static,
    ) -> Retained<Button> {
        let state = State {
            canvas,
            press: Box::new(press),
        };
        let button = Button::alloc(main).set_ivars(state);
        // SAFETY: a button is made without anything.
        let button: Retained<Button> = unsafe { msg_send![super(button), init] };
        button.setTitle(&NSString::new());
        button.setBordered(false);
        button.setWantsLayer(true);
        let says = NSString::from_str(says);
        button.setToolTip(Some(&says));
        button.setAccessibilityLabel(Some(&says));
        // SAFETY: the button has this method, and it holds itself weakly.
        unsafe {
            button.setTarget(Some(&button));
            button.setAction(Some(sel!(press:)));
        }
        let options = NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::ActiveAlways
            | NSTrackingAreaOptions::InVisibleRect;
        // SAFETY: the owner takes these events, and it lives as long as its
        // area. Nothing goes with them.
        let area = unsafe {
            NSTrackingArea::initWithRect_options_owner_userInfo(
                NSTrackingArea::alloc(),
                button.bounds(),
                options,
                Some(&button),
                None,
            )
        };
        button.addTrackingArea(&area);
        button.shade(0.06);
        button
    }

    /// It gets as wide as what is on it.
    pub fn show(&self, symbol: &str, title: Option<&str>) {
        let canvas = self.ivars().canvas;
        let ink = canvas.look.pale_ink();
        let mut row = Row::new(if title.is_some() { 8.0 } else { 5.0 }, HEIGHT);
        let mut parts: Vec<Retained<CALayer>> = Vec::new();
        parts.extend(canvas.symbol(symbol, ink, 10.0, row.put(Size::new(12.0, 12.0))));
        if let Some(title) = title {
            row.skip(4.0);
            let words = Words::new(title, Style::Label, ink);
            parts.push(canvas.line(&words, row.put(words.line(200.0))).into_super());
            row.skip(4.0);
        }
        row.skip(5.0);
        let size = row.size();
        let face = canvas.group();
        face.setFrame(rect(size.at(0.0, 0.0)));
        for part in parts {
            face.addSublayer(&part);
        }
        if let Some(layer) = self.layer() {
            layer.setCornerRadius(HEIGHT / 2.0);
            // SAFETY: only the main thread changes these layers.
            let old = unsafe { layer.sublayers() };
            for old in old.iter().flatten() {
                old.removeFromSuperlayer();
            }
            layer.addSublayer(&face);
        }
        let mut area = self.frame();
        (area.size.width, area.size.height) = (size.w, size.h);
        self.setFrame(area);
    }

    fn shade(&self, ink: f64) {
        if let Some(layer) = self.layer() {
            layer.setBackgroundColor(Some(&colour(self.ivars().canvas.look.ink().faded(ink))));
        }
    }
}
