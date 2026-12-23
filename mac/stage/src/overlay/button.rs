//! A button on a card.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSAccessibility, NSButton, NSCursor, NSEvent, NSTrackingArea, NSTrackingAreaOptions};
use objc2_foundation::NSString;

use crate::geometry::Size;
use crate::paint::{Canvas, colour};

pub(super) const HEIGHT: f64 = 26.0;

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
            self.shade(0.18);
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.shade(0.09);
        }

        /// It may lie on a text, over which the pointer is another one.
        #[unsafe(method(cursorUpdate:))]
        fn cursor_update(&self, _event: &NSEvent) {
            NSCursor::arrowCursor().set();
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
        type Tells = NSTrackingAreaOptions;
        // Only a window with the keyboard asks which pointer it is.
        for options in [
            Tells::MouseEnteredAndExited | Tells::ActiveAlways,
            Tells::CursorUpdate | Tells::ActiveInKeyWindow,
        ] {
            // SAFETY: the owner takes these events, and it lives as long as its
            // area. Nothing goes with them.
            let area = unsafe {
                NSTrackingArea::initWithRect_options_owner_userInfo(
                    NSTrackingArea::alloc(),
                    button.bounds(),
                    options | Tells::InVisibleRect,
                    Some(&button),
                    None,
                )
            };
            button.addTrackingArea(&area);
        }
        button.shade(0.09);
        button
    }

    /// `sign`: by its name in the system.
    pub fn show(&self, sign: &str) {
        let canvas = self.ivars().canvas;
        let area = Size::new(HEIGHT, HEIGHT).at(0.0, 0.0);
        let on = canvas.symbol(sign, canvas.look.ink(), 11.0, area);
        if let Some(layer) = self.layer() {
            layer.setCornerRadius(HEIGHT / 2.0);
            // SAFETY: only the main thread changes these layers.
            let old = unsafe { layer.sublayers() };
            for old in old.iter().flatten() {
                old.removeFromSuperlayer();
            }
            if let Some(on) = on {
                layer.addSublayer(&on);
            }
        }
    }

    fn shade(&self, ink: f64) {
        if let Some(layer) = self.layer() {
            layer.setBackgroundColor(Some(&colour(self.ivars().canvas.look.ink().faded(ink))));
        }
    }
}
