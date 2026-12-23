//! The colours of the windows and the letters in them.

use std::ptr::NonNull;

use block2::RcBlock;
use freefall_stage::brand::{self, Pair};
use freefall_stage::lettering::{BODY, Letters, SMALL, TITLE, Weight};
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceName, NSAppearanceNameAccessibilityHighContrastAqua,
    NSAppearanceNameAccessibilityHighContrastDarkAqua, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSColor, NSView,
};
use objc2_foundation::NSArray;

use crate::page::{Light, Style};

/// So much of a colour, in light and in dark.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shade(Pair, [f64; 2]);

pub const INK: Shade = Shade(brand::INK, [1.0; 2]);
pub const PALE: Shade = Shade(brand::PALE_INK, [1.0; 2]);
/// Of words on what is filled with ink.
pub const ON_INK: Shade = Shade(brand::SURFACE, [1.0; 2]);
pub const AMBER: Shade = Shade(brand::AMBER, [1.0; 2]);
/// Something to press, with the pointer over it, and while it is pressed.
pub const PRESSED: [Shade; 3] = [
    Shade(brand::INK, [0.07, 0.10]),
    Shade(brand::INK, [0.12, 0.17]),
    Shade(brand::INK, [0.18, 0.24]),
];
/// So much ink is left of what cannot be pressed now.
pub const DISABLED: f64 = 0.4;
/// What words and controls lie on together.
pub const PLATE: Shade = Shade([0xFFFFFF; 2], [0.66, 0.06]);
/// Where one writes, and where something slides.
pub const WELL: Shade = Shade([0x14151C, 0x000000], [0.06, 0.26]);
/// What is chosen of several, side by side.
pub const LENS: Shade = Shade([0xFFFFFF; 2], [1.0, 0.17]);
/// From one row to the next.
pub const LINE: Shade = Shade(brand::INK, [0.10, 0.12]);
/// The light on the upper edge of glass, and on its lower one.
pub const RIM: [Shade; 2] = [Shade([0xFFFFFF; 2], [0.95, 0.20]), Shade([0xFFFFFF; 2], [0.55, 0.06])];
/// Around that, against what is as light.
pub const EDGE: Shade = Shade([0x000000; 2], [0.07, 0.30]);
pub const SHADOW: Shade = Shade([0x000000; 2], [0.16, 0.30]);
/// What moves in a switch and on a slider.
pub const KNOB: Shade = Shade([0xFFFFFF; 2], [1.0; 2]);
/// A key of a keyboard, from its top to its bottom, and its edge.
pub const KEY: [Shade; 2] = [
    Shade([0xFFFFFF; 2], [1.0, 0.26]),
    Shade([0xF6F7FB, 0xFFFFFF], [1.0, 0.16]),
];
pub const KEY_EDGE: [Shade; 2] = [
    Shade([0x14151C, 0xFFFFFF], [0.13, 0.46]),
    Shade([0x14151C, 0xFFFFFF], [0.24, 0.12]),
];
/// Under it: how thick it is, and its shadow.
pub const KEY_SHADE: [Shade; 2] = [Shade([0x000000; 2], [0.26, 0.55]), Shade([0x000000; 2], [0.10, 0.28])];
/// Over the blurred screen, from the top of a window to its bottom.
pub const GLASS: [Shade; 2] = [
    Shade([0xF7F8FD, 0x20222C], [0.80, 0.80]),
    Shade([0xECEEF8, 0x0E0F16], [0.80, 0.84]),
];
/// The same for who wants nothing to shine through.
pub const SOLID: Shade = Shade([0xF0F1F8, 0x17181F], [1.0; 2]);

pub fn letters(style: Style) -> (Letters, Weight) {
    match style {
        Style::Title => (TITLE, Weight::Strong),
        Style::Body => (BODY, Weight::Regular),
        Style::Label => (SMALL, Weight::Regular),
    }
}

pub fn ink(style: Style) -> Shade {
    match style {
        Style::Title | Style::Body => INK,
        Style::Label => PALE,
    }
}

/// The dart's, from its tip to its tail.
pub fn light(light: Light) -> [Shade; 5] {
    let [on_light, on_dark] = match light {
        Light::Usual | Light::Bright => [brand::DEEP, brand::LIGHT],
        Light::Waits => [brand::WAITS; 2],
        Light::Offline => [brand::FAILED; 2],
        Light::Off => [brand::OFF; 2],
    };
    std::array::from_fn(|place| {
        // What is nearly white has no edge on white.
        let deep = on_light[if light == Light::Usual { place } else { place.max(1) }];
        Shade([deep, on_dark[place]], [1.0; 2])
    })
}

/// Of a line, a rim and all that is on: it can be on anything.
pub fn lit() -> [Shade; 4] {
    brand::PEN.map(|colour| Shade([colour; 2], [1.0; 2]))
}

impl Shade {
    pub fn faded(self, share: f64) -> Shade {
        Shade(self.0, self.1.map(|all| all * share))
    }

    pub fn solid(self) -> Shade {
        Shade(self.0, [1.0; 2])
    }

