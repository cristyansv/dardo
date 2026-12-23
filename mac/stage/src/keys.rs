//! Keys as they are on the keyboard of a Mac: one drawing for our windows and
//! for what the companion says.

use std::slice;

use objc2::rc::Retained;
use objc2_app_kit::NSBezierPath;
use objc2_foundation::{NSPoint, NSRect};

use crate::brand::{KEY, KEY_EDGE, KEY_SHADE};
use crate::lettering::{Letters, Weight, font};
use crate::paint::{Setting, Text};
use crate::shapes::{Ink, area, blend, cast, plate, rim};
use crate::theme::Look;

/// With so many keys, those with a sign have no name: a row has one too.
const MANY: usize = 4;

/// What is printed on a key of a Mac.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cap {
    /// Only those that change what the others do have one.
    pub sign: Option<char>,
    pub name: String,
}

/// What to press.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Keys {
    Twice(Cap),
    Together(Vec<Cap>),
}

/// How large they are.
#[derive(Debug, Clone, Copy)]
pub struct Measures {
    pub high: f64,
    /// How wide one with a sign is at least, and the space bar.
    wide: f64,
    long: f64,
    round: f64,
    /// From the edges of a key to what is printed on it.
    pad: f64,
    /// Between two keys.
    apart: f64,
    /// What is printed on a key: a name, and what has the key for itself.
    name: f64,
    alone: f64,
}

/// In a row of our windows.
pub const LARGE: Measures = Measures {
    high: 26.0,
    wide: 42.0,
    long: 68.0,
    round: 5.5,
    pad: 5.0,
    apart: 4.0,
    name: 9.0,
    alone: 12.0,
};

/// In a line of what the companion says. It gets no higher for them.
pub(crate) const SMALL: Measures = Measures {
    high: 20.0,
    wide: 32.0,
    long: 48.0,
    round: 4.5,
    pad: 3.5,
    apart: 3.0,
    name: 7.5,
    alone: 10.5,
};

impl Keys {
    fn caps(&self) -> &[Cap] {
        match self {
            Keys::Twice(cap) => slice::from_ref(cap),
            Keys::Together(caps) => caps,
        }
    }

    fn have_names(&self) -> bool {
        self.caps().len() < MANY
    }
}

impl Measures {
    /// Of all of them, side by side.
    pub fn width(&self, keys: &Keys) -> f64 {
        let caps = keys.caps();
        let between = caps.len().saturating_sub(1) as f64 * self.apart;
        let wide = caps.iter().map(|cap| self.width_of(cap, keys.have_names()));
        wide.sum::<f64>() + between
    }

    fn width_of(&self, cap: &Cap, has_name: bool) -> f64 {
        let name = || printed(&cap.name, self.name, Look::default()).size().width.ceil() + 2.0 * self.pad;
        match cap.sign {
            Some(_) if has_name => name().max(self.wide),
            Some(_) => self.high,
            None if cap.name == "space" => self.long,
            None if is_alone(&cap.name) => self.high,
            None => name().max(self.high),
        }
    }

    /// In a view that counts from its top. `at`: the top left corner of the
    /// first one.
    pub fn draw(&self, keys: &Keys, at: NSPoint, is_dark: bool, is_strong: bool) {
        let look = Look {
            is_dark,
            is_strong,
            ..Look::default()
        };
        let mut left = at.x;
        for cap in keys.caps() {
            let key = area(left, at.y, self.width_of(cap, keys.have_names()), self.high);
            self.draw_key(key, look);
            self.print(cap, key, keys.have_names(), look);
            left = key.max().x + self.apart;
        }
    }

    fn draw_key(&self, key: NSRect, look: Look) {
        let around = |area: NSRect| self.around(area);
        let [side, shadow] = KEY_SHADE.map(|tint| look.tint(tint));
        cast(key, around, shadow, 2.6, 2.0);
        cast(key, around, side, 0.0, 1.0);
        blend(&around(key), &KEY.map(|tint| look.tint(tint)), 90.0);
        let edge = match look.is_strong {
            true => [look.ink(); 2],
            false => KEY_EDGE.map(|tint| look.tint(tint)),
        };
        rim(key, around, &edge, 90.0, 0.5);
    }

    /// As round as a key, however far around it.
    pub fn around(&self, area: NSRect) -> Retained<NSBezierPath> {
        plate(area, self.round + (area.size.height - self.high) / 2.0)
    }

    /// The sign is at the top right, and the name at the bottom left.
    fn print(&self, cap: &Cap, key: NSRect, has_name: bool, look: Look) {
        let (left, right) = (key.min().x + self.pad, key.max().x - self.pad);
        let stand = |text: &Text, left: f64, down: f64| text.paint(NSPoint::new(left, down - text.base()));
        let bottom = key.max().y - self.pad;
        let name = || printed(&cap.name, self.name, look);
        let alone = |sign: &str| {
            let text = printed(sign, self.alone, look);
            let wide = text.size().width;
            text.paint_in(area(key.mid().x - wide / 2.0, key.min().y, wide, key.size.height));
        };
        match cap.sign {
            Some(sign) if has_name => {
                let sign = printed(&sign.to_string(), self.name, look);
                let top = key.min().y + self.pad - 0.5;
                stand(&sign, right - sign.size().width, top + letters(self.name).capitals());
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

fn printed(words: &str, points: f64, look: Look) -> Text {
    let letters = letters(points);
    let how = Setting {
        letters,
        font: &font(letters, Weight::Medium, false),
        ink: &look.ink().color(),
        wraps: false,
        is_dark: look.is_dark,
        is_strong: look.is_strong,
    };
    Text::new(words, &how, f64::from(u16::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cap(sign: &str, name: &str) -> Cap {
        Cap {
            sign: sign.chars().next(),
            name: name.into(),
        }
    }

    #[test]
    fn many_keys_have_no_names_and_take_little_room() {
        let caps = [
            cap("⌃", "control"),
            cap("⌥", "option"),
            cap("⌘", "command"),
            cap("", "K"),
        ];
        for of in [LARGE, SMALL] {
            let three = Keys::Together(caps[1..].to_vec());
            let named: f64 = caps[1..].iter().map(|cap| of.width_of(cap, true)).sum();
            assert_eq!(of.width(&three), named + 2.0 * of.apart);
            assert!(named > 2.0 * of.wide + of.high, "command is longer than most");
            let four = Keys::Together(caps.to_vec());
            assert_eq!(of.width(&four), 4.0 * of.high + 3.0 * of.apart, "each is square");
            let twice = Keys::Twice(caps[0].clone());
            assert_eq!(of.width(&twice), of.wide);
        }
    }
}
