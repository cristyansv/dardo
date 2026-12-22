//! A capsule that one writes in, and the light around it for as long as one
//! does.

use std::cell::Cell;

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::NSView;
use objc2_foundation::{NSEdgeInsets, NSRect};

use super::drawn::around;
use super::look::{INK, LINE, Theme, WELL, lit};
use super::shapes::{capsule, fill, glowing, rim, within};

/// Around the capsule, for its light.
const GLOW: f64 = 6.0;

define_class!(
    // SAFETY: a view that draws itself under what is in it.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Cell<bool>]
    pub struct Well;

    impl Well {
        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let area = within(self.bounds(), GLOW);
            let shape = capsule(area);
            let is_strong = Theme::of(self).is_strong;
            if !self.ivars().get() {
                fill(&shape, WELL);
                let line = if is_strong { INK } else { LINE };
                return rim(area, capsule, &[line, line], 0.0, 1.0);
            }
            glowing(lit()[1].faded(0.55), GLOW, 0.0, || rim(area, capsule, &lit(), 0.0, 1.5));
            fill(&shape, WELL);
        }

        #[unsafe(method(alignmentRectInsets))]
        fn insets(&self) -> NSEdgeInsets {
            around(GLOW)
        }
    }
);

impl Well {
    pub fn new(mtm: MainThreadMarker) -> Retained<Well> {
        let well = Well::alloc(mtm).set_ivars(Cell::new(false));
        // SAFETY: `init` of an NSView.
        unsafe { msg_send![super(well), init] }
    }

    /// It holds this, so far from its ends and in the middle of its height.
    pub fn hold(&self, view: &NSView, [left, right]: [f64; 2], height: f64) {
        self.addSubview(view);
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
        let constraints = [
            view.leadingAnchor()
                .constraintEqualToAnchor_constant(&self.leadingAnchor(), left),
            view.trailingAnchor()
                .constraintEqualToAnchor_constant(&self.trailingAnchor(), -right),
            view.centerYAnchor().constraintEqualToAnchor(&self.centerYAnchor()),
            self.heightAnchor().constraintEqualToConstant(height),
        ];
        constraints.iter().for_each(|constraint| constraint.setActive(true));
    }

    pub fn light(&self, is_lit: bool) {
        self.ivars().set(is_lit);
        self.setNeedsDisplay(true);
    }
}
