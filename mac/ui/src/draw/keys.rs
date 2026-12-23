//! Keys as they are on the keyboard of a Mac, and what to do with them: "Press"
//! before them, and "×2" after one to press twice.

use std::slice;

use freefall_app::Cap;
use freefall_stage::Text;
use freefall_stage::lettering::{BODY, Letters, Weight, font};
use objc2::rc::Retained;
use objc2_app_kit::NSBezierPath;
use objc2_foundation::{NSAttributedString, NSPoint, NSRect, NSSize};

use super::look::{INK, KEY, KEY_EDGE, KEY_SHADE, Theme, lit};
use super::pictured::pictured;
use super::shapes::{area, blend, cast, plate, rim, within};
use super::words::Setting;
use crate::page::{Keys, Style};

const PRESS: &str = "Press";
/// With a mark for the left before it: where one reads from the right it would
/// be "2×".
const TWICE: &str = "\u{200E}×2";

/// How high a key is.
const HIGH: f64 = 26.0;
/// How wide one with a sign is at least, and the space bar.
const WIDE: f64 = 42.0;
const LONG: f64 = 68.0;
const ROUND: f64 = 5.5;
/// From the edges of a key to what is printed on it.
const PAD: f64 = 5.0;
/// Between two keys.
const APART: f64 = 4.0;
/// Between a word and what is beside it.
const GAP: f64 = 7.0;
/// What is printed on a key: a name, and what has the key for itself.
const NAME: f64 = 9.0;
const ALONE: f64 = 12.0;
/// With so many keys, those with a sign have no name: the row has one too.
const MANY: usize = 4;
/// The light goes out from a key two times: how far, and how much of it.
const WAVES: [(f64, f64); 2] = [(LIGHT, 0.40), (3.0, 0.95)];
const LIGHT: f64 = 6.0;
const WAVE: f64 = 1.25;
/// And so far goes the shadow of one without it.
const SHADOW: f64 = 3.0;

/// Where each part is, from the left.
struct Laid {
    keys: Vec<[f64; 2]>,
    twice: Option<f64>,
    width: f64,
}

fn lay(keys: &Keys) -> Laid {
    let light = if has_light(keys) { LIGHT } else { 0.0 };
    let caps = caps(keys);
    let mut end = words().width(PRESS) + GAP + light - APART;
    let places = caps.iter().map(|cap| {
        let from = end + APART;
        end = from + width_of(cap, caps.len() < MANY);
        [from, end]
    });
    let places = places.collect();
    let twice = matches!(keys, Keys::Twice { .. }).then_some(end + light + GAP);
    Laid {
        keys: places,
        twice,
        width: twice.map_or(end, |twice| twice + words().width(TWICE)),
    }
}

fn has_light(keys: &Keys) -> bool {
    matches!(keys, Keys::Twice { has_light: true, .. })
}

fn caps(keys: &Keys) -> &[Cap] {
    match keys {
        Keys::Twice { cap, .. } => slice::from_ref(cap),
        Keys::Together(caps) => caps,
    }
}

fn width_of(cap: &Cap, has_name: bool) -> f64 {
    let name = || printed(&cap.name, NAME, Theme::default()).size().width.ceil() + 2.0 * PAD;
    match cap.sign {
        Some(_) if has_name => name().max(WIDE),
        Some(_) => HIGH,
        None if cap.name == "space" => LONG,
        None if is_alone(&cap.name) => HIGH,
        None => name().max(HIGH),
    }
}

/// With what goes over the edges of a key.
pub fn size(keys: &Keys) -> NSSize {
    let over = if has_light(keys) { LIGHT } else { SHADOW };
    NSSize::new(lay(keys).width, HIGH + 2.0 * over)
}

