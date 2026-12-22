//! A control of a row: AppKit's own, and what it shows now.

use objc2::rc::Retained;
use objc2::{DowncastTarget, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSColor, NSControlStateValueOff, NSControlStateValueOn, NSImage,
    NSLayoutConstraintOrientation, NSMenuItem, NSPopUpButton, NSProgressIndicator, NSSegmentedControl, NSSlider,
    NSSwitch, NSTextField, NSView,
};
use objc2_foundation::NSString;

use super::look;
use super::make::make;
use super::parts::{self, Parts};
use super::reading::Reading;
use super::target::{Act, Target};
use crate::page::{Control, Kind, Look, Tone};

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
        view.setAccessibilityLabel(Some(&NSString::from_str(&control.name)));
        set(&view, &control);
        ControlView { control, view, target }
    }

    /// `is_news`: the app says so. Until then, what the user did stays.
    pub fn update(&mut self, control: Control, is_news: bool) {
        if is_news || control.kind != self.control.kind {
            set(&self.view, &control);
        }
        self.target.does(control.kind.clone());
        self.control = control;
    }

    pub fn is_field(&self) -> bool {
        matches!(self.control.kind, Kind::Field { .. })
    }

    /// It can have the same view.
    pub fn is_like(&self, control: &Control) -> bool {
        self.control.name == control.name
            && std::mem::discriminant(&self.control.kind) == std::mem::discriminant(&control.kind)
    }
}

/// Only what is not so already: setting it again can take the user's place.
fn set(view: &NSView, control: &Control) {
    match &control.kind {
        Kind::Button { title, look, .. } => {
            let button: &NSButton = as_made(view);
            match look {
                Look::Symbol(symbol) => set_symbol(button, symbol, &control.name),
                _ => button.setTitle(&NSString::from_str(title)),
            }
        }
        Kind::Hold { symbol, is_held, .. } => {
            let button: &NSButton = as_made(view);
            set_symbol(button, symbol, &control.name);
            let color = match is_held {
                true => look::tone(Tone::Busy),
                false => NSColor::secondaryLabelColor(),
            };
            button.setContentTintColor(Some(&color));
        }
        Kind::Switch { is_on, .. } => {
            let state = match is_on {
                true => NSControlStateValueOn,
                false => NSControlStateValueOff,
            };
            let switch: &NSSwitch = as_made(view);
            if switch.state() != state {
                switch.setState(state);
            }
        }
        Kind::Field { text, hint, .. } => {
            let field: &NSTextField = as_made(view);
            if field.stringValue().to_string() != *text {
                field.setStringValue(&NSString::from_str(text));
            }
            field.setPlaceholderString(Some(&NSString::from_str(hint)));
        }
        Kind::Choice {
            options,
            chosen,
            is_open: true,
            ..
        } => {
            let segments: &NSSegmentedControl = as_made(view);
            segments.setSegmentCount(options.len() as isize);
            for (place, option) in options.iter().enumerate() {
                segments.setLabel_forSegment(&NSString::from_str(option), place as isize);
            }
            segments.setSelectedSegment(chosen.map_or(-1, |place| place as isize));
        }
        Kind::Choice {
            options,
            chosen,
            is_open: false,
            ..
        } => {
            let menu: &NSPopUpButton = as_made(view);
            if !shows(menu, options) {
                fill(menu, options);
            }
            menu.selectItemAtIndex(chosen.map_or(-1, |place| place as isize));
        }
        Kind::Slider { at, .. } => {
            let slider: &NSSlider = as_made(view);
            if slider.doubleValue() != *at {
                slider.setDoubleValue(*at);
            }
        }
        Kind::Progress(share) => {
            let bar: &NSProgressIndicator = as_made(view);
            bar.setDoubleValue(*share);
        }
        Kind::Parts(parts) => {
            let bar: &Parts = as_made(view);
            bar.show(parts);
        }
        Kind::Painted(painted) => {
            let words: &NSTextField = as_made(view);
            words.setAttributedStringValue(&parts::painted(painted));
        }
        Kind::Reading(text) => {
            let reading: &Reading = as_made(view);
            // The user may have scrolled, and chosen a part of it.
            if reading.text().is_some_and(|shown| shown.string().to_string() != *text) {
                reading.show(text);
            }
        }
        Kind::Drop => {}
    }
}

fn set_symbol(button: &NSButton, symbol: &str, name: &str) {
    let name = NSString::from_str(name);
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(symbol), Some(&name));
    button.setImage(image.as_deref());
    button.setToolTip(Some(&name));
}

fn shows(menu: &NSPopUpButton, options: &[String]) -> bool {
    let titles: Vec<String> = menu.itemTitles().iter().map(|title| title.to_string()).collect();
    titles == options
}

/// Two options may have the same name, which `addItemWithTitle` of the button
/// would make one.
fn fill(menu: &NSPopUpButton, options: &[String]) {
    menu.removeAllItems();
    let Some(items) = menu.menu() else { return };
    for option in options {
        let item = NSMenuItem::new(menu.mtm());
        item.setTitle(&NSString::from_str(option));
        items.addItem(&item);
    }
}

/// A view is made for one kind of control and never gets another.
fn as_made<T: DowncastTarget>(view: &NSView) -> &T {
    view.downcast_ref().expect("the view that was made for it")
}

/// Whether it takes a line that has no words.
pub fn stretches(control: &Control) -> bool {
    matches!(
        control.kind,
        Kind::Choice { is_open: true, .. } | Kind::Field { .. } | Kind::Painted(_) | Kind::Reading(_) | Kind::Drop
    )
}

pub fn hug(view: &NSView, priority: f32) {
    view.setContentHuggingPriority_forOrientation(priority, NSLayoutConstraintOrientation::Horizontal);
}

pub fn resist(view: &NSView, priority: f32) {
    view.setContentCompressionResistancePriority_forOrientation(priority, NSLayoutConstraintOrientation::Horizontal);
}
