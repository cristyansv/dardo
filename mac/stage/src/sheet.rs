//! A view to lay other views on. It counts from its top, as everything here
//! does.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::NSView;
use objc2_foundation::NSSize;
use objc2_quartz_core::CALayer;

use crate::geometry::Size;
use crate::paint::rect;

define_class!(
    // SAFETY: a view may have subclasses, and this one keeps nothing.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    pub(crate) struct Sheet;

    impl Sheet {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

impl Sheet {
    pub fn new(main: MainThreadMarker, size: Size) -> Retained<Sheet> {
        let sheet = Sheet::alloc(main).set_ivars(());
        // SAFETY: a view is made with its frame.
        let sheet: Retained<Sheet> = unsafe { msg_send![super(sheet), initWithFrame: rect(size.at(0.0, 0.0))] };
        sheet.setWantsLayer(true);
        sheet
    }

    /// Under all the views that are on it.
    pub fn show(&self, layer: &CALayer) {
        self.layer().expect("it has asked for one").addSublayer(layer);
    }

    /// With all that is on it. Gives back how large it is then.
    pub fn grow(&self, by: f64) -> Size {
        let usual = self.frame().size;
        let size = Size::new(usual.width, usual.height).times(by);
        self.setFrameSize(NSSize::new(size.w, size.h));
        self.setBoundsSize(usual);
        size
    }
}
