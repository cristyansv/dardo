//! The name and the colours, wherever Freefall shows: over the screen, in its
//! windows and in the menu bar.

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
/// All is well.
pub const GREEN: Pair = [0x0C8F62, 0x4ADE9F];
pub const RED: Pair = [0xD92D5B, 0xFF6B8E];
/// What the agent answers, to be told from what the user says.
pub const ANSWER: Pair = [0x0A2D9E, 0xA9E1FF];
/// What that is about, which is bold too: nearer to white, and on a light
/// ground a step as large away from it.
pub const STRESSED: Pair = [0x09278A, 0xC6EBFF];
/// Of words, and of those that matter less.
pub const INK: Pair = [0x14151C, 0xF5F6FA];
pub const PALE_INK: Pair = [0x555A68, 0xA9AEBD];
/// What words are on.
pub const SURFACE: Pair = [0xFFFFFF, 0x14151D];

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
            for (ink, bluer) in [(ANSWER[look], 70.0), (STRESSED[look], 50.0)] {
                for glass in glasses {
                    let contrast = contrast(Colour::hex(ink), Colour::hex(*glass));
                    assert!(contrast >= 7.0, "{ink:06X} on {glass:06X}: {contrast}");
                }
                assert!(blue(ink) - blue(INK[look]) > bluer, "{ink:06X}");
            }
        }
    }

    #[test]
    fn what_an_answer_is_about_stands_out_as_much_in_light_as_in_dark() {
        let [light, dark] = [0, 1].map(|look| contrast(Colour::hex(STRESSED[look]), Colour::hex(ANSWER[look])));
        assert!(dark > 1.1 && (light - dark).abs() < 0.01, "{light} {dark}");
        let on = |ink: Pair, look: usize| contrast(Colour::hex(ink[look]), Colour::hex(SURFACE[look]));
        for look in [0, 1] {
            assert!(on(STRESSED, look) > on(ANSWER, look) && on(STRESSED, look) < on(INK, look));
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
