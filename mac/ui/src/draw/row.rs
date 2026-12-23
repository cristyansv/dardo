//! A row on the screen.

use freefall_stage::spoken;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSAccessibility, NSLayoutAttribute, NSStackView, NSUserInterfaceLayoutOrientation, NSView};
use objc2_foundation::{NSEdgeInsets, NSString};

use super::button::Button;
use super::control::{ControlView, hug, resist, stretches};
use super::drawn::Drawn;
use super::faces::{Face, HEIGHT};
use super::marks;
use super::target::{Act, Target};
use super::words::{Label, Setting};
use crate::page::{Control, Do, Gap, Ground, Kind, Light, Look, Mark, Row, Style};

const GAP: f64 = 10.0;
/// Over and under a sentence, so that one of a single line is as high as any
/// other row.
const LIFT: f64 = 4.0;

/// The room of a row, and what of it stays free at both ends.
#[derive(Clone, Copy)]
pub struct Room {
    pub width: f64,
    pub pad: f64,
    /// It is never less high, unless it is about the one above it.
    pub least: f64,
}

pub struct RowView {
    row: Row,
    /// The room between what stays free at both ends.
    inside: f64,
    view: Retained<NSView>,
    words: Said,
    note: Retained<Label>,
    mark: Option<Retained<Drawn>>,
    controls: Vec<ControlView>,
}

enum Said {
    Words(Retained<Label>),
    /// All of the row can be pressed, and then tells this one.
    Button(Retained<Button>, Retained<Target>),
}

impl RowView {
    pub fn new(row: Row, room: Room, act: &Act, mtm: MainThreadMarker) -> RowView {
        let line = line(&row, room, mtm);
        let inside = room.width - 2.0 * room.pad;
        let words = said(&row, inside, act, mtm);
        let note = Label::note(inside, mtm);
        let mark = row.mark.filter(|_| dart_on_it(&row).is_none());
        let mark = mark.map(|mark| marks::make(mark, mtm));
        let place = row.mark.map(|mark| place_of(mark, &row));
        let marked = |here: MarkPlace| {
            if let Some(mark) = mark.as_ref().filter(|_| place == Some(here)) {
                line.addArrangedSubview(mark);
            }
        };
        marked(MarkPlace::Begins);
        // Without words the first that can takes the line, and otherwise all
        // of them stand at its right edge.
        let widest = (row.controls.iter().position(stretches)).filter(|_| row.words.is_empty());
        let stands_alone = row.ground == Ground::Window && row.words.is_empty();
        let begins_left = stands_alone && widest.is_none() && !is_way_on(&row);
        if widest.is_none() && !begins_left {
            hug(words.view(), 1.0);
            resist(words.view(), 250.0);
            line.addArrangedSubview(words.view());
        }
        marked(MarkPlace::BeforeTheNote);
        line.addArrangedSubview(&note);
        let rest = || {
            let rest = NSView::new(mtm);
            hug(&rest, 1.0);
            line.addArrangedSubview(&rest);
        };
        if row.ground == Ground::Window && !stands_alone && !row.controls.is_empty() {
            hug(words.view(), 251.0);
            rest();
        }
        let alone = widest.filter(|_| row.controls.len() == 1).map(|_| inside);
        let controls = row.controls.iter().enumerate().map(|(place, control)| {
            let is_widest = widest == Some(place);
            let room = alone.or_else(|| is_widest.then_some(inside - HEIGHT - GAP));
            let made = ControlView::new(control.clone(), room, act, mtm);
            hug(&made.view, if is_widest { 1.0 } else { 251.0 });
            line.addArrangedSubview(&made.view);
            made
        });
        let controls = controls.collect();
        if begins_left {
            rest();
        }
        marked(MarkPlace::Ends);
        let made = RowView {
            row,
            inside,
            view: line.into_super(),
            words,
            note,
            mark,
            controls,
        };
        made.set(&made.row);
        made
    }

    pub fn update(&mut self, row: Row, is_news: bool) {
        if row != self.row {
            self.set(&row);
        }
        if let (Said::Button(_, target), Some(press)) = (&self.words, &row.press) {
            target.does(pressed(press.clone()));
        }
        for (view, control) in self.controls.iter_mut().zip(&row.controls) {
            view.update(control.clone(), is_news);
        }
        self.row = row;
    }

