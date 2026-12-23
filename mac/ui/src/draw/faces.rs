//! What a button looks like.

use freefall_stage::lettering::Weight;
use objc2::rc::Retained;
use objc2_app_kit::NSBezierPath;
use objc2_foundation::{NSPoint, NSRect, NSSize};

use super::dart;
use super::keys;
use super::look::{DISABLED, INK, KNOB, ON_INK, PALE, PRESSED, SHADOW, Shade, Theme, lit};
use super::marks::BEFORE;
use super::shapes::{area, blend, capsule, fill, glowing, plate, rim, within};
use super::symbols::{put, symbol};
use super::words::Setting;
use crate::page::{Light, Style, ToPress};

pub const HEIGHT: f64 = 28.0;
/// Of one that is all of a row.
pub const ROW: f64 = 36.0;
/// Of the corners of what lies under that when it is lit.
const LIT: f64 = 14.0;
const SWITCH: NSSize = NSSize::new(40.0, 24.0);
/// How far down small words begin that stand under the name of a row, and what
/// is left under them.
const UNDER: f64 = 28.0;
const LAST: f64 = 9.0;
/// The sign that there are others.
const OTHERS: f64 = 7.0;
/// Between words and what stands next to them.
const GAP: f64 = 10.0;
/// The light around a key, and a little air: it goes so far over what its row
/// counts with, up and down.
const OVER: f64 = 6.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    /// Words in a capsule.
    Plain,
    /// The one thing to do on a page.
    Primary,
    /// Words in a capsule, and a sign that there are others.
    Choice,
    /// The same with keys to press in place of the words. It lies on nothing
    /// until the pointer is there.
    Keys,
    Switch,
    /// All of a row: its words, and small ones at the right. It lies on
    /// nothing until the pointer or the keyboard is there.
    Row,
    /// The same with a switch at the right.
    Turn,
    /// The same in small words, for what is seldom wanted.
    Quiet,
}

/// What is on it.
#[derive(Default)]
pub struct On {
    /// The dart before the words of a row, in its light.
    pub dart: Option<Light>,
    pub words: String,
    /// In place of the words.
    pub keys: Option<ToPress>,
    pub note: String,
    /// Under the words, as far as the switch.
    pub about: String,
}

/// How it is now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct State {
    pub is_on: bool,
    /// The pointer is over it, or it is what Return presses.
    pub is_near: bool,
    pub is_down: bool,
    pub is_enabled: bool,
    pub theme: Theme,
}

impl State {
    /// What is under it, unless it rests.
    fn ground(self) -> Option<Shade> {
        match self {
            State { is_down: true, .. } => Some(PRESSED[2]),
            State { is_near: true, .. } => Some(PRESSED[1]),
            _ => None,
        }
    }
}

impl Face {
    fn setting(self) -> Setting {
        let body = Setting::of(Style::Body);
        match self {
            Face::Plain | Face::Choice | Face::Keys => body.weighing(Weight::Medium),
            Face::Primary => body.weighing(Weight::Medium).inked(ON_INK),
            Face::Row | Face::Turn | Face::Switch => body,
            Face::Quiet => small(false),
        }
    }

    /// At both sides of what is on it.
    fn pad(self) -> f64 {
        match self {
            Face::Plain | Face::Primary | Face::Choice | Face::Keys => 14.0,
            Face::Row | Face::Turn | Face::Quiet => 10.0,
            Face::Switch => 0.0,
        }
    }

    /// How far it reaches over the edge that it stands at: nobody sees where
    /// it ends until the pointer comes, only what is on it.
    pub fn beyond(self) -> f64 {
        if self.is_row() { self.pad() } else { 0.0 }
    }

    /// How far it is drawn over the height that its row counts with, up and
    /// down.
    pub fn over(self) -> f64 {
        if self == Face::Keys { OVER } else { 0.0 }
    }

    /// As in a menu, one of them at most is lit.
    pub fn is_row(self) -> bool {
        matches!(self, Face::Row | Face::Turn | Face::Quiet)
    }

    pub fn size(self, on: &On) -> NSSize {
        let beside = match self {
            Face::Switch => return SWITCH,
            Face::Choice | Face::Keys => GAP + OTHERS,
            _ => 0.0,
        };
        let inside = match &on.keys {
            Some(keys) => keys::size(keys).width,
            None => self.setting().width(&on.words),
        };
        let height = if self.is_row() { ROW } else { HEIGHT };
        NSSize::new(beside + inside + 2.0 * self.pad(), height)
    }

    /// How much higher it is with that under its words, in a row so wide.
    pub fn taller(self, about: &str, inside: f64) -> f64 {
        if about.is_empty() {
            return 0.0;
        }
        let about = small(true).text(about, inside - SWITCH.width - GAP, Theme::default());
        UNDER + about.size().height + LAST - ROW
    }

    /// What the keyboard rings while it is there.
    pub fn outline(self, whole: NSRect) -> Retained<NSBezierPath> {
        match self {
            Face::Keys => plate(whole, LIT),
            _ => capsule(whole),
        }
    }

