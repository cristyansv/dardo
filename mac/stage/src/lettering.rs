//! All that is said of letters: their font, sizes, weights and spacing, over
//! the screen and in the windows. The font is Geist. Its files are in `fonts`
//! and part of the program: nobody installs it, and no other app sees it.

use std::cell::{OnceCell, RefCell};

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSFont, NSFontAttributeName, NSFontCascadeListAttribute, NSFontDescriptor, NSFontFeatureSelectorIdentifierKey,
    NSFontFeatureSettingsAttribute, NSFontFeatureTypeIdentifierKey, NSFontVariationAttribute, NSFontWeightMedium,
    NSFontWeightRegular, NSFontWeightSemibold, NSTrackingAttributeName,
};
use objc2_core_foundation::CFData;
use objc2_core_text::CTFontManagerCreateFontDescriptorFromData;
use objc2_foundation::{NSArray, NSDictionary, NSMutableAttributedString, NSNumber, NSRange, NSString};

/// How letters of one size are set.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Letters {
    pub points: f64,
    /// From one line to the next.
    pub pitch: f64,
    /// Added between two of them, in points.
    pub tracking: f64,
}

/// What a page of a window is about, and what one writes in the box.
pub const TITLE: Letters = Letters {
    points: 22.0,
    pitch: 28.0,
    tracking: -0.55,
};
/// What is said and typed over the screen. There it is what a title is in a
/// window: no place has more than three sizes.
pub const LARGE: Letters = Letters {
    points: 17.0,
    pitch: 24.0,
    tracking: -0.29,
};
/// The title of an answer.
pub const HEADING: Letters = Letters {
    tracking: -0.34,
    ..LARGE
};
pub const BODY: Letters = Letters {
    points: 14.0,
    pitch: 21.0,
    tracking: -0.08,
};
pub const SMALL: Letters = Letters {
    points: 12.0,
    pitch: 16.0,
    tracking: 0.0,
};
/// Lines of code are read one by one.
pub const CODE: Letters = Letters { pitch: 18.0, ..SMALL };

impl Letters {
    /// How high the capitals are.
    pub fn capitals(self) -> f64 {
        0.71 * self.points
    }

    /// How far down the font goes below what its letters stand on.
    pub(crate) fn below(self) -> f64 {
        0.295 * self.points
    }

    /// What letters stand on, from the top of their line: its middle is that
    /// of the capitals.
    pub fn base(self) -> f64 {
        (self.pitch + self.capitals()) / 2.0
    }
}

/// How strong letters are, as their font counts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    /// To read.
    Regular = 400,
    /// To press, and what stands out in a text.
    Medium = 500,
    /// Of titles.
    Strong = 600,
}

/// A file of the font.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Cut {
    Upright,
    Italic,
    Mono,
}

const FILES: [&[u8]; 3] = [
    include_bytes!("../fonts/Geist.ttf"),
    include_bytes!("../fonts/Geist-Italic.ttf"),
    include_bytes!("../fonts/GeistMono.ttf"),
];

/// The signs of keys. Our font has only some of them, and in "⇧⌘S" they would
/// be of two kinds. In that of the system they are as high as our capitals.
const KEYS: &str = "⌃⌥⇧⌘⏎↩⌤⇥⌫⌦⎋⇪";

/// What tells one font from the others.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Kind {
    cut: Cut,
    points: f64,
    weight: Weight,
    has_even_digits: bool,
}

thread_local! {
    /// What is in each file. It takes a while to read one.
    static CUTS: [OnceCell<Retained<NSFontDescriptor>>; 3] = const { [const { OnceCell::new() }; 3] };
    /// All that were asked for. The system measures the letters of each one
    /// again.
    static MADE: RefCell<Vec<(Kind, Retained<NSFont>)>> = const { RefCell::new(Vec::new()) };
}

pub fn font(letters: Letters, weight: Weight, is_italic: bool) -> Retained<NSFont> {
    Kind {
        cut: if is_italic { Cut::Italic } else { Cut::Upright },
        points: letters.points,
        weight,
        has_even_digits: false,
    }
    .font()
}

/// For numbers that change, or that stand under each other: all digits are as
/// wide.
pub fn even_digits(letters: Letters, weight: Weight) -> Retained<NSFont> {
    Kind {
        cut: Cut::Upright,
        points: letters.points,
        weight,
        has_even_digits: true,
    }
    .font()
}

/// Of keys, code and the names of files: every sign is as wide.
pub fn code() -> Retained<NSFont> {
    Kind {
        cut: Cut::Mono,
        points: CODE.points,
        weight: Weight::Medium,
        has_even_digits: false,
    }
    .font()
}

impl Kind {
    fn font(self) -> Retained<NSFont> {
        let known = MADE.with_borrow(|made| {
            made.iter()
                .find(|(kind, _)| *kind == self)
                .map(|(_, font)| font.clone())
        });
        known.unwrap_or_else(|| {
            let font = self.made();
            MADE.with_borrow_mut(|made| made.push((self, font.clone())));
            font
        })
    }

    fn made(self) -> Retained<NSFont> {
        let axis = NSNumber::new_u32(u32::from_be_bytes(*b"wght"));
        let weight = NSNumber::new_f64(f64::from(self.weight as u16));
        let axes = NSDictionary::from_retained_objects(&[&*axis], &[weight]);
        let cut = self.cut as usize;
        let cut = CUTS.with(|cuts| cuts[cut].get_or_init(|| read(FILES[cut])).clone());
        // SAFETY: the values are what these attributes take: an axis with its
        // place, a list of fonts, and a list of choices.
        let look = unsafe {
            let names = [
                NSFontVariationAttribute,
                NSFontCascadeListAttribute,
                NSFontFeatureSettingsAttribute,
            ];
            let (system, features) = (self.system(), self.features());
            let looks: [&AnyObject; 3] = [axes.as_ref(), system.as_ref(), features.as_ref()];
            cut.fontDescriptorByAddingAttributes(&NSDictionary::from_slices(&names, &looks))
        };
        NSFont::fontWithDescriptor_size(&look, self.points).expect("a test makes them all")
    }

