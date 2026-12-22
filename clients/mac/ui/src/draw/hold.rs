//! A button for something that goes on for as long as it is pressed.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSButton, NSEvent};

use super::target::Target;

define_class!(
    /// The space bar and VoiceOver only press a button: they begin with one
    /// press and end with the next.
    // SAFETY: a button that follows the mouse by itself.
    #[unsafe(super(NSButton))]
    #[thread_kind = MainThreadOnly]
    pub struct HoldButton;

    impl HoldButton {
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _: &NSEvent) {
            self.tell(true);
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, _: &NSEvent) {
            self.tell(false);
        }
    }
);

impl HoldButton {
    pub fn new(mtm: MainThreadMarker) -> Retained<HoldButton> {
        // SAFETY: `init` of an NSButton.
        unsafe { msg_send![HoldButton::alloc(mtm), init] }
    }

    fn tell(&self, is_down: bool) {
        self.highlight(is_down);
        let target = self.target().and_then(|target| target.downcast::<Target>().ok());
        if let Some(target) = target {
            target.held(is_down);
        }
    }
}
