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
use super::underlined::underline;
use super::words::{Style, Words, colour};
use crate::answer::{Block, blocks, runs};
use crate::colour::Colour;
use crate::signs::signs;
use crate::stress::lined;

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
    /// What that is about, and titles.
    pub stressed: Colour,
    /// What is there to be typed or pressed.
    pub names: Colour,
    /// The signs of lists.
    pub signs: Colour,
    /// The one of a list without numbers.
    pub sign: &'static str,
}

/// The words that a text begins with, and how they are set. `None`: it begins
/// with what goes from side to side.
pub(crate) fn begins(text: &str) -> Option<(String, Style)> {
    match blocks(text).into_iter().next()? {
        Block::Heading(words) => Some((words, Style::Heading)),
        Block::Paragraph(words) | Block::Bullet(words) | Block::Numbered(_, words) => Some((words, Style::Body)),
        Block::Code(_) | Block::Rule => None,
    }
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
                said(text, Style::Heading, inks, &style)
            }
            Block::Paragraph(text) => said(text, Style::Body, inks, &style),
            Block::Bullet(text) => listed(inks.sign, text, inks, &style),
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

/// A title, or words to read. What is read from the right begins there.
fn said(text: &str, style: Style, inks: Inks, lines: &NSMutableParagraphStyle) -> Words {
    let parts = runs(&signs(text));
    let is_title = style == Style::Heading;
    let ink = if is_title { inks.stressed } else { inks.words };
    let words = Words::marked(&parts, style, ink, inks.stressed);
    let letters: Vec<char> = parts.iter().flat_map(|part| part.text.chars()).collect();
    let units = |letters: &[char]| letters.iter().map(|letter| letter.len_utf16()).sum::<usize>();
    // A title stands out by itself.
    let lined = if is_title { Vec::new() } else { lined(&parts) };
    for part in lined {
        let place = NSRange::new(units(&letters[..part.start]), units(&letters[part]));
        underline(words.text(), place, style.letters().capitals());
    }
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
    if words.typeset().is_from_right() {
        reads_from_the_right(lines);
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
    words.join(&said(text, Style::Body, inks, style));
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
    use crate::paint::{Capped, underlines};
    use crate::theme::Look;

    const INKS: Inks = Inks {
        words: Colour::hex(0x112233),
        stressed: Colour::hex(0x334455),
        names: Colour::hex(0x778899),
        signs: Colour::hex(0x445566),
        sign: "•",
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

    /// Laid out in a room that wide.
    fn laid_out(text: &str, room: f64) -> (Retained<Capped>, Retained<NSTextContainer>, Retained<NSTextStorage>) {
        let layout = Capped::new(Look::default());
        let storage = NSTextStorage::new();
        storage.setAttributedString(&set(text));
        let container = NSTextContainer::initWithSize(NSTextContainer::alloc(), NSSize::new(room, 1e6));
        container.setLineFragmentPadding(0.0);
        layout.addTextContainer(&container);
        storage.addLayoutManager(&layout);
        layout.ensureLayoutForTextContainer(&container);
        (layout, container, storage)
    }

    /// Of each line in that room: its height, where its letters stand from its
    /// top, and where they begin and end.
    fn lines(text: &str, room: f64) -> Vec<[f64; 4]> {
        let (layout, _room, _text) = laid_out(text, room);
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
        for text in [
            "مرحبا بالعالم",
            "- مرحبا بالعالم",
            "1. مرحبا بالعالم",
            "## مرحبا بالعالم",
        ] {
            let [_, _, from, to] = lines(text, 300.0)[0];
            assert!(from > 100.0 && to > 299.0, "{text}: {from} {to}");
        }
        let [_, _, from, _] = lines("- Open it", 300.0)[0];
        assert_eq!(from, 0.0);
    }

    /// The lines under its words: from where to where, how far down, and
    /// whether they grow from the right.
    fn under(text: &str, room: f64) -> Vec<(f64, f64, f64, bool)> {
        let (layout, _room, _text) = laid_out(text, room);
        let lines = underlines(&layout).into_iter();
        lines
            .map(|line| (line.area.x, line.area.right(), line.area.y, line.is_from_right))
            .collect()
    }

    fn wide(text: &str, style: Style) -> f64 {
        Words::new(text, style, INKS.words).typeset().width()
    }

    #[test]
    fn a_line_is_under_what_stands_out_and_not_under_a_title() {
        let lines = under(
            "## **Today**:\n- **10:00** Review\n- **13:30,** lunch, with **Ana**\n\nIt is all.",
            300.0,
        );
        assert_eq!(lines.len(), 2, "{lines:?}");
        for (line, (hour, base)) in lines
            .iter()
            .zip([("10:00", 24.0 + GAP + 15.5), ("13:30", 24.0 + 21.0 + 2.0 * GAP + 15.5)])
        {
            let long = wide(hour, Style::Strong);
            assert!(
                (line.0 - INDENT).abs() < 0.5 && (line.1 - INDENT - long).abs() < 1.5,
                "{line:?} {long}"
            );
            assert!((line.2 - base - 0.3 * 14.0 * 0.71).abs() < 1e-6, "{line:?}");
        }
        assert!(under("It is at four, in `notes.md`.", 300.0).is_empty());
    }

    #[test]
    fn a_part_that_goes_on_in_the_next_line_has_one_in_each() {
        let (text, room) = ("It is **the third budget of the design team**, for now.", 130.0);
        let (lines, all) = (under(text, room), lines(text, room));
        let space = wide(" ", Style::Strong);
        assert!(lines.len() > 1, "{lines:?}");
        for (n, (from, to, down, is_from_right)) in lines.iter().enumerate() {
            let row = (down / 21.0) as usize;
            assert_eq!((row, is_from_right), (n + (lines[0].2 / 21.0) as usize, &false));
            assert!(*from >= 0.0 && *to <= room && to > from, "{lines:?}");
            assert!(n == 0 || *from < 0.01, "it goes on at the start of the line");
            let is_last = n + 1 == lines.len();
            assert!(
                is_last || (all[row][3] - space - to).abs() < 0.5,
                "not under the space at its end: {to} {all:?}"
            );
        }
    }

    #[test]
    fn a_line_lies_under_its_words_and_no_farther() {
        for text in [
            "It is at **four**, with Ana.",
            "הפגישה הבאה ב־**16:00**, בחדר",
            "الاجتماع في الساعة **الرابعة** مع فريق",
            "The next is **الرابعة** then",
        ] {
            let [(from, to, _, is_from_right)] = under(text, 400.0)[..] else {
                panic!("one is under {text}")
            };
            // As one line is set that nobody breaks.
            let runs = runs(text);
            let words = Words::marked(&runs, Style::Body, INKS.words, INKS.stressed);
            let [before, long] = [0, 1].map(|part| runs[part].text.encode_utf16().count());
            let span = words.typeset().span(before..before + long).unwrap();
            assert_eq!(is_from_right, words.typeset().is_from_right(), "{text}");
            let left = if is_from_right {
                400.0 - words.typeset().width()
            } else {
                0.0
            };
            assert!(
                (from - left - span.start).abs() < 0.5 && (to - left - span.end).abs() < 0.5,
                "{text}: {from} {to} and not {span:?} from {left}"
            );
        }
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
    fn its_first_line_has_words_or_goes_from_side_to_side() {
        for (text, expected) in [
            ("## Today\n- Lunch", Some(("Today", Style::Heading))),
            ("\n\nIt is\nhere.\n\n- One", Some(("It is here.", Style::Body))),
            ("- One\n- Two", Some(("One", Style::Body))),
            ("1. One", Some(("One", Style::Body))),
            ("```\nls\n```\nIt lists.", None),
            ("---\nIt is all.", None),
            ("", None),
        ] {
            let expected = expected.map(|(words, style)| (words.to_owned(), style));
            assert_eq!(begins(text), expected, "{text}");
        }
    }

    #[test]
    fn a_list_has_the_sign_that_it_is_written_with() {
        let canvas = Canvas {
            look: Look::default(),
            scale: 2.0,
            still_at: None,
        };
        let page = page("- One\n1. Two", canvas, Inks { sign: "✕", ..INKS });
        assert_eq!(page.string().to_string(), "✕\tOne\n1.\tTwo");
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
        for word in ["bold", "Title", "and more"] {
            assert_eq!(ink(word), colour(INKS.stressed), "{word}");
        }
        for word in ["cmd", "cargo"] {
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
