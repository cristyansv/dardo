//! The name, the colours and the letters, wherever Freefall shows: over the
//! screen, in its windows and in the menu bar.

/// How it calls itself to the user.
pub const NAME: &str = "Dardo";

/// A colour in light and in dark, as 0xRRGGBB.
pub type Pair = [u32; 2];

/// What the dart is made of, from its tip to its tail. It lies on wallpapers
/// and not on windows, so it is the same in light and in dark.
pub const LIGHT: [u32; 5] = [0xE6FBFF, 0x58D3FF, 0x3F7BFF, 0x7C54FF, 0xE874D2];
/// The same where it is on white, and of lines, which can be on anything.
pub const DEEP: [u32; 5] = [0x58D3FF, 0x22B4F5, 0x3F6BFF, 0x7C54FF, 0xE65CC4];
pub const PEN: [u32; 4] = [DEEP[1], DEEP[2], DEEP[3], DEEP[4]];
/// Under white words, from one side to the other.
pub const FILL: [u32; 2] = [0x3D5BFF, 0x7C54FF];
/// What can be pressed, and what the agent draws.
pub const ACCENT: Pair = [0x3D5BFF, 0x8EA2FF];
/// It waits for the user.
pub const AMBER: Pair = [0xC27400, 0xFFC15C];
/// All is well.
pub const GREEN: Pair = [0x0C8F62, 0x4ADE9F];
pub const RED: Pair = [0xD92D5B, 0xFF6B8E];
/// Of words, and of those that matter less.
pub const INK: Pair = [0x14151C, 0xF5F6FA];
pub const PALE_INK: Pair = [0x555A68, 0xA9AEBD];
/// What words are on.
pub const SURFACE: Pair = [0xFFFFFF, 0x14151D];

/// How letters of one size are set.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Letters {
    pub points: f64,
    /// From one line to the next.
    pub pitch: f64,
    /// 100 is as wide as the system sets them.
    pub width: f64,
    /// Added between two of them, in points.
    pub tracking: f64,
    /// The size that their details are drawn for.
    pub cut: f64,
}

/// All the sizes there are. The larger letters are, the wider they are and the
/// closer together.
pub const LARGE: Letters = Letters {
    points: 17.0,
    pitch: 22.0,
    width: 115.0,
    tracking: -0.34,
    cut: 22.0,
};
pub const BODY: Letters = Letters {
    points: 14.0,
    pitch: 20.0,
    width: 110.0,
    tracking: -0.14,
    cut: 19.0,
};
pub const SMALL: Letters = Letters {
    points: 12.0,
    pitch: 16.0,
    width: 108.0,
    tracking: -0.06,
    cut: 17.0,
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colour::{Colour, contrast};

    #[test]
    fn white_words_can_be_read_on_what_is_filled() {
        for fill in FILL {
            let contrast = contrast(Colour::hex(0xFFFFFF), Colour::hex(fill));
            assert!(contrast >= 4.5, "{fill:06X}: {contrast}");
        }
    }

    #[test]
    fn all_can_be_told_from_what_it_is_on() {
        for look in [0, 1] {
            let on = |pair: Pair| contrast(Colour::hex(pair[look]), Colour::hex(SURFACE[look]));
            for (pair, least) in [
                (INK, 15.0),
                (PALE_INK, 6.0),
                (ACCENT, 4.5),
                (RED, 4.5),
                // No words have these.
                (AMBER, 3.0),
                (GREEN, 3.0),
            ] {
                assert!(on(pair) >= least, "{:06X}: {}", pair[look], on(pair));
            }
        }
    }
}
