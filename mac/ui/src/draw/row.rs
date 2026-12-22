//! A row on the screen.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSControl, NSControlStateValueOff, NSControlStateValueOn, NSImage, NSImageView,
    NSLayoutAttribute, NSLineBreakMode, NSStackView, NSTextAlignment, NSTextField, NSUserInterfaceLayoutOrientation,
    NSView,
};
use objc2_foundation::{NSString, ns_string};

use super::control::{ControlView, hug, resist, stretches};
use super::look;
use super::target::{Act, Target};
use crate::page::{Do, Gap, Kind, Look, Mark, Row, Style, Tone};

const HEIGHT: f64 = 24.0;
const MARK: f64 = 14.0;
const GAP: f64 = 8.0;

pub struct RowView {
    row: Row,
    view: Retained<NSStackView>,
    mark: Option<Retained<NSImageView>>,
    /// A label, or a button when they can be clicked.
    words: Retained<NSControl>,
    target: Option<Retained<Target>>,
    note: Retained<NSTextField>,
    controls: Vec<ControlView>,
}

impl RowView {
    pub fn new(row: Row, width: f64, act: &Act, mtm: MainThreadMarker) -> RowView {
        let view = NSStackView::new(mtm);
        view.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        view.setSpacing(GAP);
        view.setAlignment(match row.wraps {
            true => NSLayoutAttribute::Top,
            false => NSLayoutAttribute::CenterY,
        });
        let mark = row.mark.filter(|mark| !matches!(mark, Mark::Chosen(_))).map(|_| {
            let image = NSImageView::new(mtm);
            image.widthAnchor().constraintEqualToConstant(MARK).setActive(true);
            view.addArrangedSubview(&image);
            image
        });
        let target = row
            .press
            .clone()
            .map(|press| Target::new(pressed(press), act.clone(), mtm));
        let words = match (row.mark, &target) {
            (Some(Mark::Chosen(_)), target) => radio(target.as_deref(), mtm),
            (_, Some(target)) => link(row.style, target, mtm),
            (_, None) => text(&row, width - mark.as_ref().map_or(0.0, |_| MARK + GAP), mtm),
        };
        let note = label(Style::Label, mtm);
        let takes_all = row.words.is_empty() && row.controls.first().is_some_and(stretches);
        // The words give way, and the controls stand at the right edge.
        hug(&words, 1.0);
        resist(&words, 250.0);
        if !takes_all {
            view.addArrangedSubview(&words);
        }
        view.addArrangedSubview(&note);
        let room = match (takes_all, row.controls.len()) {
            (false, _) => None,
            (true, 1) => Some(width),
            (true, _) => Some(width - HEIGHT - GAP),
        };
        let controls = row.controls.iter().cloned();
        let controls: Vec<ControlView> = controls
            .map(|control| ControlView::new(control, room, act, mtm))
            .collect();
        for (place, control) in controls.iter().enumerate() {
            hug(&control.view, if takes_all && place == 0 { 1.0 } else { 251.0 });
            view.addArrangedSubview(&control.view);
        }
        if row.style == Style::Body && !row.wraps {
            let height = view.heightAnchor().constraintGreaterThanOrEqualToConstant(HEIGHT);
            height.setActive(true);
        }
        let made = RowView {
            row,
            view,
            mark,
            words,
            target,
            note,
            controls,
        };
        made.set(&made.row);
        made
    }

    pub fn update(&mut self, row: Row, is_news: bool) {
        if row != self.row {
            self.set(&row);
        }
        if let (Some(target), Some(press)) = (&self.target, &row.press) {
            target.does(pressed(press.clone()));
        }
        for (view, control) in self.controls.iter_mut().zip(&row.controls) {
            view.update(control.clone(), is_news);
        }
        self.row = row;
    }

