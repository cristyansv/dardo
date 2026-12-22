//! Words with their looks, measured.

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAttributedStringNSExtendedStringDrawing, NSColor, NSFont, NSFontAttributeName, NSFontWeightMedium,
    NSForegroundColorAttributeName, NSLayoutManager, NSStringDrawingOptions, NSTextContainer, NSTextStorage,
    NSTrackingAttributeName,
};
use objc2_foundation::{NSAttributedString, NSMutableAttributedString, NSNumber, NSRange, NSSize, NSString};

use crate::answer::Run;
use crate::brand::{BODY, LARGE, Letters, NAME, SMALL};
use crate::colour::Colour;
use crate::geometry::Size;
use crate::lettering::{self, Weight};
use crate::theme::WHITE;

/// All there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Style {
    /// What the companion says, to read at a glance.
    Large,
    /// To read.
    Body,
    /// To press, or over what is to read.
    Strong,
    /// Beside a drawing.
    Label,
    Code,
}

/// The system takes a while over the first words that it sets, and nobody
/// should wait for those.
pub(crate) fn warm() {
    for style in [Style::Large, Style::Body, Style::Strong, Style::Label] {
        let words = Words::new(NAME, style, WHITE);
        words.lines(1.0);
        words.line(1.0);
    }
}

impl Style {
    pub fn letters(self) -> Letters {
        match self {
            Style::Large => LARGE,
            Style::Body | Style::Strong => BODY,
            Style::Label | Style::Code => SMALL,
        }
    }

    pub fn font(self, is_italic: bool, ink: Colour) -> Retained<NSFont> {
        let weight = match self {
            Style::Large => Weight::Medium,
            Style::Body => Weight::Regular,
            Style::Strong | Style::Label => Weight::Strong,
            Style::Code => {
                // SAFETY: a constant of AppKit.
                let medium = unsafe { NSFontWeightMedium };
                return NSFont::monospacedSystemFontOfSize_weight(SMALL.points, medium);
            }
        };
        lettering::font(self.letters(), weight, is_italic, ink.brightness() > 0.5)
    }
}

pub(crate) fn colour(colour: Colour) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(colour.r, colour.g, colour.b, colour.a)
}

pub(crate) struct Words {
    text: Retained<NSMutableAttributedString>,
}

impl Words {
    pub fn new(text: &str, style: Style, ink: Colour) -> Words {
        let run = Run {
            text: text.to_owned(),
            ..Run::default()
        };
        Words::marked(&[run], style, ink)
    }

    /// With their bold and italic parts, and with code.
    pub fn marked(runs: &[Run], style: Style, ink: Colour) -> Words {
        let text = NSMutableAttributedString::new();
        for run in runs {
            let style = match run {
                Run { code: true, .. } => Style::Code,
                Run { bold: true, .. } => Style::Strong,
                _ => style,
            };
            let added = NSAttributedString::initWithString(NSAttributedString::alloc(), &NSString::from_str(&run.text));
            let place = NSRange::new(text.length(), added.length());
            text.appendAttributedString(&added);
            let tracking = NSNumber::new_f64(style.letters().tracking);
            // SAFETY: the values are of the kinds that these attributes take,
            // and the range is inside of the text.
            unsafe {
                text.addAttribute_value_range(NSFontAttributeName, &style.font(run.italic, ink), place);
                text.addAttribute_value_range(NSTrackingAttributeName, &tracking, place);
                text.addAttribute_value_range(NSForegroundColorAttributeName, &colour(ink), place);
            }
        }
        Words { text }
    }

    pub fn join(&mut self, more: &Words) {
        self.text.appendAttributedString(&more.text);
    }

    pub fn text(&self) -> &NSMutableAttributedString {
        &self.text
    }

    /// What they fill on one line, which is never longer than that.
    pub fn line(&self, longest: f64) -> Size {
        let options = NSStringDrawingOptions::UsesLineFragmentOrigin | NSStringDrawingOptions::UsesFontLeading;
        let room = NSSize::new(f64::from(f32::MAX), f64::from(f32::MAX));
        let area = self.text.boundingRectWithSize_options_context(room, options, None);
        Size::new(area.size.width.ceil().min(longest), area.size.height.ceil())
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
}
