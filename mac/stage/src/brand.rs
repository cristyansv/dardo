//! The name and the colours, wherever Freefall shows: over the screen, in its
//! windows and in the menu bar.

/// How it calls itself to the user.
pub const NAME: &str = "Dardo";

/// A colour in light and in dark, as 0xRRGGBB.
pub type Pair = [u32; 2];
/// The same, and how much of it there is in each.
pub type Tint = (Pair, [f64; 2]);

/// What the dart is made of, from its tip to its tail. It lies on wallpapers
/// and not on windows, so it is the same in light and in dark.
pub const LIGHT: [u32; 5] = [0xE6FBFF, 0x58D3FF, 0x3F7BFF, 0x7C54FF, 0xE874D2];
/// The same where it is on white, and of lines, which can be on anything.
pub const DEEP: [u32; 5] = [0x58D3FF, 0x22B4F5, 0x3F6BFF, 0x7C54FF, 0xE65CC4];
pub const PEN: [u32; 4] = [DEEP[1], DEEP[2], DEEP[3], DEEP[4]];
/// The dart when it waits for the user, when something went wrong, and when it
/// is off.
pub const WAITS: [u32; 5] = [0xFFF8E8, 0xFFDC93, 0xFFB648, 0xFF8A55, 0xF0689E];
pub const FAILED: [u32; 5] = [0xFFF0F3, 0xFFA3B7, 0xFF5C7E, 0xE8386A, 0xB92B78];
pub const OFF: [u32; 5] = [0xF4F6FA, 0xCBD2DE, 0x9CA6B8, 0x7E889C, 0x6C7489];
/// Under white words, from one side to the other.
pub const FILL: [u32; 2] = [0x3D5BFF, 0x7C54FF];
/// What can be pressed, and what the agent draws.
pub const ACCENT: Pair = [0x3D5BFF, 0x8EA2FF];
/// It waits for the user.
pub const AMBER: Pair = [0xC27400, 0xFFC15C];
pub const RED: Pair = [0xD92D5B, 0xFF6B8E];
/// Of words over the screen that say what did not work. RED is too weak on
/// glass.
pub const WRONG: Pair = [0xB3101F, 0xFF8A8A];
/// What the agent answers, to be told from what the user says.
pub const ANSWER: Pair = [0x0A2D9E, 0xA9E1FF];
/// What that is about, which is bold too: white, and on a light ground the ink
/// of the user's own words.
pub const STRESSED: Pair = [INK[0], 0xFFFFFF];
/// Of the line under that, from its first letter to its last.
pub const UNDER: [Pair; 4] = [
    [0x0B82DB, 0x58D3FF],
    [0x2563FF, 0x4AA8FF],
    [0x4F3FF0, 0x7387FF],
    [0x7E35E0, 0xA976FF],
];
/// Of what they asked for while the agent is at something else. No other words
/// have it, so it says that they wait.
pub const ADDED: Pair = [0x5D2ED9, 0xBBA7FF];
/// Of words, and of those that matter less.
pub const INK: Pair = [0x14151C, 0xF5F6FA];
pub const PALE_INK: Pair = [0x555A68, 0xA9AEBD];
/// What words are on.
pub const SURFACE: Pair = [0xFFFFFF, 0x14151D];
/// A key of a keyboard, from its top to its bottom, and its edge.
pub const KEY: [Tint; 2] = [([0xFFFFFF; 2], [1.0, 0.26]), ([0xF6F7FB, 0xFFFFFF], [1.0, 0.16])];
pub const KEY_EDGE: [Tint; 2] = [
    ([0x14151C, 0xFFFFFF], [0.13, 0.46]),
    ([0x14151C, 0xFFFFFF], [0.24, 0.12]),
];
/// Under it: how thick it is, and its shadow.
pub const KEY_SHADE: [Tint; 2] = [([0x000000; 2], [0.26, 0.55]), ([0x000000; 2], [0.10, 0.28])];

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

    /// The glass under words as macOS shows it: the darkest of the light one,
    /// over black and over photographs, and the lightest of the dark one, over
    /// white and over the same.
    const GLASS: [[u32; 4]; 2] = [
        [0xD0D2DA, 0xD1D5DC, 0xCBD7FD, 0xD0D8E0],
        [0x3D3F47, 0x1C4457, 0x323E4A, 0x393B5A],
    ];

    #[test]
    fn an_answer_can_be_read_and_told_from_what_the_user_says() {
        for (look, glasses) in GLASS.iter().enumerate() {
            let blue = |ink: u32| f64::from(ink & 0xFF) - f64::from(ink >> 16);
            for (ink, glass) in [ANSWER, STRESSED]
                .iter()
                .flat_map(|ink| glasses.map(|glass| (ink[look], glass)))
            {
                let contrast = contrast(Colour::hex(ink), Colour::hex(glass));
                assert!(contrast >= 7.0, "{ink:06X} on {glass:06X}: {contrast}");
            }
            assert!(blue(ANSWER[look]) - blue(INK[look]) > 70.0, "{:06X}", ANSWER[look]);
        }
    }

    #[test]
    fn what_did_not_work_can_be_read_and_is_red() {
        for (look, glasses) in GLASS.iter().enumerate() {
            for glass in glasses.iter().chain([&SURFACE[look]]) {
                let contrast = contrast(Colour::hex(WRONG[look]), Colour::hex(*glass));
                assert!(contrast >= 4.5, "on {glass:06X}: {contrast}");
            }
            let Colour { r, g, b, .. } = Colour::hex(WRONG[look]);
            assert!(r - g.max(b) > 0.4, "{:06X}", WRONG[look]);
        }
    }

    #[test]
    fn what_is_over_and_what_waits_can_still_be_read() {
        for (look, glasses) in GLASS.iter().enumerate() {
            for (ink, glass) in [PALE_INK, ADDED]
                .iter()
                .flat_map(|ink| glasses.map(|glass| (ink[look], glass)))
            {
                let contrast = contrast(Colour::hex(ink), Colour::hex(glass));
                assert!(contrast >= 4.5, "{ink:06X} on {glass:06X}: {contrast}");
            }
        }
    }

    #[test]
    fn what_waits_can_be_told_from_an_answer() {
        for look in [0, 1] {
            let [added, answer] = [ADDED, ANSWER].map(|pair| Colour::hex(pair[look]));
            assert!(added.r > added.g && answer.r < answer.g, "{added:?} is no blue");
        }
    }

    #[test]
    fn what_is_printed_on_a_key_can_be_read_over_the_glass() {
        for (look, glasses) in GLASS.iter().enumerate() {
            for ((key, share), glass) in KEY.iter().flat_map(|part| glasses.map(|glass| (part, glass))) {
                let [key, glass] = [key[look], glass].map(Colour::hex);
                let over = |key: f64, glass: f64| glass + (key - glass) * share[look];
                let key = Colour {
                    r: over(key.r, glass.r),
                    g: over(key.g, glass.g),
                    b: over(key.b, glass.b),
                    a: 1.0,
                };
                let contrast = contrast(Colour::hex(INK[look]), key);
                assert!(contrast >= 4.5, "on {key:?} over {glass:?}: {contrast}");
            }
        }
    }

    #[test]
    fn the_line_under_what_it_is_about_is_seen_on_the_glass() {
        for (look, glasses) in GLASS.iter().enumerate() {
            for (part, glass) in UNDER.iter().flat_map(|part| glasses.map(|glass| (part[look], glass))) {
                let contrast = contrast(Colour::hex(part), Colour::hex(glass));
                assert!(contrast >= 2.5, "{part:06X} on {glass:06X}: {contrast}");
            }
        }
    }

    #[test]
    fn what_an_answer_is_about_stands_out_from_the_rest_of_it() {
        for look in [0, 1] {
            let between = |one: Pair, other: Pair| contrast(Colour::hex(one[look]), Colour::hex(other[look]));
            let from = between(STRESSED, ANSWER);
            assert!(from >= 1.4, "{from}");
            // No words are farther from what they are on.
            assert!(between(STRESSED, SURFACE) >= between(INK, SURFACE));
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
                // No words have it.
                (AMBER, 3.0),
            ] {
                assert!(on(pair) >= least, "{:06X}: {}", pair[look], on(pair));
            }
        }
    }
}