    fn set(&self, row: &Row) {
        let words = NSString::from_str(&row.words);
        match self.words.downcast_ref::<NSButton>() {
            Some(button) => {
                button.setTitle(&words);
                button.setState(match row.mark {
                    Some(Mark::Chosen(true)) => NSControlStateValueOn,
                    _ => NSControlStateValueOff,
                });
            }
            None => self.words.setStringValue(&words),
        }
        self.note.setStringValue(&NSString::from_str(&row.note));
        self.note.setHidden(row.note.is_empty());
        if let (Some(image), Some(mark)) = (&self.mark, row.mark) {
            set_mark(image, mark);
        }
    }

    /// It can have the same views: a field keeps its text and the keyboard.
    pub fn is_like(&self, row: &Row) -> bool {
        let is_radio = |mark| matches!(mark, Mark::Chosen(_));
        let shape = |row: &Row| {
            (
                row.mark.map(is_radio),
                row.words.is_empty(),
                row.style,
                row.wraps,
                row.press.is_some(),
                row.controls.len(),
            )
        };
        shape(&self.row) == shape(row)
            && (self.controls.iter().zip(&row.controls)).all(|(view, control)| view.is_like(control))
    }

    /// The first one to write in.
    pub fn field(&self) -> Option<Retained<NSView>> {
        let field = self.controls.iter().find(|control| control.is_field());
        field.map(|field| field.view.clone())
    }

    pub fn gap(&self) -> Gap {
        self.row.gap
    }

    pub fn view(&self) -> &NSView {
        &self.view
    }
}

fn pressed(press: Do<()>) -> Kind {
    let (title, look) = (String::new(), Look::Plain);
    Kind::Button { title, look, press }
}

/// Words that can be clicked.
fn link(style: Style, target: &Target, mtm: MainThreadMarker) -> Retained<NSControl> {
    // SAFETY: the target has that method, and is there for as long as the
    // button: both are of the same `RowView`.
    let link = unsafe { NSButton::buttonWithTitle_target_action(ns_string!(""), Some(target), Some(sel!(act:)), mtm) };
    link.setBordered(false);
    link.setAlignment(NSTextAlignment::Left);
    link.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    link.setFont(Some(&look::font(style)));
    link.into_super()
}

/// `target`: `None` for one that cannot be chosen now.
fn radio(target: Option<&Target>, mtm: MainThreadMarker) -> Retained<NSControl> {
    let target = target.map(|target| target as &AnyObject);
    // SAFETY: as for a link.
    let radio = unsafe { NSButton::radioButtonWithTitle_target_action(ns_string!(""), target, Some(sel!(act:)), mtm) };
    radio.setEnabled(target.is_some());
    radio.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    radio.setFont(Some(&look::font(Style::Body)));
    radio.into_super()
}

fn text(row: &Row, room: f64, mtm: MainThreadMarker) -> Retained<NSControl> {
    if !row.wraps {
        return label(row.style, mtm).into_super();
    }
    let sentence = NSTextField::wrappingLabelWithString(ns_string!(""), mtm);
    sentence.setPreferredMaxLayoutWidth(room);
    dress(&sentence, row.style);
    sentence.into_super()
}

fn label(style: Style, mtm: MainThreadMarker) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(ns_string!(""), mtm);
    label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    // All of it, under the pointer.
    label.setAllowsExpansionToolTips(true);
    dress(&label, style);
    label
}

fn dress(text: &NSTextField, style: Style) {
    text.setFont(Some(&look::font(style)));
    text.setTextColor(Some(&look::ink(style)));
}

fn set_mark(view: &NSImageView, mark: Mark) {
    let (symbol, says, tone) = match mark {
        Mark::Dot(tone) => (ns_string!("circle.fill"), None, tone),
        Mark::Done => (ns_string!("checkmark"), Some(ns_string!("Done")), Tone::Good),
        Mark::Failed => (ns_string!("xmark"), Some(ns_string!("Not done")), Tone::Waits),
        // The button that has the words shows it.
        Mark::Chosen(_) => return,
    };
    view.setImage(NSImage::imageWithSystemSymbolName_accessibilityDescription(symbol, says).as_deref());
    view.setContentTintColor(Some(&look::tone(tone)));
    view.setAccessibilityElement(says.is_some());
}
