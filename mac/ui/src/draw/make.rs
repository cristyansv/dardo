//! A view for each kind of control, before it shows anything.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2_app_kit::NSView;
use objc2_foundation::NSSize;

use super::button::Button;
use super::drawn::Drawn;
use super::faces::{Face, HEIGHT};
use super::field;
use super::menu::Menu;
use super::stepper::Stepper;
use super::target::Target;
use super::well::Well;
use crate::page::{Kind, Look};

/// The dart where the user meets it.
pub const DART: f64 = 56.0;
/// Over and under it.
const LIFT: f64 = 6.0;
/// Of a line that shows how long something took.
const LINE: f64 = 120.0;
/// Of a field with words before it.
const FIELD: f64 = 240.0;

/// `room`: what there is of the line, when nothing else is on it.
pub fn make(kind: &Kind, room: Option<f64>, target: &Retained<Target>, mtm: MainThreadMarker) -> Retained<NSView> {
    let button = |face: Face| Button::new(face, target, mtm).into_super().into_super().into_super();
    match kind {
        Kind::Button { look, .. } => button(match look {
            Look::Plain => Face::Plain,
            Look::Primary => Face::Primary,
        }),
        Kind::Switch { .. } => button(if room.is_some() { Face::Turn } else { Face::Switch }),
        Kind::Field { .. } => {
            let field = field::make(ProtocolObject::from_ref(&**target), mtm);
            let well = Well::new(mtm);
            well.hold(&field, [14.0, 14.0], HEIGHT + 2.0);
            if room.is_none() {
                well.widthAnchor().constraintEqualToConstant(FIELD).setActive(true);
            }
            well.into_super()
        }
        Kind::Choice { .. } => {
            let menu = Menu::new(target, mtm);
            menu.into_super().into_super().into_super().into_super()
        }
        Kind::Seconds { seconds, .. } => Stepper::new(*seconds, target, mtm).into_super().into_super(),
        Kind::Time(_) => Drawn::new(NSSize::new(LINE, HEIGHT), 0.0, mtm).into_super(),
        Kind::Dart => dart(NSSize::new(DART, DART + 2.0 * LIFT), mtm).into_super(),
    }
}

/// With room for its light around it.
pub fn dart(size: NSSize, mtm: MainThreadMarker) -> Retained<Drawn> {
    Drawn::new(size, 0.4 * size.width, mtm)
}