/// From the left of a room, in the middle of its height.
pub fn draw(keys: &Keys, room: NSRect, theme: Theme) {
    let laid = lay(keys);
    let caps = caps(keys);
    let at = |from: f64, to: f64, high: f64| {
        let (left, top) = (room.origin.x + from, room.mid().y - high / 2.0);
        area(left, top, to - from, high)
    };
    words().write(PRESS, at(0.0, laid.width, room.size.height), theme);
    for ([from, to], cap) in laid.keys.iter().zip(caps) {
        let key = at(*from, *to, HIGH);
        draw_key(key, theme);
        print(cap, key, caps.len() < MANY, theme);
        if has_light(keys) {
            draw_light(key);
        }
    }
    if let Some(twice) = laid.twice {
        words().write(TWICE, at(twice, laid.width, room.size.height), theme);
    }
}

/// The same for one of a list. Its middle is that of capitals beside it.
pub fn picture(keys: &Keys) -> Retained<NSAttributedString> {
    let size = size(keys);
    let down = (size.height - BODY.capitals()) / 2.0;
    let keys = keys.clone();
    pictured(size, down, move |area| draw(&keys, area, Theme::now()))
}

fn draw_key(key: NSRect, theme: Theme) {
    let [side, shadow] = KEY_SHADE;
    cast(key, around, shadow, 2.6, 2.0);
    cast(key, around, side, 0.0, 1.0);
    blend(&around(key), &KEY, 90.0);
    let edge = if theme.is_strong { [INK, INK] } else { KEY_EDGE };
    rim(key, around, &edge, 90.0, 0.5);
}

fn draw_light(key: NSRect) {
    for (far, share) in WAVES {
        let colours = lit().map(|colour| colour.faded(share));
        rim(within(key, -far), around, &colours, 45.0, WAVE);
    }
}

/// As round as a key, however far around it.
fn around(area: NSRect) -> Retained<NSBezierPath> {
    plate(area, ROUND + (area.size.height - HIGH) / 2.0)
}

/// The sign is at the top right, and the name at the bottom left.
fn print(cap: &Cap, key: NSRect, has_name: bool, theme: Theme) {
    let (left, right) = (key.min().x + PAD, key.max().x - PAD);
    let stand = |text: &Text, left: f64, down: f64| text.paint(NSPoint::new(left, down - text.base()));
    let bottom = key.max().y - PAD;
    let name = || printed(&cap.name, NAME, theme);
    let alone = |sign: &str| {
        let text = printed(sign, ALONE, theme);
        let wide = text.size().width;
        text.paint_in(area(key.mid().x - wide / 2.0, key.min().y, wide, key.size.height));
    };
    match cap.sign {
        Some(sign) if has_name => {
            let sign = printed(&sign.to_string(), NAME, theme);
            let top = key.min().y + PAD - 0.5;
            stand(&sign, right - sign.size().width, top + letters(NAME).capitals());
            stand(&name(), left, bottom);
        }
        Some(sign) => alone(&sign.to_string()),
        None if is_alone(&cap.name) => alone(&cap.name),
        None => {
            let name = name();
            stand(&name, key.mid().x - name.size().width / 2.0, bottom);
        }
    }
}

/// One letter, or one sign, is in the middle of its key.
fn is_alone(name: &str) -> bool {
    name.chars().count() == 1
}

fn letters(points: f64) -> Letters {
    Letters {
        points,
        pitch: (1.4 * points).ceil(),
        tracking: 0.0,
    }
}

fn printed(words: &str, points: f64, theme: Theme) -> Text {
    let letters = letters(points);
    let how = freefall_stage::Setting {
        letters,
        font: &font(letters, Weight::Medium, false),
        ink: &INK.on(theme.is_dark),
        wraps: false,
        is_dark: theme.is_dark,
        is_strong: theme.is_strong,
    };
    Text::new(words, &how, f64::from(u16::MAX))
}

/// As large as the name of their row.
fn words() -> Setting {
    Setting::of(Style::Body).weighing(Weight::Medium)
}