    pub fn draw(self, whole: NSRect, on: &On, state: State) {
        let setting = self.setting();
        let write = |words: &str, ink: Shade, room: NSRect| {
            let ink = if state.is_enabled { ink } else { ink.faded(DISABLED) };
            setting.inked(ink).write(words, room, state.theme);
        };
        let pad = self.pad();
        let inside = area(
            whole.origin.x + pad,
            whole.origin.y,
            whole.size.width - 2.0 * pad,
            if self.is_row() { ROW } else { whole.size.height },
        );
        match self {
            Face::Plain | Face::Choice => {
                pill(whole, state.ground().unwrap_or(PRESSED[0]), state.theme);
                let room = if self == Face::Choice { others(inside) } else { inside };
                write(&on.words, setting.ink, room);
            }
            Face::Keys => {
                if let Some(shade) = state.ground() {
                    // Around what is on it, and no farther: a line of words
                    // may stand under the row.
                    let high = on.keys.as_ref().map_or(HEIGHT, |keys| keys::size(keys).height);
                    let less = (whole.size.height - high) / 2.0 - 1.0;
                    let lit = area(whole.origin.x, whole.origin.y + less, whole.size.width, high + 2.0);
                    fill(&self.outline(lit), shade);
                }
                let room = others(inside);
                match &on.keys {
                    Some(keys) => keys::draw(keys, room, state.theme),
                    None => write(&on.words, setting.ink, room),
                }
            }
            Face::Primary => {
                let share = match state {
                    State { is_down: true, .. } => 0.72,
                    State { is_near: true, .. } => 0.86,
                    _ => 1.0,
                };
                fill(&capsule(whole), INK.faded(share));
                write(&on.words, setting.ink, inside);
            }
            Face::Row | Face::Turn | Face::Quiet => {
                if let Some(shade) = state.ground() {
                    fill(&plate(whole, LIT), shade);
                }
                // What lights up can be read at least as well as before.
                let ink = state.ground().map_or(PALE, |_| INK.faded(0.8));
                let mut room = inside;
                if let Some(light) = on.dart {
                    dart::draw(area(room.origin.x, room.origin.y, BEFORE, ROW), BEFORE, light);
                    room.origin.x += BEFORE + GAP;
                    room.size.width -= BEFORE + GAP;
                }
                if self == Face::Turn {
                    let (left, top) = (inside.max().x - SWITCH.width, inside.mid().y - SWITCH.height / 2.0);
                    switch(area(left, top, SWITCH.width, SWITCH.height), state);
                    room.size.width -= SWITCH.width + GAP;
                    let about = small(true).inked(ink).text(&on.about, room.size.width, state.theme);
                    about.paint(NSPoint::new(room.origin.x, whole.origin.y + UNDER));
                }
                let words = small_at_the_right(&on.note, room, ink, state.theme);
                let ink = if self == Face::Quiet { ink } else { setting.ink };
                write(&on.words, ink, words);
            }
            Face::Switch => switch(whole, state),
        }
    }
}

/// What words lie on that one can press.
pub fn pill(whole: NSRect, shade: Shade, theme: Theme) {
    fill(&capsule(whole), shade);
    if theme.is_strong {
        rim(whole, capsule, &[INK, INK], 0.0, 1.0);
    }
}

/// The sign that there are others, and what is left of the room before it.
fn others(room: NSRect) -> NSRect {
    let NSRect { origin, size } = room;
    if let Some(others) = symbol("chevron.up.chevron.down", 9.5) {
        put(
            &others,
            PALE,
            area(room.max().x - OTHERS, origin.y, OTHERS, size.height),
        );
    }
    area(origin.x, origin.y, size.width - GAP - OTHERS, size.height)
}

fn small(wraps: bool) -> Setting {
    Setting::of(Style::Label).wrapped(wraps)
}

/// What is left of the room, before them.
fn small_at_the_right(note: &str, room: NSRect, ink: Shade, theme: Theme) -> NSRect {
    if note.is_empty() {
        return room;
    }
    let text = small(false).inked(ink).text(note, room.size.width, theme);
    let NSSize { width, height } = NSSize::new(text.size().width, room.size.height);
    text.paint_in(area(room.max().x - width, room.origin.y, width, height));
    let left = room.size.width - width - GAP;
    area(room.origin.x, room.origin.y, left, height)
}

fn switch(whole: NSRect, state: State) {
    let track = within(whole, 1.0);
    match state.is_on {
        true => blend(&capsule(track), &lit()[..3], 0.0),
        false => fill(&capsule(track), PRESSED[1]),
    }
    if state.theme.is_strong {
        rim(track, capsule, &[INK, INK], 0.0, 1.0);
    }
    // It gets longer under the finger.
    let height = track.size.height - 4.0;
    let long = height + if state.is_down { 8.0 } else { 5.0 };
    let left = match state.is_on {
        true => track.max().x - 2.0 - long,
        false => track.origin.x + 2.0,
    };
    let knob = area(left, track.origin.y + 2.0, long, height);
    glowing(SHADOW, 3.0, 1.0, || fill(&capsule(knob), KNOB));
}
