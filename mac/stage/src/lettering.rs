//! The font of all words: the system's own, with a round a.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::{
    NSFont, NSFontDescriptorSymbolicTraits, NSFontFeatureSelectorIdentifierKey, NSFontFeatureSettingsAttribute,
    NSFontFeatureTypeIdentifierKey, NSFontVariationAttribute, NSFontWeightRegular,
};
use objc2_foundation::{NSArray, NSDictionary, NSNumber};

use crate::brand::Letters;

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
/// A round a, and a 6 and a 9 with straight sides: a set of letters that look
/// different, and its members.
const SHAPES: i32 = 35;
const ROUND_A: i32 = 14;
const STRAIGHT_DIGITS: i32 = 2;

/// `on_dark`: the letters are light.
pub fn font(letters: Letters, weight: Weight, is_italic: bool, on_dark: bool) -> Retained<NSFont> {
    let grade = if on_dark { ON_DARK } else { ON_LIGHT };
    let places = [f64::from(weight as u16), letters.width, letters.cut, grade];
    let axes = AXES.map(|axis| NSNumber::new_u32(u32::from_be_bytes(*axis)));
    let axes =
        NSDictionary::from_retained_objects(&axes.each_ref().map(|axis| &**axis), &places.map(NSNumber::new_f64));
    // SAFETY: constants of AppKit.
    let (regular, is_of, is) = unsafe {
        (
            NSFontWeightRegular,
            NSFontFeatureTypeIdentifierKey,
            NSFontFeatureSelectorIdentifierKey,
        )
    };
    let shape = |one: i32| NSDictionary::from_retained_objects(&[is_of, is], &[SHAPES, one].map(NSNumber::new_i32));
    let shapes = NSArray::from_retained_slice(&[ROUND_A, STRAIGHT_DIGITS].map(shape));
    let plain = NSFont::systemFontOfSize_weight(letters.points, regular);
    let mut look = plain.fontDescriptor();
    if is_italic {
        let traits = look.symbolicTraits() | NSFontDescriptorSymbolicTraits::TraitItalic;
        look = look.fontDescriptorWithSymbolicTraits(traits);
    }
    // SAFETY: the values are of the kinds that these attributes take.
    let look = unsafe {
        let attributes = NSDictionary::<_, AnyObject>::from_slices(
            &[NSFontVariationAttribute, NSFontFeatureSettingsAttribute],
            &[axes.as_ref(), shapes.as_ref()],
        );
        look.fontDescriptorByAddingAttributes(&attributes)
    };
    NSFont::fontWithDescriptor_size(&look, letters.points).unwrap_or(plain)
}

#[cfg(test)]
mod tests {
    use objc2_app_kit::{NSFontAttributeName, NSStringDrawing};
    use objc2_foundation::NSString;

    use super::*;
    use crate::brand::{BODY, LARGE, SMALL};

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
    fn a_text_breaks_the_same_on_dark_and_on_light() {
        for weight in [Weight::Regular, Weight::Medium, Weight::Strong] {
            let [dark, light] = [true, false].map(|on_dark| font(BODY, weight, false, on_dark));
            assert_ne!(dark, light);
            assert_eq!(width("Nothing is sent", &dark), width("Nothing is sent", &light));
        }
    }
}
