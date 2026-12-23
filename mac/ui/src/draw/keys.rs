//! Keys to press in a row: "Press" before them, the light around one to press
//! twice, and "×2" after it.

use freefall_stage::keys::{Keys, LARGE};
use freefall_stage::lettering::{BODY, Weight};
use objc2::rc::Retained;
use objc2_foundation::{NSAttributedString, NSRect, NSSize};

use super::look::{Theme, lit};
use super::pictured::pictured;
use super::shapes::{area, rim, within};
use super::words::Setting;
use crate::page::{Style, ToPress};

const PRESS: &str = "Press";
/// With a mark for the left before it: where one reads from the right it would
/// be "2×".
const TWICE: &str = "\u{200E}×2";

/// Between a word and what is beside it.
const GAP: f64 = 7.0;
/// The light goes out from a key two times: how far, and how much of it.
const WAVES: [(f64, f64); 2] = [(LIGHT, 0.40), (3.0, 0.95)];
const LIGHT: f64 = 6.0;
const WAVE: f64 = 1.25;
/// And so far goes the shadow of one without it.
const SHADOW: f64 = 3.0;

/// Where each part is, from the left.
struct Laid {
    keys: [f64; 2],
    twice: Option<f64>,
    width: f64,
}

fn lay(ToPress { keys, has_light }: &ToPress) -> Laid {
    let light = if *has_light { LIGHT } else { 0.0 };
    let from = words().width(PRESS) + GAP + light;
    let to = from + LARGE.width(keys);
    let twice = matches!(keys, Keys::Twice(_)).then_some(to + light + GAP);
    Laid {
        keys: [from, to],
        twice,
        width: twice.map_or(to, |twice| twice + words().width(TWICE)),
    }
}

/// With what goes over the edges of a key.
pub fn size(press: &ToPress) -> NSSize {
    let over = if press.has_light { LIGHT } else { SHADOW };
    NSSize::new(lay(press).width, LARGE.high + 2.0 * over)
}

/// From the left of a room, in the middle of its height.
pub fn draw(press: &ToPress, room: NSRect, theme: Theme) {
    let laid = lay(press);
    let at = |from: f64, to: f64, high: f64| {
        let (left, top) = (room.origin.x + from, room.mid().y - high / 2.0);
        area(left, top, to - from, high)
    };
    words().write(PRESS, at(0.0, laid.width, room.size.height), theme);
    let [from, to] = laid.keys;
    let keys = at(from, to, LARGE.high);
    LARGE.draw(&press.keys, keys.origin, theme.is_dark, theme.is_strong);
    if press.has_light {
        draw_light(keys);
    }
    if let Some(twice) = laid.twice {
        words().write(TWICE, at(twice, laid.width, room.size.height), theme);
    }
}

/// The same for one of a list. Its middle is that of capitals beside it.
pub fn picture(press: &ToPress) -> Retained<NSAttributedString> {
    let size = size(press);
    let down = (size.height - BODY.capitals()) / 2.0;
    let press = press.clone();
    pictured(size, down, move |area| draw(&press, area, Theme::now()))
}

fn draw_light(key: NSRect) {
    for (far, share) in WAVES {
        let colours = lit().map(|colour| colour.faded(share));
        rim(within(key, -far), |area| LARGE.around(area), &colours, 45.0, WAVE);
    }
}

/// As large as the name of their row.
fn words() -> Setting {
    Setting::of(Style::Body).weighing(Weight::Medium)
}
