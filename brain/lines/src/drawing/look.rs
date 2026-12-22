//! What a line says about the look of a drawing: `@id keep color=red icon=star.fill width=4 speed=slow straight`.

use freefall_text::text::{lower, quoted};

use super::{Drawing, Shape};
use crate::number::number;

pub const COLORS: &[&str] = &[
    "red", "orange", "yellow", "green", "mint", "teal", "cyan", "blue", "indigo", "purple", "pink", "brown", "gray",
    "white", "black",
];
/// Of a color with an opacity. Nobody sees one with less.
pub const MIN_ALPHA: u8 = 0x40;
/// A drawing never wears the system's marks.
const REFUSED_ICONS: [&str; 2] = ["apple.logo", "applelogo"];
const MAX_ICON: usize = 48;
const MAX_ID: usize = 24;
const MAX_WIDTH: i64 = 24;
const SPEEDS: std::ops::RangeInclusive<i64> = 50..=4000;

impl Drawing {
    /// Takes in one word of the line.
    pub(super) fn dress(&mut self, word: &str) -> Result<(), String> {
        let shape = self.shape;
        let is_inked = matches!(shape, Shape::Stroke | Shape::Pen | Shape::Marker);
        let is_badge = matches!(shape, Shape::Step(_));
        let has_icon = is_badge || shape.needs_words() && shape != Shape::Text;
        let has_line = !is_badge && !shape.needs_words();
        let (key, value) = match word.split_once('=') {
            Some((key, value)) => (lower(key), Some(value)),
            None => (lower(word), None),
        };
        match (key.as_str(), value) {
            _ if word.starts_with('@') => self.id = Some(id(word)?),
            ("id", Some(name)) => self.id = Some(id(&format!("@{name}"))?),
            ("keep", None) => self.keep = true,
            ("straight", None) if shape == Shape::Arrow => self.straight = true,
            ("color" | "colour", Some(name)) => self.color = Some(color(name)?),
            (name, None) if COLORS.contains(&name) => self.color = Some(key),
            ("icon", Some(name)) if has_icon => self.icon = Some(icon(name)?),
            ("width", Some(width)) if has_line => self.width = Some(line_width(width)?),
            ("speed", Some(speed)) if is_inked => self.speed = Some(hand_speed(speed)?),
            _ => return Err(format!("unknown {} option {}", shape.name(), quoted(word))),
        }
        Ok(())
    }
}

/// `@save`.
pub(super) fn id(word: &str) -> Result<String, String> {
    let name = word.trim_start_matches('@');
    let is_plain = name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
    match is_plain && (1..=MAX_ID).contains(&name.len()) && word.len() == name.len() + 1 {
        true => Ok(name.to_owned()),
        false => Err(format!("bad id {}: 1-{MAX_ID} letters, digits, - or _", quoted(word))),
    }
}

fn color(written: &str) -> Result<String, String> {
    let color = lower(written);
    if COLORS.contains(&color.as_str()) {
        return Ok(color);
    }
    let digits = color
        .strip_prefix('#')
        .filter(|digits| digits.bytes().all(|b| b.is_ascii_hexdigit()));
    match digits.map(|digits| digits.split_at_checked(6)) {
        Some(Some((_, ""))) => Ok(color),
        Some(Some((_, alpha))) if alpha.len() == 2 => match u8::from_str_radix(alpha, 16) {
            Ok(MIN_ALPHA..) => Ok(color),
            _ => Err(format!(
                "color {} is nearly invisible: alpha at least {MIN_ALPHA:02x}",
                quoted(written)
            )),
        },
        _ => Err(format!(
            "unknown color {}: use a name ({}...) or #RRGGBB",
            quoted(written),
            COLORS[..6].join(", ")
        )),
    }
}

fn icon(name: &str) -> Result<String, String> {
    let is_symbol = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.';
    if !(1..=MAX_ICON).contains(&name.len()) || !name.bytes().all(is_symbol) {
        return Err(format!("bad icon {}: an SF Symbol name like star.fill", quoted(name)));
    }
    match REFUSED_ICONS.contains(&name) {
        true => Err(format!(
            "icon {} is not allowed: a drawing never wears the system's marks",
            quoted(name)
        )),
        false => Ok(name.to_owned()),
    }
}

fn line_width(written: &str) -> Result<u8, String> {
    let width = number(written).filter(|width| (1..=MAX_WIDTH).contains(width));
    width
        .map(|width| width as u8)
        .ok_or_else(|| format!("width must be 1-{MAX_WIDTH}"))
}

fn hand_speed(written: &str) -> Result<u16, String> {
    let speed = match lower(written).as_str() {
        "slow" => Some(300),
        "normal" => Some(700),
        "fast" => Some(1600),
        _ => number(written).filter(|speed| SPEEDS.contains(speed)),
    };
    speed.map(|speed| speed as u16).ok_or_else(|| {
        format!(
            "speed must be slow, normal, fast or {}-{}",
            SPEEDS.start(),
            SPEEDS.end()
        )
    })
}
