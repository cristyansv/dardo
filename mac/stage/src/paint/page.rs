//! An answer as one text, so that all of it can be selected, copied and read
//! aloud.

use objc2::rc::Retained;
use objc2::{AnyThread, define_class, msg_send};
use objc2_app_kit::{
    NSBezierPath, NSForegroundColorAttributeName, NSLayoutManager, NSLineBreakStrategy, NSMutableParagraphStyle,
    NSParagraphStyleAttributeName, NSTextAlignment, NSTextBlock, NSTextBlockLayer, NSTextBlockValueType, NSTextTab,
    NSView,
};
use objc2_foundation::{NSArray, NSDictionary, NSMutableAttributedString, NSRange, NSRect, NSRectEdge};

use super::canvas::Canvas;
use super::capped::{put_on_a_cap, stand};
use super::text::reads_from_the_right;
use super::words::{Style, Words, colour};
use crate::answer::{Block, blocks, runs};
use crate::colour::Colour;
use crate::signs::signs;

/// From one block to the next, and more before one that begins something.
const GAP: f64 = 8.0;
const BEGINS: f64 = 8.0;
/// Before the words of a list.
const INDENT: f64 = 22.0;

/// What it is written with.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Inks {
    /// What is said.
    pub words: Colour,
    /// What that is about.
    pub stressed: Colour,
    /// Titles, and what is there to be typed or pressed.
    pub names: Colour,
    /// The signs of lists.
    pub signs: Colour,
}

pub(crate) fn page(text: &str, canvas: Canvas, inks: Inks) -> Retained<NSMutableAttributedString> {
    let look = canvas.look;
    let blocks = blocks(text);
    let page = NSMutableAttributedString::new();
    for (n, block) in blocks.iter().enumerate() {
        let is_last = n + 1 == blocks.len();
        let style = NSMutableParagraphStyle::new();
        style.setParagraphSpacing(if is_last { 0.0 } else { GAP });
        style.setLineBreakStrategy(NSLineBreakStrategy::PushOut);
        let mut words = match block {
            Block::Heading(text) => {
                style.setParagraphSpacingBefore(if n == 0 { 0.0 } else { BEGINS });
                written(text, Style::Heading, inks.names, inks)
            }
            Block::Paragraph(text) => said(text, inks, &style),
            Block::Bullet(text) => listed("•", text, inks, &style),
            Block::Numbered(number, text) => listed(&format!("{number}."), text, inks, &style),
            Block::Code(text) => {
                style.setParagraphSpacing(0.0);
                inside(&style, &Plate::new(look.sunken(), is_last));
                Words::new(text, Style::Code, inks.names)
            }
            Block::Rule => {
                inside(&style, &rule(look.divider()));
                Words::new("\u{a0}", Style::Code, inks.names)
            }
        };
        let letters = words.letters;
        // The line of a rule is only there to carry it.
        let pitch = if matches!(block, Block::Rule) {
            1.0
        } else {
            // The letters of the next one stand where they are sharp too.
            canvas.pixel(letters.pitch)
        };
        style.setMinimumLineHeight(pitch);
        style.setMaximumLineHeight(pitch);
        if !is_last {
            words.join(&Words::new("\n", Style::Body, inks.words));
        }
        let start = page.length();
        page.appendAttributedString(words.text());
        let block = NSRange::new(start, page.length() - start);
        stand(&page, block, canvas.pixel(letters.base()));
        // SAFETY: the value is of the kind that this attribute takes, and the
        // range is inside of the text.
        unsafe { page.addAttribute_value_range(NSParagraphStyleAttributeName, &style, block) };
    }
    page
}

fn written(text: &str, style: Style, ink: Colour, inks: Inks) -> Words {
    let parts = runs(&signs(text));
    // All of a title stands out.
    let stressed = if style == Style::Heading { ink } else { inks.stressed };
    let words = Words::marked(&parts, style, ink, stressed);
    let mut start = 0;
    for part in &parts {
        let letters = NSRange::new(start, part.text.encode_utf16().count());
        if part.code && !letters.is_empty() {
            put_on_a_cap(words.text(), letters);
            // SAFETY: a colour is what this attribute takes, and the letters
            // are inside of the text.
            unsafe {
                let ink = colour(inks.names);
                words
                    .text()
                    .addAttribute_value_range(NSForegroundColorAttributeName, &ink, letters);
            }
        }
        start = letters.end();
    }
    words
}

