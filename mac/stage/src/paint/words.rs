//! Words with their looks, measured.

use std::cell::OnceCell;
use std::ops::Range;

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSFont, NSForegroundColorAttributeName};
use objc2_core_text::{CTTypesetter, kCTRunDelegateAttributeName};
use objc2_foundation::{NSAttributedString, NSMutableAttributedString, NSRange, NSString};

use super::room::room;
use super::typeset::Typeset;
use crate::answer::Run;
use crate::colour::Colour;
use crate::geometry::Size;
use crate::lettering::{self, BODY, CODE, HEADING, LARGE, Letters, SMALL, Weight};
use crate::shapes::Ink;

/// All there are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Style {
    /// What the companion says, to read at a glance.
    Large,
    /// Over a part of an answer.
    Heading,
    /// To read.
    Body,
    /// To press.
    Strong,
    /// Beside a drawing.
    Label,
    Code,
}

impl Style {
    pub const ALL: [Style; 6] = [
        Style::Large,
        Style::Heading,
        Style::Body,
        Style::Strong,
        Style::Label,
        Style::Code,
    ];

    pub fn letters(self) -> Letters {
        match self {
            Style::Large => LARGE,
            Style::Heading => HEADING,
            Style::Body | Style::Strong => BODY,
            Style::Label => SMALL,
            Style::Code => CODE,
        }
    }

    pub fn font(self, is_italic: bool) -> Retained<NSFont> {
        let weight = match self {
            Style::Large | Style::Body => Weight::Regular,
            Style::Strong | Style::Label => Weight::Medium,
            Style::Heading => Weight::Strong,
            Style::Code => return lettering::code(),
        };
        lettering::font(self.letters(), weight, is_italic)
    }

    /// Of a part of a text in this one. Only a text to read has code.
    fn part(self, part: &Run) -> Retained<NSFont> {
        match part {
            Run { code: true, .. } if self == Style::Body => lettering::code(),
            Run { bold: true, .. } => lettering::font(self.letters(), Weight::Strong, part.italic),
            _ => self.font(part.italic),
        }
    }
}

pub(crate) fn colour(colour: Colour) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(colour.r, colour.g, colour.b, colour.a)
}

impl Ink for Colour {
    fn color(&self) -> Retained<NSColor> {
        colour(*self)
    }
}

pub(crate) struct Words {
    text: Retained<NSMutableAttributedString>,
    /// The first of them.
    pub letters: Letters,
    line: OnceCell<Typeset>,
}

impl Words {
    pub fn new(text: &str, style: Style, ink: Colour) -> Words {
        let run = Run {
            text: text.to_owned(),
            ..Run::default()
        };
        Words::marked(&[run], style, ink, ink)
    }

    /// With their bold and italic parts, and with code. What is bold is
    /// `stressed` with an ink of its own.
    pub fn marked(runs: &[Run], style: Style, ink: Colour, stressed: Colour) -> Words {
        let text = NSMutableAttributedString::new();
        for run in runs {
            let part = lettering::written(&run.text, style.letters(), &style.part(run));
            let ink = colour(if run.bold { stressed } else { ink });
            // SAFETY: a colour is what this attribute takes, and the range is
            // all of the part.
            unsafe {
                part.addAttribute_value_range(NSForegroundColorAttributeName, &ink, NSRange::new(0, part.length()))
            };
            text.appendAttributedString(&part);
        }
        Words {
            text,
            letters: style.letters(),
            line: OnceCell::new(),
        }
    }

    pub fn join(&mut self, more: &Words) {
        self.text.appendAttributedString(&more.text);
        self.line.take();
    }

    /// Another ink for what is in quotes, and for these. Before they are
    /// measured.
    pub fn quote(&self, ink: Colour) {
        let text = self.text.string().to_string();
        let (Some(from), Some(to)) = (text.find('“'), text.rfind('”')) else {
            return;
        };
        let count = |text: &str| text.encode_utf16().count();
        let quote = NSRange::new(count(&text[..from]), count(&text[from..]) - count(&text[to..]) + 1);
        // SAFETY: a colour is what this attribute takes, and the range is
        // inside of the text.
        unsafe {
            self.text
                .addAttribute_value_range(NSForegroundColorAttributeName, &colour(ink), quote)
        };
    }

    /// In place of that letter there is only room, so wide. Before they are
    /// measured.
    pub fn make_room(&self, letter: char, width: f64) {
        let Some(at) = self.find(letter) else { return };
        // SAFETY: this attribute takes what `room` makes, and the range is
        // inside of the text.
        unsafe {
            let name = kCTRunDelegateAttributeName.as_ref();
            self.text
                .addAttribute_value_range(name, (*room(width)).as_ref(), NSRange::new(at, 1))
        };
    }

    /// From where to where that goes. `None`: there is no such letter.
    pub fn room(&self, letter: char) -> Option<Range<f64>> {
        let at = self.find(letter)?;
        self.typeset().span(at..at + 1)
    }

    /// As `NSString` counts them.
    fn find(&self, letter: char) -> Option<usize> {
        let text = self.text.string().to_string();
        text.find(letter).map(|at| text[..at].encode_utf16().count())
    }

    pub fn text(&self) -> &NSMutableAttributedString {
        &self.text
    }

    /// All of them on one line.
    pub fn typeset(&self) -> &Typeset {
        self.line.get_or_init(|| Typeset::new(&self.text))
    }

    /// The same when there is so much room, or as many as fit there and dots.
    pub fn fitted(&self, width: f64) -> Typeset {
        let line = self.typeset();
        let last = self.text.length().saturating_sub(1);
        if last == 0 || line.width() <= width + 0.01 {
            return line.clone();
        }
        // SAFETY: the place is inside of the text, and the null pointer is for
        // what is not wanted. What comes of it is a look.
        let dots = unsafe {
            let look = self.text.attributesAtIndex_effectiveRange(last, std::ptr::null_mut());
            NSAttributedString::initWithString_attributes(
                NSAttributedString::alloc(),
                &NSString::from_str("…"),
                Some(&look),
            )
        };
        line.shortened(width, &Typeset::new(&dots))
    }

    /// What they fill on one line, which is never longer than that.
    pub fn line(&self, longest: f64) -> Size {
        Size::new(self.typeset().width().ceil().min(longest), self.letters.pitch)
    }

    /// As they break into lines of that width. Each keeps the space it ends
    /// with.
    pub fn lines(&self, width: f64) -> Vec<String> {
        // SAFETY: a typesetter is made of an attributed text.
        let breaks = unsafe { CTTypesetter::with_attributed_string((**self.text).as_ref()) };
        let text = self.text.string();
        let mut lines = Vec::new();
        let mut next = 0;
        while next < text.length() {
            // SAFETY: the place is inside of the text.
            let long = unsafe { breaks.suggest_line_break(next as isize, width) };
            let line = NSRange::new(next, long.max(1) as usize);
            lines.push(text.substringWithRange(line).to_string());
            next += line.length;
        }
        lines
    }
}
