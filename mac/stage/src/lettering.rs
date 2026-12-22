//! All that is said of letters: their font, sizes, weights and spacing, over
//! the screen and in the windows. The font is the system's own, with a round a.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSFont, NSFontDescriptor, NSFontDescriptorSymbolicTraits, NSFontFeatureSelectorIdentifierKey,
    NSFontFeatureSettingsAttribute, NSFontFeatureTypeIdentifierKey, NSFontVariationAttribute, NSFontWeightMedium,
    NSFontWeightRegular,
};
use objc2_foundation::{NSArray, NSDictionary, NSNumber};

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

/// How strong letters are, as their font counts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    Regular = 430,
    Medium = 500,
    Strong = 600,
}

/// Dark letters on light look thinner than light ones on dark. A higher grade
/// makes their strokes thicker, and none of them wider.
const ON_LIGHT: f64 = 430.0;
const ON_DARK: f64 = 400.0;

/// The axes of the font: weight, width, optical size and grade.
const AXES: [&[u8; 4]; 4] = [b"wght", b"wdth", b"opsz", b"GRAD"];
/// Letters and digits that look different: a set of them in the font, and a
/// member of it. A round a, a 6 and a 9 with straight sides, and digits that
/// are all as wide.
type Shape = [i32; 2];
const ROUND_A: Shape = [35, 14];
const STRAIGHT_DIGITS: Shape = [35, 2];
const EVEN_DIGITS: Shape = [6, 0];

/// `on_dark`: the letters are light.
pub fn font(letters: Letters, weight: Weight, is_italic: bool, on_dark: bool) -> Retained<NSFont> {
    let grade = if on_dark { ON_DARK } else { ON_LIGHT };
    let places = [f64::from(weight as u16), letters.width, letters.cut, grade];
    let axes = AXES.map(|axis| NSNumber::new_u32(u32::from_be_bytes(*axis)));
    let axes =
        NSDictionary::from_retained_objects(&axes.each_ref().map(|axis| &**axis), &places.map(NSNumber::new_f64));
    // SAFETY: a constant of AppKit.
    let plain = NSFont::systemFontOfSize_weight(letters.points, unsafe { NSFontWeightRegular });
    let mut look = plain.fontDescriptor();
    if is_italic {
        let traits = look.symbolicTraits() | NSFontDescriptorSymbolicTraits::TraitItalic;
        look = look.fontDescriptorWithSymbolicTraits(traits);
    }
    // SAFETY: the axes are what this attribute takes.
    let look = unsafe {
        let axes = NSDictionary::<_, AnyObject>::from_slices(&[NSFontVariationAttribute], &[axes.as_ref()]);
        look.fontDescriptorByAddingAttributes(&axes)
    };
    shaped(&look, letters.points, &[ROUND_A, STRAIGHT_DIGITS]).unwrap_or(plain)
}

/// Of what a machine reads: every sign is as wide.
pub fn code() -> Retained<NSFont> {
    // SAFETY: a constant of AppKit.
    let medium = unsafe { NSFontWeightMedium };
    NSFont::monospacedSystemFontOfSize_weight(SMALL.points, medium)
}

/// The same for numbers that change, or that stand under each other.
pub fn even_digits(font: &NSFont) -> Retained<NSFont> {
    let shapes = [ROUND_A, STRAIGHT_DIGITS, EVEN_DIGITS];
    shaped(&font.fontDescriptor(), font.pointSize(), &shapes).unwrap_or_else(|| font.into())
}

fn shaped(look: &NSFontDescriptor, points: f64, shapes: &[Shape]) -> Option<Retained<NSFont>> {
    // SAFETY: constants of AppKit.
    let names = unsafe { [NSFontFeatureTypeIdentifierKey, NSFontFeatureSelectorIdentifierKey] };
    let shapes: Vec<_> = shapes
        .iter()
        .map(|shape| NSDictionary::from_retained_objects(&names, &shape.map(NSNumber::new_i32)))
        .collect();
    let shapes = NSArray::from_retained_slice(&shapes);
    // SAFETY: the shapes are what this attribute takes.
    let look = unsafe {
        let shapes = NSDictionary::<_, AnyObject>::from_slices(&[NSFontFeatureSettingsAttribute], &[shapes.as_ref()]);
        look.fontDescriptorByAddingAttributes(&shapes)
    };
    NSFont::fontWithDescriptor_size(&look, points)
}

#[cfg(test)]
mod tests {
    use objc2_app_kit::{NSFontAttributeName, NSStringDrawing};
    use objc2_foundation::NSString;

    use super::*;

    fn width(text: &str, font: &NSFont) -> f64 {
        let text = NSString::from_str(text);
        // SAFETY: a font is what this attribute takes.
        let look = unsafe { NSDictionary::<_, AnyObject>::from_slices(&[NSFontAttributeName], &[font.as_ref()]) };
        // SAFETY: as above.
        unsafe { text.sizeWithAttributes(Some(&look)) }.width
    }

    #[test]
    fn every_size_is_set_in_letters_of_its_own() {
        for letters in [LARGE, BODY, SMALL] {
            let ours = font(letters, Weight::Regular, false, true);
            assert_eq!(ours.pointSize(), letters.points);
            // SAFETY: a constant of AppKit.
            let system = NSFont::systemFontOfSize_weight(letters.points, unsafe { NSFontWeightRegular });
            let wider = width("Nothing is sent", &ours) / width("Nothing is sent", &system);
            assert!(wider > 1.02 && wider < 1.15, "{letters:?}: {wider}");
        }
    }

    #[test]
    fn a_number_that_changes_stays_as_wide() {
        for letters in [LARGE, BODY, SMALL] {
            let usual = font(letters, Weight::Regular, false, true);
            let even = even_digits(&usual);
            let jumps = |font: &NSFont| (width("11:11", font) - width("20:48", font)).abs();
            // The colon is a little closer to a 1.
            assert!(jumps(&usual) > 2.0 && jumps(&even) < 0.5, "{letters:?}");
            assert_eq!(
                width("Nothing", &even),
                width("Nothing", &usual),
                "the letters are the same"
            );
        }
    }

    #[test]
    fn a_text_breaks_the_same_on_dark_and_on_light() {
        for weight in [Weight::Regular, Weight::Medium, Weight::Strong] {
            let [dark, light] = [true, false].map(|on_dark| font(BODY, weight, false, on_dark));
            assert_ne!(dark, light);
            assert_eq!(width("Nothing is sent", &dark), width("Nothing is sent", &light));
        }
    }
}
