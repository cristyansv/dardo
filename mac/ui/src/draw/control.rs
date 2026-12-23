//! A control of a row: its view, and what that shows now.

use std::mem::{Discriminant, discriminant};

use objc2::rc::Retained;
use objc2::{DowncastTarget, MainThreadMarker};
use objc2_app_kit::{NSAccessibility, NSLayoutConstraintOrientation, NSTextField, NSView};
use objc2_foundation::NSString;

use super::button::Button;
use super::dart;
use super::drawn::Drawn;
use super::field;
use super::line::draw_time;
use super::make::{DART, make};
use super::menu::Menu;
use super::stepper::Stepper;
use super::target::{Act, Target};
use crate::page::{Control, Kind, Light, Look};

pub struct ControlView {
    control: Control,
    pub view: Retained<NSView>,
    target: Retained<Target>,
}

impl ControlView {
    /// `room`: what there is of the line, when nothing else is on it.
    pub fn new(control: Control, room: Option<f64>, act: &Act, mtm: MainThreadMarker) -> ControlView {
        let target = Target::new(control.kind.clone(), act.clone(), mtm);
        let view = make(&control.kind, room, &target, mtm);
        let made = ControlView { control, view, target };
        made.name();
        made.set(&made.control);
        made
    }

    /// For who hears it.
    fn name(&self) {
        let field = self.field();
        let named = field.as_deref().map_or(&*self.view, |field| field);
        let name = NSString::from_str(&self.control.name);
        named.setAccessibilityLabel(Some(&name));
        match &self.control.kind {
            // Of a picture without a name there is nothing to say.
            Kind::Dart => named.setAccessibilityElement(false),
            Kind::Time(_) => named.setAccessibilityElement(true),
            _ => {}
        }
    }

    /// `is_news`: the app says so. Until then, what the user did stays.
    pub fn update(&mut self, control: Control, is_news: bool) {
        if is_news || control.kind != self.control.kind {
            self.set(&control);
        }
        self.target.does(control.kind.clone());
        self.control = control;
    }

    /// What one writes in.
    pub fn field(&self) -> Option<Retained<NSTextField>> {
        if !matches!(self.control.kind, Kind::Field { .. }) {
            return None;
        }
        let inside = self.view.subviews();
        let inside = inside.iter().find_map(|view| view.downcast::<NSTextField>().ok());
        inside.or_else(|| self.view.clone().downcast().ok())
    }

    /// It can have the same view.
    pub fn is_like(&self, control: &Control) -> bool {
        self.control.name == control.name && shape(&self.control.kind) == shape(&control.kind)
    }

    /// Only what is not so already: setting it again can take the user's place.
    fn set(&self, control: &Control) {
        match &control.kind {
            Kind::Button { title, .. } => self.made::<Button>().say(title),
            Kind::Switch { is_on, .. } => {
                let button: &Button = self.made();
                button.say(&control.name);
                button.turn(*is_on);
            }
            Kind::Field { text, hint, .. } => {
                if let Some(field) = self.field() {
                    field::show(&field, text, hint);
                }
            }
            Kind::Choice { options, chosen, .. } => self.made::<Menu>().show(options, *chosen),
            Kind::Seconds { seconds, .. } => self.made::<Stepper>().show(*seconds),
            Kind::Time(shares) => {
                let shares = *shares;
                self.made::<Drawn>().show(Box::new(move |area| draw_time(area, shares)));
            }
            Kind::Dart => self
                .made::<Drawn>()
                .show(Box::new(|area| dart::draw(area, DART, Light::Usual))),
        }
    }

    /// A view is made for one kind of control and never gets another.
    fn made<T: DowncastTarget>(&self) -> &T {
        self.view.downcast_ref().expect("the view that was made for it")
    }
}

/// What asks for another view.
fn shape(kind: &Kind) -> (Discriminant<Kind>, Option<Look>) {
    let look = match kind {
        Kind::Button { look, .. } => Some(*look),
        _ => None,
    };
    (discriminant(kind), look)
}

/// Whether it takes a line that has no words.
pub fn stretches(control: &Control) -> bool {
    matches!(control.kind, Kind::Field { .. } | Kind::Switch { .. })
}

pub fn hug(view: &NSView, priority: f32) {
    view.setContentHuggingPriority_forOrientation(priority, NSLayoutConstraintOrientation::Horizontal);
}

pub fn resist(view: &NSView, priority: f32) {
    view.setContentCompressionResistancePriority_forOrientation(priority, NSLayoutConstraintOrientation::Horizontal);
}