    fn set(&self, row: &Row) {
        let tip = (!row.tip.is_empty()).then(|| NSString::from_str(&row.tip));
        self.view.setToolTip(tip.as_deref());
        // VoiceOver has no pointer to rest there.
        self.note.setAccessibilityHelp(tip.as_deref());
        for control in &self.controls {
            control.view.setAccessibilityHelp(tip.as_deref());
        }
        let mut note = &*row.note;
        match &self.words {
            Said::Words(words) => words.say(&row.words),
            Said::Button(button, _) => {
                button.say(&row.words);
                button.mark(dart_on_it(row));
                let all = [&*row.words, note].into_iter().filter(|part| !part.is_empty());
                let all = spoken(&all.collect::<Vec<_>>().join(", "));
                button.setAccessibilityLabel(Some(&NSString::from_str(&all)));
            }
        }
        if let Some(button) = self.whole() {
            button.note(note);
            button.explain(&row.about, self.inside);
            note = "";
        }
        self.note.say(note);
        self.note.setHidden(note.is_empty());
        if let (Some(view), Some(mark)) = (&self.mark, row.mark) {
            marks::show(view, mark);
        }
    }

    /// It can have the same views: a field keeps its text and the keyboard.
    pub fn is_like(&self, row: &Row) -> bool {
        let shape = |row: &Row| {
            (
                (row.ground, row.style, row.wraps, row.gap == Gap::None),
                row.mark.map(|mark| place_of(mark, row)),
                row.words.is_empty(),
                row.press.is_some(),
                row.controls.len(),
            )
        };
        shape(&self.row) == shape(row)
            && (self.controls.iter().zip(&row.controls)).all(|(view, control)| view.is_like(control))
    }

    /// The button that is all of the row: its name and its note are on it.
    fn whole(&self) -> Option<Retained<Button>> {
        self.buttons().into_iter().find(|button| button.is_row())
    }

    /// What one can press in it.
    pub fn buttons(&self) -> Vec<Retained<Button>> {
        let words = match &self.words {
            Said::Button(button, _) => Some(button.clone()),
            Said::Words(_) => None,
        };
        let controls = self.controls.iter();
        let controls = controls.filter_map(|control| control.view.clone().downcast().ok());
        words.into_iter().chain(controls).collect()
    }

    /// What it lies on, and how far it is from the one above it.
    pub fn place(&self) -> (Ground, Gap) {
        (self.row.ground, self.row.gap)
    }

    pub fn view(&self) -> &NSView {
        &self.view
    }
}

impl Said {
    fn view(&self) -> &NSView {
        match self {
            Said::Words(words) => words,
            Said::Button(button, _) => button,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MarkPlace {
    Begins,
    BeforeTheNote,
    Ends,
}

/// A mark says how what it is at has ended, and the dart begins the row. Not
/// every line of a list has one, and their notes line up all the same.
fn place_of(mark: Mark, row: &Row) -> MarkPlace {
    match mark {
        Mark::Dart(_) => MarkPlace::Begins,
        _ if row.gap == Gap::None => MarkPlace::BeforeTheNote,
        _ => MarkPlace::Ends,
    }
}

/// Where all of the row can be pressed, the dart lights up with its words.
fn dart_on_it(row: &Row) -> Option<Light> {
    match row.mark {
        Some(Mark::Dart(light)) if row.press.is_some() => Some(light),
        _ => None,
    }
}

/// The one thing to do on a page: it stands in the corner of the window.
fn is_way_on(row: &Row) -> bool {
    let is_primary = |control: &Control| {
        matches!(
            control.kind,
            Kind::Button {
                look: Look::Primary,
                ..
            }
        )
    };
    row.ground == Ground::Window && row.words.is_empty() && row.controls.iter().any(is_primary)
}

fn line(row: &Row, room: Room, mtm: MainThreadMarker) -> Retained<NSStackView> {
    let line = NSStackView::new(mtm);
    line.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    line.setSpacing(GAP);
    line.setAlignment(match row.wraps {
        true => NSLayoutAttribute::Top,
        false => NSLayoutAttribute::CenterY,
    });
    let lift = if row.wraps && row.style == Style::Body {
        LIFT
    } else {
        0.0
    };
    line.setEdgeInsets(NSEdgeInsets {
        top: lift,
        left: room.pad,
        bottom: lift,
        right: if is_way_on(row) { 0.0 } else { room.pad },
    });
    // What is said of the row above it is only as high as its words.
    let is_small = row.style == Style::Label && row.gap == Gap::None;
    if !row.wraps && !is_small {
        let height = line.heightAnchor().constraintGreaterThanOrEqualToConstant(room.least);
        height.setActive(true);
    }
    line
}

/// `room`: for a sentence, which has it for itself.
fn said(row: &Row, room: f64, act: &Act, mtm: MainThreadMarker) -> Said {
    let Some(press) = row.press.clone() else {
        let setting = Setting::of(row.style).wrapped(row.wraps);
        return Said::Words(Label::new(setting, room, mtm));
    };
    let target = Target::new(pressed(press), act.clone(), mtm);
    let face = match row.style {
        Style::Label => Face::Quiet,
        Style::Title | Style::Body => Face::Row,
    };
    Said::Button(Button::new(face, &target, mtm), target)
}

fn pressed(press: Do<()>) -> Kind {
    let (title, look) = (String::new(), Look::Plain);
    Kind::Button { title, look, press }
}