    /// It follows the window that it is in.
    pub fn color(self) -> Retained<NSColor> {
        let provider = RcBlock::new(move |appearance: NonNull<NSAppearance>| {
            // SAFETY: AppKit gives one that is there for as long as this call.
            let is_dark = is_dark(unsafe { appearance.as_ref() });
            let color = Retained::autorelease_ptr(self.on(is_dark));
            NonNull::new(color).expect("a colour is there")
        });
        // SAFETY: the block gives back a colour that lives until the caller has it.
        unsafe { NSColor::colorWithName_dynamicProvider(None, &provider) }
    }

    pub fn on(self, is_dark: bool) -> Retained<NSColor> {
        let look = usize::from(is_dark);
        let part = |shift: u32| f64::from(self.0[look] >> shift & 0xFF) / 255.0;
        NSColor::colorWithSRGBRed_green_blue_alpha(part(16), part(8), part(0), self.1[look])
    }
}

/// How the user wants a window to look.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Theme {
    pub is_dark: bool,
    /// Increase Contrast.
    pub is_strong: bool,
}

impl Theme {
    pub fn of(view: &NSView) -> Theme {
        Theme::in_which(&view.effectiveAppearance())
    }

    /// Of what is being drawn, for who knows no view.
    pub fn now() -> Theme {
        Theme::in_which(&NSAppearance::currentDrawingAppearance())
    }

    fn in_which(appearance: &NSAppearance) -> Theme {
        Theme {
            is_dark: is_dark(appearance),
            is_strong: is_strong(appearance),
        }
    }
}

fn is_dark(appearance: &NSAppearance) -> bool {
    // SAFETY: constants of AppKit.
    let (light, dark) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
    nearest(appearance, &[light, dark]).is_some_and(|name| &*name == dark)
}

fn is_strong(appearance: &NSAppearance) -> bool {
    // SAFETY: constants of AppKit.
    let (plain, strong) = unsafe {
        (
            [NSAppearanceNameAqua, NSAppearanceNameDarkAqua],
            [
                NSAppearanceNameAccessibilityHighContrastAqua,
                NSAppearanceNameAccessibilityHighContrastDarkAqua,
            ],
        )
    };
    let all = [plain[0], plain[1], strong[0], strong[1]];
    nearest(appearance, &all).is_some_and(|name| strong.iter().any(|one| **one == *name))
}

fn nearest(appearance: &NSAppearance, names: &[&NSAppearanceName]) -> Option<Retained<NSAppearanceName>> {
    appearance.bestMatchFromAppearancesWithNames(&NSArray::from_slice(names))
}

#[cfg(test)]
mod tests {
    use super::*;

    type Colour = [f64; 3];

    fn plain(rgb: u32) -> Colour {
        [16, 8, 0].map(|shift: u32| f64::from(rgb >> shift & 0xFF) / 255.0)
    }

    /// What one sees of it over `ground`.
    fn over(Shade(colour, share): Shade, look: usize, ground: Colour) -> Colour {
        let (colour, share) = (plain(colour[look]), share[look]);
        std::array::from_fn(|part| colour[part] * share + ground[part] * (1.0 - share))
    }

    /// As the WCAG count it: from 1 to 21, and 4.5 for small letters.
    fn contrast(one: Colour, other: Colour) -> f64 {
        let linear = |part: f64| match part <= 0.04045 {
            true => part / 12.92,
            false => ((part + 0.055) / 1.055).powf(2.4),
        };
        let light =
            |[red, green, blue]: Colour| 0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue) + 0.05;
        let (one, other) = (light(one), light(other));
        one.max(other) / one.min(other)
    }

    #[test]
    fn all_words_can_be_read_over_any_screen() {
        assert!((contrast(plain(0x000000), plain(0xFFFFFF)) - 21.0).abs() < 0.01);
        for look in [0, 1] {
            for screen in [0x000000, 0x808080, 0xFFFFFF] {
                for glass in GLASS {
                    let window = over(glass, look, plain(screen));
                    let plate = over(PLATE, look, window);
                    for (what, words, ground, least) in [
                        ("words on the window", INK, window, 4.5),
                        ("words on a plate", INK, plate, 4.5),
                        // macOS makes what is behind the glass darker, or
                        // lighter, before our colour comes over it.
                        ("small ones on a plate", PALE, plate, 3.0),
                        ("the sign on a key", INK, over(KEY[0], look, plate), 3.0),
                        ("the name on a key", INK, over(KEY[1], look, plate), 4.0),
                        ("words on a button", INK, over(PRESSED[0], look, plate), 4.5),
                        ("words in a well", INK, over(WELL, look, plate), 4.5),
                        ("words on the first button", ON_INK, over(INK, look, plate), 4.5),
                    ] {
                        let contrast = contrast(over(words, look, ground), ground);
                        assert!(contrast >= least, "{what}, {look}, over {screen:06X}: {contrast:.2}");
                    }
                }
            }
            let solid = over(SOLID, look, plain(0x000000));
            assert!(
                contrast(over(PALE, look, solid), solid) >= 4.5,
                "small ones, and nothing shines through"
            );
        }
    }
}
