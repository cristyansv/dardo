//! What the windows are made of: the blurred screen, and our glass over it.

use freefall_stage::Blur;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAutoresizingMaskOptions, NSBezierPath, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView, NSWorkspace,
};
use objc2_foundation::NSRect;
use objc2_quartz_core::kCACornerCurveContinuous;

use super::look::{EDGE, GLASS, INK, RIM, SOLID, Theme};
use super::plates::draw_plate;
use super::shapes::{blend, fill, plate, rim, within};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Glass {
    /// All of a window, which has corners of its own.
    Window,
    /// A panel with corners that are so round.
    Panel(f64),
    /// A plate in a window, so far from its edges.
    Side(f64),
}

define_class!(
    // SAFETY: a view that draws itself under what is in it.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Glass]
    struct Pane;

    impl Pane {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw(&self, _: NSRect) {
            let whole = self.bounds();
            let is_strong = Theme::of(self).is_strong;
            match *self.ivars() {
                Glass::Window => ground(&NSBezierPath::bezierPathWithRect(whole), is_strong),
                Glass::Panel(round) => {
                    let shape = |area: NSRect| plate(area, round);
                    ground(&shape(whole), is_strong);
                    if is_strong {
                        return rim(whole, shape, &[INK, INK], 0.0, 1.0);
                    }
                    rim(whole, shape, &[EDGE, EDGE], 0.0, 0.5);
                    rim(within(whole, 0.5), shape, &RIM, 90.0, 0.5);
                }
                Glass::Side(edge) => draw_plate(within(whole, edge), is_strong),
            }
        }
    }
);

fn ground(shape: &NSBezierPath, is_strong: bool) {
    let is_solid = is_strong || NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency();
    match is_solid {
        true => fill(shape, SOLID),
        false => blend(shape, &GLASS, 90.0),
    }
}

impl Pane {
    fn new(glass: Glass, mtm: MainThreadMarker) -> Retained<Pane> {
        let pane = Pane::alloc(mtm).set_ivars(glass);
        // SAFETY: `init` of an NSView.
        unsafe { msg_send![super(pane), init] }
    }
}

/// What a window holds: the glass, and this on it.
pub fn pane(glass: Glass, content: &NSView, mtm: MainThreadMarker) -> Retained<NSView> {
    let all = NSView::new(mtm);
    all.setFrameSize(content.frame().size);
    // The words are beside the blur and not in it, where it would mix their
    // colours with those of the screen.
    let blur = match glass {
        Glass::Panel(round) => {
            cut(&all, round);
            let blur = Blur::new(mtm);
            blur.round(round);
            blur.view
        }
        Glass::Window | Glass::Side(_) => behind(mtm),
    };
    for view in [&*blur, &*Pane::new(glass, mtm), content] {
        view.setFrame(all.bounds());
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        all.addSubview(view);
    }
    all
}

/// Nothing in it is seen outside of its corners. macOS draws a shadow and a
/// line around a window in the shape of all that is in it, and the glass of
/// macOS has a faint shadow in its corners while the user is at it: without
/// this, that line is square.
fn cut(all: &NSView, round: f64) {
    all.setWantsLayer(true);
    all.setClipsToBounds(true);
    if let Some(layer) = all.layer() {
        layer.setCornerRadius(round);
        // As those of a `plate`.
        // SAFETY: a constant of QuartzCore.
        layer.setCornerCurve(unsafe { kCACornerCurveContinuous });
    }
}

/// A plate for what stands at the side of a window.
pub fn side(edge: f64, mtm: MainThreadMarker) -> Retained<NSView> {
    Pane::new(Glass::Side(edge), mtm).into_super()
}

fn behind(mtm: MainThreadMarker) -> Retained<NSView> {
    let blur = NSVisualEffectView::new(mtm);
    blur.setMaterial(NSVisualEffectMaterial::UnderWindowBackground);
    blur.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    // It stays glass when the user is elsewhere.
    blur.setState(NSVisualEffectState::Active);
    blur.into_super()
}
