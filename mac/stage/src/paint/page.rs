//! An answer as one text, so that all of it can be selected, copied and read
//! aloud.

use objc2::rc::Retained;
use objc2::{AnyThread, define_class, msg_send};
use objc2_app_kit::{
    NSBaselineOffsetAttributeName, NSBezierPath, NSLayoutManager, NSLineBreakStrategy, NSMutableParagraphStyle,
    NSParagraphStyleAttributeName, NSTextAlignment, NSTextBlock, NSTextBlockLayer, NSTextBlockValueType, NSTextTab,
    NSView,
};
use objc2_foundation::{NSArray, NSDictionary, NSMutableAttributedString, NSNumber, NSRange, NSRect, NSRectEdge};

use super::canvas::Canvas;
use super::capped::put_on_a_cap;
use super::words::{Style, Words, colour};
use crate::answer::{Block, blocks, runs};
use crate::colour::Colour;
use crate::signs::signs;
use crate::theme::Look;

/// From one block to the next, and more before one that begins something.
const GAP: f64 = 8.0;
const BEGINS: f64 = 8.0;
/// Before the words of a list.
const INDENT: f64 = 22.0;

pub(crate) fn page(text: &str, canvas: Canvas, accent: Colour) -> Retained<NSMutableAttributedString> {
    let look = canvas.look;
    let ink = look.ink();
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
                written(text, Style::Heading, look)
            }
            Block::Paragraph(text) => written(text, Style::Body, look),
            Block::Bullet(text) => listed("•", accent, text, look, &style),
            Block::Numbered(number, text) => listed(&format!("{number}."), accent, text, look, &style),
            Block::Code(text) => {
                style.setParagraphSpacing(0.0);
                inside(&style, &Plate::new(look.sunken(), is_last));
                Words::new(text, Style::Code, ink)
            }
            Block::Rule => {
                inside(&style, &rule(look.divider()));
                Words::new("\u{a0}", Style::Code, ink)
            }
        };
        let letters = words.letters;
        // The line of a rule is only there to carry it.
        let pitch = if matches!(block, Block::Rule) {
            1.0
        } else {
            letters.pitch
        };
        style.setMinimumLineHeight(pitch);
        style.setMaximumLineHeight(pitch);
        if !is_last {
            words.join(&Words::new("\n", Style::Body, ink));
        }
        // Else its letters stand at the bottom of their lines.
        let up = letters.pitch - letters.below() - canvas.pixel(letters.base());
        let start = page.length();
        page.appendAttributedString(words.text());
        let block = NSRange::new(start, page.length() - start);
        // SAFETY: the values are of the kinds that these attributes take, and
        // the range is inside of the text.
        unsafe {
            page.addAttribute_value_range(NSParagraphStyleAttributeName, &style, block);
            page.addAttribute_value_range(NSBaselineOffsetAttributeName, &NSNumber::new_f64(up), block);
        }
    }
    page
}

fn written(text: &str, style: Style, look: Look) -> Words {
    let parts = runs(&signs(text));
    let words = Words::marked(&parts, style, look.ink());
    let mut start = 0;
    for part in &parts {
        let letters = NSRange::new(start, part.text.encode_utf16().count());
        if part.code && !letters.is_empty() {
            put_on_a_cap(words.text(), letters, look);
        }
        start = letters.end();
    }
    words
}

/// The sign stands alone at the start of the lines.
fn listed(sign: &str, accent: Colour, text: &str, look: Look, style: &NSMutableParagraphStyle) -> Words {
    // SAFETY: a tab needs no options.
    let tab = unsafe {
        NSTextTab::initWithTextAlignment_location_options(
            NSTextTab::alloc(),
            NSTextAlignment::Left,
            INDENT,
            &NSDictionary::new(),
        )
    };
    style.setTabStops(Some(&NSArray::from_retained_slice(&[tab])));
    style.setHeadIndent(INDENT);
    let mut words = Words::new(&format!("{sign}\t"), Style::Strong, accent);
    words.join(&written(text, Style::Body, look));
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
    use super::*;

    fn read(text: &str) -> String {
        let canvas = Canvas {
            look: Look::default(),
            scale: 2.0,
            still_at: None,
        };
        page(text, canvas, canvas.look.accent()).string().to_string()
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
    fn it_ends_with_its_last_word() {
        assert_eq!(read("It is **there**.\n\n"), "It is there.");
        assert_eq!(read(""), "");
    }
}