    /// Other alphabets come from the font of the system.
    fn system(self) -> Retained<NSArray<NSFontDescriptor>> {
        // SAFETY: constants of AppKit.
        let weight = unsafe {
            match self.weight {
                Weight::Regular => NSFontWeightRegular,
                Weight::Medium => NSFontWeightMedium,
                Weight::Strong => NSFontWeightSemibold,
            }
        };
        NSArray::from_retained_slice(&[NSFont::systemFontOfSize_weight(self.points, weight).fontDescriptor()])
    }

    /// The choices of the font that are not its usual ones.
    fn features(self) -> Retained<NSArray<NSDictionary<NSString, NSNumber>>> {
        let choices: &[[i32; 2]] = match self {
            // No sign that stands for two or three, as an arrow would for "->",
            // and none that looks at the ones beside it.
            Kind { cut: Cut::Mono, .. } => &[[1, 3], [36, 1]],
            // How digits are spaced: all the same.
            Kind {
                has_even_digits: true, ..
            } => &[[6, 0]],
            _ => &[],
        };
        // SAFETY: constants of AppKit.
        let names = unsafe { [NSFontFeatureTypeIdentifierKey, NSFontFeatureSelectorIdentifierKey] };
        let choice = |choice: &[i32; 2]| NSDictionary::from_retained_objects(&names, &choice.map(NSNumber::new_i32));
        NSArray::from_retained_slice(&choices.iter().map(choice).collect::<Vec<_>>())
    }
}

fn read(file: &'static [u8]) -> Retained<NSFontDescriptor> {
    let file = CFData::from_static_bytes(file);
    // SAFETY: the data is a font, and what comes of it is one of AppKit too.
    unsafe {
        let look = CTFontManagerCreateFontDescriptorFromData(&file).expect("a test reads them all");
        Retained::cast_unchecked(Retained::from(look))
    }
}

/// A text in that font, and as close as these letters are.
pub fn written(words: &str, letters: Letters, font: &NSFont) -> Retained<NSMutableAttributedString> {
    let set = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &NSString::from_str(words));
    let all = NSRange::new(0, set.length());
    let keys = words.char_indices().filter(|(_, sign)| KEYS.contains(*sign));
    // SAFETY: the values are of the kinds that these attributes take, and all
    // places are inside of the text.
    unsafe {
        set.addAttribute_value_range(NSFontAttributeName, font, all);
        set.addAttribute_value_range(NSTrackingAttributeName, &NSNumber::new_f64(letters.tracking), all);
        for (at, _) in keys {
            let system = NSFont::systemFontOfSize_weight(letters.points, NSFontWeightMedium);
            let place = NSRange::new(words[..at].encode_utf16().count(), 1);
            set.addAttribute_value_range(NSFontAttributeName, &system, place);
        }
    }
    set
}

#[cfg(test)]
mod tests {
    use objc2_app_kit::NSAttributedStringNSStringDrawing;

    use super::*;

    const SIZES: [Letters; 5] = [TITLE, LARGE, BODY, SMALL, CODE];

    fn width(text: &str, font: &NSFont) -> f64 {
        written(text, SMALL, font).size().width
    }

    #[test]
    fn every_letter_comes_from_our_own_files() {
        for letters in SIZES {
            for (is_italic, name) in [(false, "Geist"), (true, "Geist")] {
                let fonts =
                    [Weight::Regular, Weight::Medium, Weight::Strong].map(|weight| font(letters, weight, is_italic));
                for font in &fonts {
                    assert_eq!(font.pointSize(), letters.points);
                    let family = font.familyName().map(|name| name.to_string());
                    assert_eq!(family.as_deref(), Some(name), "{}", font.fontName());
                }
                let [regular, medium, strong] = fonts.each_ref().map(|font| width("Nothing is sent", font));
                assert!(regular < medium && medium < strong, "{regular} {medium} {strong}");
            }
        }
        assert_eq!(code().familyName().unwrap().to_string(), "Geist Mono");
        for signs in ["il1.", "...a", "->!=", "--=="] {
            assert_eq!(width(signs, &code()), width("MW0@", &code()), "{signs}: none is joined");
        }
    }

    #[test]
    fn capitals_are_in_the_middle_of_their_line() {
        for letters in SIZES {
            let font = font(letters, Weight::Regular, false);
            let near = |a: f64, b: f64| assert!((a - b).abs() < 0.01, "{letters:?}: {a} {b}");
            near(letters.capitals(), font.capHeight());
            near(letters.below(), -font.descender());
            near(font.ascender() + font.descender(), font.capHeight());
            near(letters.base() - letters.capitals() / 2.0, letters.pitch / 2.0);
        }
    }

    #[test]
    fn a_number_that_changes_stays_as_wide() {
        for letters in SIZES {
            let usual = font(letters, Weight::Regular, false);
            let even = even_digits(letters, Weight::Regular);
            let jumps = |font: &NSFont| (width("11:11", font) - width("20:48", font)).abs();
            assert!(
                jumps(&usual) > 0.1 * letters.points && jumps(&even) < 0.5,
                "{letters:?}"
            );
        }
    }
}