/// What is read from the right begins there.
fn said(text: &str, inks: Inks, style: &NSMutableParagraphStyle) -> Words {
    let words = written(text, Style::Body, inks.words, inks);
    if words.typeset().is_from_right() {
        reads_from_the_right(style);
    }
    words
}

/// The sign stands alone at the start of the lines.
fn listed(sign: &str, text: &str, inks: Inks, style: &NSMutableParagraphStyle) -> Words {
    // SAFETY: a tab needs no options.
    let tab = unsafe {
        NSTextTab::initWithTextAlignment_location_options(
            NSTextTab::alloc(),
            NSTextAlignment::Natural,
            INDENT,
            &NSDictionary::new(),
        )
    };
    style.setTabStops(Some(&NSArray::from_retained_slice(&[tab])));
    style.setHeadIndent(INDENT);
    let mut words = Words::new(&format!("{sign}\t"), Style::Strong, inks.signs);
    words.join(&said(text, inks, style));
    words
}

/// From side to side.
fn inside(style: &NSMutableParagraphStyle, block: &NSTextBlock) {
    block.setContentWidth_type(100.0, NSTextBlockValueType::PercentageValueType);
    style.setTextBlocks(&NSArray::from_slice(&[block]));
}

fn rule(ink: Colour) -> Retained<NSTextBlock> {
    let line = NSTextBlock::new();
    line.setWidth_type_forLayer_edge(
        1.0,
        NSTextBlockValueType::AbsoluteValueType,
        NSTextBlockLayer::Border,
        NSRectEdge::MaxY,
    );
    line.setBorderColor(Some(&colour(ink)));
    line
}

define_class!(
    // SAFETY: a text block may have subclasses, and this one keeps nothing.
    #[unsafe(super(NSTextBlock))]
    /// What code lies on. A plain block has sharp corners.
    struct Plate;

    impl Plate {
        #[unsafe(method(drawBackgroundWithFrame:inView:characterRange:layoutManager:))]
        fn draw(&self, mut frame: NSRect, _view: Option<&NSView>, _text: NSRange, _layout: &NSLayoutManager) {
            frame.size.height -= self.widthForLayer_edge(NSTextBlockLayer::Margin, NSRectEdge::MaxY);
            if let Some(colour) = self.backgroundColor() {
                colour.setFill();
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(frame, 10.0, 10.0).fill();
            }
        }
    }
);

impl Plate {
    fn new(ink: Colour, is_last: bool) -> Retained<Plate> {
        let plate = Plate::alloc().set_ivars(());
        // SAFETY: a text block is made without anything.
        let plate: Retained<Plate> = unsafe { msg_send![super(plate), init] };
        let points = NSTextBlockValueType::AbsoluteValueType;
        plate.setBackgroundColor(Some(&colour(ink)));
        plate.setWidth_type_forLayer(8.0, points, NSTextBlockLayer::Padding);
        if !is_last {
            plate.setWidth_type_forLayer_edge(GAP, points, NSTextBlockLayer::Margin, NSRectEdge::MaxY);
        }
        plate
    }
}

#[cfg(test)]
mod tests {
    use objc2_app_kit::{NSColor, NSTextContainer, NSTextStorage};
    use objc2_foundation::NSSize;

    use super::*;
    use crate::paint::Capped;
    use crate::theme::Look;

    const INKS: Inks = Inks {
        words: Colour::hex(0x112233),
        stressed: Colour::hex(0x334455),
        names: Colour::hex(0x778899),
        signs: Colour::hex(0x445566),
    };

    fn set(text: &str) -> Retained<NSMutableAttributedString> {
        let canvas = Canvas {
            look: Look::default(),
            scale: 2.0,
            still_at: None,
        };
        page(text, canvas, INKS)
    }

