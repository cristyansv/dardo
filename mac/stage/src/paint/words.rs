//! Words with their looks, measured.

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAttributedStringNSExtendedStringDrawing, NSColor, NSFont, NSFontAttributeName, NSFontDescriptorSymbolicTraits,
    NSFontWeightMedium, NSFontWeightRegular, NSFontWeightSemibold, NSForegroundColorAttributeName, NSLayoutManager,
    NSParagraphStyle, NSParagraphStyleAttributeName, NSStringDrawingOptions, NSTextContainer, NSTextStorage,
};
use objc2_foundation::{NSAttributedString, NSMutableAttributedString, NSRange, NSSize, NSString};

use crate::answer::Run;
use crate::brand::{BODY, LARGE};
use crate::colour::Colour;
use crate::geometry::Size;

/// All there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Style {
    /// What the companion says, to read at a glance.
    Large,
    /// On buttons, and beside drawings.
    Label,
    /// To read.
    Body,
    Code,
}

/// The font of a style. Labels are never bold: they are strong already.
pub(crate) fn font(style: Style, bold: bool, italic: bool) -> Retained<NSFont> {
    // SAFETY: all are constants of AppKit.
    let (regular, medium, strong) = unsafe { (NSFontWeightRegular, NSFontWeightMedium, NSFontWeightSemibold) };
    let weight = if bold { strong } else { regular };
    let font = match style {
        Style::Large => NSFont::systemFontOfSize_weight(LARGE, medium),
        Style::Label => NSFont::systemFontOfSize_weight(BODY, strong),
        Style::Body => NSFont::systemFontOfSize_weight(BODY, weight),
        // Its letters are wide: it looks as large as the others.
        Style::Code => NSFont::monospacedSystemFontOfSize_weight(BODY - 1.0, weight),
    };
    if !italic {
        return font;
    }
    let descriptor = font.fontDescriptor();
    let traits = descriptor.symbolicTraits() | NSFontDescriptorSymbolicTraits::TraitItalic;
    let leaning = descriptor.fontDescriptorWithSymbolicTraits(traits);
    NSFont::fontWithDescriptor_size(&leaning, font.pointSize()).unwrap_or(font)
}

pub(crate) fn colour(colour: Colour) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(colour.r, colour.g, colour.b, colour.a)
}

pub(crate) struct Words {
    text: Retained<NSMutableAttributedString>,
}

impl Words {
    pub fn new(text: &str, style: Style, ink: Colour) -> Words {
        let mut words = Words {
            text: NSMutableAttributedString::new(),
        };
        words.add(text, &font(style, false, false), ink);
        words
    }

    /// To read at a glance.
    pub fn strong(text: &str, ink: Colour) -> Words {
        let run = Run {
            text: text.to_owned(),
            ..Run::default()
        };
        Words::marked(&[run], true, ink)
    }

    /// Of an answer, with its bold and italic parts and its code.
    pub fn marked(runs: &[Run], bold: bool, ink: Colour) -> Words {
        let mut words = Words {
            text: NSMutableAttributedString::new(),
        };
        for run in runs {
            let style = if run.code { Style::Code } else { Style::Body };
            words.add(&run.text, &font(style, bold || run.bold, run.italic), ink);
        }
        words
    }

    pub fn add(&mut self, text: &str, font: &NSFont, ink: Colour) {
        let start = self.text.length();
        let text = NSAttributedString::initWithString(NSAttributedString::alloc(), &NSString::from_str(text));
        self.text.appendAttributedString(&text);
        let added = NSRange::new(start, text.length());
        // SAFETY: the values are of the kinds that these attributes take, and
        // the range is inside of the text.
        unsafe {
            self.text.addAttribute_value_range(NSFontAttributeName, font, added);
            self.text
                .addAttribute_value_range(NSForegroundColorAttributeName, &colour(ink), added);
        }
    }

    pub fn join(&mut self, more: &Words) {
        self.text.appendAttributedString(&more.text);
    }

    /// Of all its lines.
    pub fn lay(&mut self, style: &NSParagraphStyle) {
        let all = NSRange::new(0, self.text.length());
        // SAFETY: the value is of the kind that this attribute takes, and the
        // range is the whole text.
        unsafe {
            self.text
                .addAttribute_value_range(NSParagraphStyleAttributeName, style, all);
        }
    }

    pub fn text(&self) -> &NSMutableAttributedString {
        &self.text
    }

    /// What they fill on one line, which is never longer than that.
    pub fn line(&self, longest: f64) -> Size {
        let size = self.size(f64::from(f32::MAX));
        Size::new(size.w.min(longest), size.h)
    }

    /// As they break into lines of that width. Each keeps the space it ends
    /// with.
    pub fn lines(&self, width: f64) -> Vec<String> {
        let room = NSSize::new(width, f64::from(f32::MAX));
        let room = NSTextContainer::initWithSize(NSTextContainer::alloc(), room);
        room.setLineFragmentPadding(0.0);
        let breaks = NSLayoutManager::new();
        breaks.addTextContainer(&room);
        // It holds the others, and has to live as long as they are asked.
        let letters = NSTextStorage::new();
        letters.setAttributedString(&self.text);
        letters.addLayoutManager(&breaks);
        let text = letters.string();
        let mut lines = Vec::new();
        let mut next = 0;
        while next < breaks.numberOfGlyphs() {
            let mut line = NSRange::new(0, 0);
            // SAFETY: the range is written while the call lasts, and the null
            // pointer is one that is not wanted.
            let place = unsafe {
                breaks.lineFragmentRectForGlyphAtIndex_effectiveRange(next, &mut line);
                breaks.characterRangeForGlyphRange_actualGlyphRange(line, std::ptr::null_mut())
            };
            lines.push(text.substringWithRange(place).to_string());
            next = line.location + line.length.max(1);
        }
        lines
    }

    /// What they fill when no line is longer than `width`.
    pub fn size(&self, width: f64) -> Size {
        let options = NSStringDrawingOptions::UsesLineFragmentOrigin | NSStringDrawingOptions::UsesFontLeading;
        let room = NSSize::new(width, f64::from(f32::MAX));
        let area = self.text.boundingRectWithSize_options_context(room, options, None);
        Size::new(area.size.width.ceil(), area.size.height.ceil())
    }
}
