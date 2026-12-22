//! AppKit's control for each kind of ours, before it shows anything.

use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityImageRole, NSButton, NSCellImagePosition, NSColor, NSControl, NSControlSize,
    NSImageAlignment, NSImageView, NSPopUpButton, NSProgressIndicator, NSSecureTextField, NSSegmentDistribution,
    NSSegmentSwitchTracking, NSSegmentedControl, NSSlider, NSSwitch, NSTextField, NSTextFieldBezelStyle, NSView,
};
use objc2_foundation::ns_string;

use super::dart;
use super::hold::HoldButton;
use super::look;
use super::parts::Parts;
use super::reading::Reading;
use super::target::Target;
use crate::page::{Kind, Look, Style};

const SYMBOL: f64 = 24.0;
const DART: f64 = 48.0;
/// Of a slider, and of what shows progress.
const BAR: f64 = 150.0;
const PARTS: f64 = 180.0;
/// Of a field with words before it.
const FIELD: f64 = 240.0;
/// A menu is as wide as its longest option, up to here.
const MENU: f64 = 260.0;

/// `room`: what there is of the line, when nothing else is on it.
pub fn make(kind: &Kind, room: Option<f64>, target: &Target, mtm: MainThreadMarker) -> Retained<NSView> {
    match kind {
        Kind::Button { look, .. } => button(*look, target, mtm).into_super().into_super(),
        Kind::Hold { .. } => {
            let button = HoldButton::new(mtm).into_super();
            symbol(&button);
            tells(&button, target);
            button.into_super().into_super()
        }
        Kind::Switch { .. } => {
            let switch = NSSwitch::new(mtm);
            tells(&switch, target);
            switch.into_super().into_super()
        }
        Kind::Field { is_secret, .. } => field(*is_secret, room, target, mtm).into_super().into_super(),
        Kind::Choice { is_open: true, .. } => {
            let segments = NSSegmentedControl::new(mtm);
            segments.setTrackingMode(NSSegmentSwitchTracking::SelectOne);
            segments.setSegmentDistribution(NSSegmentDistribution::FillEqually);
            tells(&segments, target);
            segments.into_super().into_super()
        }
        Kind::Choice { is_open: false, .. } => {
            let menu = NSPopUpButton::new(mtm);
            let width = menu.widthAnchor().constraintLessThanOrEqualToConstant(MENU);
            width.setActive(true);
            tells(&menu, target);
            menu.into_super().into_super().into_super()
        }
        Kind::Slider { from, to, stops, .. } => {
            let slider = NSSlider::new(mtm);
            slider.setMinValue(*from);
            slider.setMaxValue(*to);
            slider.setNumberOfTickMarks(*stops as isize);
            slider.setAllowsTickMarkValuesOnly(*stops > 0);
            // Without stops, every little move would be another choice.
            slider.setContinuous(*stops > 0);
            slider.widthAnchor().constraintEqualToConstant(BAR).setActive(true);
            tells(&slider, target);
            slider.into_super().into_super()
        }
        Kind::Progress(_) => {
            let bar = NSProgressIndicator::new(mtm);
            bar.setIndeterminate(false);
            bar.setMaxValue(1.0);
            bar.widthAnchor().constraintEqualToConstant(BAR).setActive(true);
            bar.into_super()
        }
        Kind::Parts(_) => {
            let bar = Parts::new(mtm);
            bar.widthAnchor().constraintEqualToConstant(PARTS).setActive(true);
            bar.heightAnchor().constraintEqualToConstant(SYMBOL).setActive(true);
            bar.into_super()
        }
        Kind::Painted(_) => {
            let words = NSTextField::labelWithString(ns_string!(""), mtm);
            // Its name says what the colours do.
            // SAFETY: a constant of AppKit.
            words.setAccessibilityRole(Some(unsafe { NSAccessibilityImageRole }));
            words.into_super().into_super()
        }
        Kind::Reading(_) => Reading::new(room.unwrap_or(FIELD), mtm).into_super().into_super(),
        Kind::Dart => {
            let picture = NSImageView::imageViewWithImage(&dart::picture(DART), mtm);
            picture.setImageAlignment(NSImageAlignment::AlignLeft);
            picture.setAccessibilityElement(false);
            picture.into_super().into_super()
        }
    }
}

fn button(look: Look, target: &Target, mtm: MainThreadMarker) -> Retained<NSButton> {
    // SAFETY: nobody is told yet.
    let button = unsafe { NSButton::buttonWithTitle_target_action(ns_string!(""), None, None, mtm) };
    match look {
        Look::Plain => {}
        Look::Primary => {
            button.setBezelColor(Some(&look::primary()));
            // Return presses it.
            button.setKeyEquivalent(ns_string!("\r"));
        }
        Look::Link => {
            button.setBordered(false);
            button.setFont(Some(&look::font(Style::Label)));
            button.setContentTintColor(Some(&look::link()));
        }
        Look::Symbol(_) => symbol(&button),
    }
    tells(&button, target);
    button
}

/// Room for a symbol, and nothing around it.
fn symbol(button: &NSButton) {
    button.setBordered(false);
    button.setImagePosition(NSCellImagePosition::ImageOnly);
    button.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
    button.widthAnchor().constraintEqualToConstant(SYMBOL).setActive(true);
    button.heightAnchor().constraintEqualToConstant(SYMBOL).setActive(true);
}

fn field(is_secret: bool, room: Option<f64>, target: &Target, mtm: MainThreadMarker) -> Retained<NSTextField> {
    let field = match is_secret {
        true => NSSecureTextField::new(mtm).into_super(),
        false => NSTextField::new(mtm),
    };
    field.setBezelStyle(NSTextFieldBezelStyle::RoundedBezel);
    field.setUsesSingleLineMode(true);
    if let Some(cell) = field.cell() {
        cell.setScrollable(true);
    }
    match room {
        Some(_) => field.setControlSize(NSControlSize::Large),
        None => field.widthAnchor().constraintEqualToConstant(FIELD).setActive(true),
    }
    // SAFETY: the target is there for as long as the field: both are of the
    // same `ControlView`.
    unsafe { field.setDelegate(Some(ProtocolObject::from_ref(target))) };
    field
}

fn tells(control: &NSControl, target: &Target) {
    // SAFETY: the target has that method, and is there for as long as the
    // control: both are of the same `ControlView`.
    unsafe {
        control.setTarget(Some(target));
        control.setAction(Some(sel!(act:)));
    }
}