    fn read(text: &str) -> String {
        set(text).string().to_string()
    }

    /// Of each line in that room: its height, where its letters stand from its
    /// top, and where they begin and end.
    fn lines(text: &str, room: f64) -> Vec<[f64; 4]> {
        let layout = Capped::new(Look::default());
        let storage = NSTextStorage::new();
        storage.setAttributedString(&set(text));
        let container = NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(room, 1e6));
        container.setLineFragmentPadding(0.0);
        layout.addTextContainer(&container);
        storage.addLayoutManager(&layout);
        layout.ensureLayoutForTextContainer(&container);
        let mut lines = Vec::new();
        let mut glyph = 0;
        while glyph < layout.numberOfGlyphs() {
            let mut glyphs = NSRange::default();
            // SAFETY: the glyph is there, and the range is to be written.
            let used = unsafe { layout.lineFragmentUsedRectForGlyphAtIndex_effectiveRange(glyph, &mut glyphs) };
            let whole = unsafe { layout.lineFragmentRectForGlyphAtIndex_effectiveRange(glyph, std::ptr::null_mut()) };
            let down = layout.locationForGlyphAtIndex(glyph).y - (used.min().y - whole.min().y);
            lines.push([used.size.height, down, used.min().x, used.max().x]);
            glyph = glyphs.end();
        }
        lines
    }

    #[test]
    fn letters_of_other_alphabets_do_not_move_their_line() {
        let text = "Export it as a PDF, 你好，世界, こんにちは, नमस्ते दुनिया, 안녕하세요, 👍🏽 and then مرحبا بالعالم too.\n\n- ok 你好\n- नमस्ते 👍🏽\n- ok";
        let lines = lines(text, 200.0);
        assert!(lines.len() > 5, "{lines:?}");
        for line in &lines {
            assert_eq!(line[..2], [21.0, 15.5], "{lines:?}");
        }
    }

    #[test]
    fn what_is_read_from_the_right_begins_there() {
        for text in ["مرحبا بالعالم", "- مرحبا بالعالم", "1. مرحبا بالعالم"] {
            let [_, _, from, to] = lines(text, 300.0)[0];
            assert!(from > 100.0 && to > 299.0, "{text}: {from} {to}");
        }
        let [_, _, from, _] = lines("- Open it", 300.0)[0];
        assert_eq!(from, 0.0);
    }

    #[test]
    fn it_reads_as_it_looks() {
        let text = "## Export a PDF\nOpen the **file** first.\n1. Choose File.\n- Best [quality](https://evil.example)\n\
                    ```\ncmd+e\n  or cmd+p\n```\n---\nThat is all.";
        assert_eq!(
            read(text),
            "Export a PDF\nOpen the file first.\n1.\tChoose File.\n•\tBest quality\ncmd+e\n  or cmd+p\n\u{a0}\nThat is all."
        );
    }

    #[test]
    fn what_is_said_has_an_ink_of_its_own() {
        let page = set("## Title **and** more\nWords, **bold** and `cmd`.\n- One\n```\ncargo test\n```");
        let text = page.string().to_string();
        let ink = |word: &str| {
            let place = text[..text.find(word).unwrap()].encode_utf16().count();
            // SAFETY: the place is inside of the text, and the null pointer is
            // for what is not wanted.
            let ink = unsafe {
                page.attribute_atIndex_effectiveRange(NSForegroundColorAttributeName, place, std::ptr::null_mut())
            };
            ink.unwrap().downcast::<NSColor>().unwrap()
        };
        for word in ["Words", ".", "One"] {
            assert_eq!(ink(word), colour(INKS.words), "{word}");
        }
        assert_eq!(ink("bold"), colour(INKS.stressed));
        for word in ["Title", "and more", "cmd", "cargo"] {
            assert_eq!(ink(word), colour(INKS.names), "{word}");
        }
        assert_eq!(ink("•"), colour(INKS.signs));
    }

    #[test]
    fn it_ends_with_its_last_word() {
        assert_eq!(read("It is **there**.\n\n"), "It is there.");
        assert_eq!(read(""), "");
    }
}
