//! Colours, also as the agent writes them.

use freefall_lines::drawing::MIN_ALPHA;

use crate::brand::INK;

/// In sRGB, each part from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Colour {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl Colour {
    /// As designers write it: 0xRRGGBB.
    pub const fn hex(rgb: u32) -> Colour {
        Colour {
            r: (rgb >> 16 & 0xFF) as f64 / 255.0,
            g: (rgb >> 8 & 0xFF) as f64 / 255.0,
            b: (rgb & 0xFF) as f64 / 255.0,
            a: 1.0,
        }
    }

    pub const fn faded(self, alpha: f64) -> Colour {
        Colour {
            a: self.a * alpha,
            ..self
        }
    }

    /// From 0 to 1.
    pub fn brightness(self) -> f64 {
        0.2126 * self.r + 0.7152 * self.g + 0.0722 * self.b
    }

    /// What can be read on it: white, but for the brightest colours.
    pub fn ink(self) -> Colour {
        Colour::hex(if self.brightness() > 0.7 { INK[0] } else { 0xFFFFFF })
    }

    /// A name of the draw lines, or `#RRGGBB[AA]`.
    pub fn read(text: &str) -> Option<Colour> {
        if let Some((_, rgb)) = NAMED.iter().find(|(name, _)| *name == text) {
            return Some(Colour::hex(*rgb));
        }
        let digits = text.strip_prefix('#')?;
        if !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
            return None;
        }
        let number = u32::from_str_radix(digits, 16).ok()?;
        match digits.len() {
            6 => Some(Colour::hex(number)),
            8 => {
                let alpha = (number & 0xFF).max(MIN_ALPHA.into());
                Some(Colour::hex(number >> 8).faded(f64::from(alpha) / 255.0))
            }
            _ => None,
        }
    }
}

/// How well one can be told from the other, from 1 to 21, as WCAG counts it.
#[cfg(any(test, feature = "testing"))]
pub(crate) fn contrast(this: Colour, that: Colour) -> f64 {
    let light = |part: f64| {
        if part <= 0.04045 {
            part / 12.92
        } else {
            ((part + 0.055) / 1.055).powf(2.4)
        }
    };
    let shines = |colour: Colour| 0.2126 * light(colour.r) + 0.7152 * light(colour.g) + 0.0722 * light(colour.b) + 0.05;
    let (this, that) = (shines(this), shines(that));
    this.max(that) / this.min(that)
}

const NAMED: [(&str, u32); 15] = [
    ("red", 0xFF3B30),
    ("orange", 0xFF9500),
    ("yellow", 0xFFCC00),
    ("green", 0x34C759),
    ("mint", 0x00C7BE),
    ("teal", 0x30B0C7),
    ("cyan", 0x32ADE6),
    ("blue", 0x007AFF),
    ("indigo", 0x5856D6),
    ("purple", 0xAF52DE),
    ("pink", 0xFF2D55),
    ("brown", 0xA2845E),
    ("gray", 0x8E8E93),
    ("white", 0xFFFFFF),
    ("black", 0x000000),
];

#[cfg(test)]
mod tests {
    use freefall_lines::drawing::COLORS;

    use super::*;

    #[test]
    fn words_can_be_read_on_every_colour() {
        let bright: Vec<&str> = NAMED.iter().map(|(name, _)| *name).collect();
        let bright: Vec<&str> = bright
            .into_iter()
            .filter(|name| Colour::read(name).unwrap().ink().r < 0.5)
            .collect();
        assert_eq!(bright, ["yellow", "white"]);
    }

    #[test]
    fn contrast_is_counted_as_designers_do() {
        let (black, white) = (Colour::hex(0x000000), Colour::hex(0xFFFFFF));
        assert_eq!(contrast(black, white), 21.0);
        assert_eq!(contrast(white, white), 1.0);
        let gray = contrast(Colour::hex(0x767676), white);
        assert!((4.5..4.6).contains(&gray), "{gray}");
    }

    #[test]
    fn a_colour_has_a_name_or_a_number() {
        assert_eq!(Colour::read("red").unwrap().r, 1.0);
        assert_eq!(Colour::read("#00ff00"), Some(Colour::hex(0x00FF00)));
        let half = Colour::read("#0000FF80").unwrap();
        assert_eq!((half.b, half.a), (1.0, 128.0 / 255.0));
        for text in ["chartreuse", "", "#12", "#gggggg", "#+12345", "0000ff"] {
            assert_eq!(Colour::read(text), None, "{text}");
        }
        for name in COLORS {
            assert!(Colour::read(name).is_some(), "{name}");
        }
    }

    #[test]
    fn nothing_is_drawn_too_faint_to_see() {
        assert_eq!(Colour::read("#00000001").unwrap().a, f64::from(MIN_ALPHA) / 255.0);
    }
}
