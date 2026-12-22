//! The colours and the letters.

use std::ptr::NonNull;

use block2::RcBlock;
use freefall_stage::brand::{self, Pair};
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSColor, NSFont, NSFontWeightRegular,
    NSFontWeightSemibold,
};
use objc2_foundation::NSArray;

use crate::page::{Paint, Style, Tone};

/// From the edge of a window to what is in it.
pub const MARGIN: f64 = 20.0;
/// Between two rows, and before a row where something else begins.
pub const GAP: f64 = 10.0;
pub const GAP_WIDE: f64 = 24.0;

pub fn font(style: Style) -> Retained<NSFont> {
    // SAFETY: constants of AppKit.
    let (regular, semibold) = unsafe { (NSFontWeightRegular, NSFontWeightSemibold) };
    match style {
        Style::Title => NSFont::systemFontOfSize_weight(20.0, semibold),
        Style::Body => NSFont::systemFontOfSize(13.0),
        // Numbers under each other stand in columns.
        Style::Label => NSFont::monospacedDigitSystemFontOfSize_weight(11.0, regular),
    }
}

pub fn ink(style: Style) -> Retained<NSColor> {
    match style {
        Style::Title | Style::Body => NSColor::labelColor(),
        // AppKit's own is too light for letters this small.
        Style::Label => dynamic([0x50555F, 0xB4B9C4]),
    }
}

/// Of words that one can click.
pub fn link() -> Retained<NSColor> {
    NSColor::linkColor()
}

pub fn tone(tone: Tone) -> Retained<NSColor> {
    match tone {
        Tone::Good => dynamic(brand::GREEN),
        Tone::Busy => dynamic(brand::ORANGE),
        Tone::Waits => dynamic(brand::AMBER),
        Tone::Off => NSColor::tertiaryLabelColor(),
    }
}

pub fn paint(paint: Paint) -> Retained<NSColor> {
    match paint {
        Paint::Stage(0) => dynamic([0x8C919C, 0x6D7380]),
        Paint::Stage(1) => dynamic([0xC5C8CD, 0x4A4E57]),
        Paint::Stage(2) => dynamic(brand::ORANGE),
        Paint::Stage(3) => dynamic([0xFFBCA0, 0xA8674F]),
        Paint::Stage(4) => dynamic(brand::SKY),
        Paint::Stage(_) => dynamic([0xB5D0FF, 0x46587A]),
        Paint::Waited => tone(Tone::Waits),
        Paint::Ink => ink(Style::Label),
        Paint::Faint => NSColor::quaternaryLabelColor(),
    }
}

/// From its tip to its far side.
pub fn drop() -> [Retained<NSColor>; 3] {
    brand::DROP.map(dynamic)
}

/// Dark enough for white letters on it.
pub fn primary() -> Retained<NSColor> {
    dynamic([0xC93C12, 0xC93C12])
}

fn dynamic([light, dark]: Pair) -> Retained<NSColor> {
    let provider = RcBlock::new(move |appearance: NonNull<NSAppearance>| {
        // SAFETY: AppKit gives one that is there for as long as this call.
        let is_dark = is_dark(unsafe { appearance.as_ref() });
        let color = Retained::autorelease_ptr(plain(if is_dark { dark } else { light }));
        NonNull::new(color).expect("a colour is there")
    });
    // SAFETY: the block gives back a colour that lives until the caller has it.
    unsafe { NSColor::colorWithName_dynamicProvider(None, &provider) }
}

fn is_dark(appearance: &NSAppearance) -> bool {
    // SAFETY: constants of AppKit.
    let (light, dark) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
    let nearest = appearance.bestMatchFromAppearancesWithNames(&NSArray::from_slice(&[light, dark]));
    nearest.is_some_and(|name| &*name == dark)
}

fn plain(rgb: u32) -> Retained<NSColor> {
    let part = |shift: u32| f64::from(rgb >> shift & 0xFF) / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(part(16), part(8), part(0), 1.0)
}

#[cfg(test)]
mod tests {
    use objc2_app_kit::NSColorSpace;

    use super::*;

    /// Red, green and blue as they are over `ground`.
    fn seen(color: &NSColor, ground: [f64; 3]) -> [f64; 3] {
        let color = color.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace());
        let color = color.expect("a plain colour");
        let alpha = color.alphaComponent();
        let parts = [color.redComponent(), color.greenComponent(), color.blueComponent()];
        std::array::from_fn(|place| parts[place] * alpha + ground[place] * (1.0 - alpha))
    }

    /// As the WCAG count it: from 1 to 21, and 4.5 for small letters.
    fn contrast(one: [f64; 3], other: [f64; 3]) -> f64 {
        let linear = |part: f64| match part <= 0.04045 {
            true => part / 12.92,
            false => ((part + 0.055) / 1.055).powf(2.4),
        };
        let light =
            |[red, green, blue]: [f64; 3]| 0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue) + 0.05;
        let (one, other) = (light(one), light(other));
        one.max(other) / one.min(other)
    }

    #[test]
    fn all_words_can_be_read_in_light_and_in_dark() {
        assert!((contrast([0.0; 3], [1.0; 3]) - 21.0).abs() < 0.01);
        // SAFETY: constants of AppKit.
        for name in unsafe { [NSAppearanceNameAqua, NSAppearanceNameDarkAqua] } {
            let look = NSAppearance::appearanceNamed(name).expect("one of AppKit's");
            look.performAsCurrentDrawingAppearance(&RcBlock::new(move || {
                let window = seen(&NSColor::windowBackgroundColor(), [0.0; 3]);
                for (what, words, ground) in [
                    ("a title", ink(Style::Title), window),
                    ("a body", ink(Style::Body), window),
                    ("a label", ink(Style::Label), window),
                    ("a link", link(), window),
                    ("the first button", NSColor::whiteColor(), seen(&primary(), window)),
                ] {
                    let contrast = contrast(seen(&words, ground), ground);
                    assert!(contrast >= 4.5, "{what}, {name}: {contrast:.2}");
                }
            }));
        }
    }
}
