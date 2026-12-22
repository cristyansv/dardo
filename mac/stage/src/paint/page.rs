//! An answer as one text, so that all of it can be selected, copied and read
//! aloud.

use objc2::rc::Retained;
use objc2::{AnyThread, define_class, msg_send};
use objc2_app_kit::{
    NSBezierPath, NSLayoutManager, NSMutableParagraphStyle, NSTextAlignment, NSTextBlock, NSTextBlockLayer,
    NSTextBlockValueType, NSTextTab, NSView,
};
use objc2_foundation::{NSArray, NSDictionary, NSMutableAttributedString, NSRange, NSRect, NSRectEdge};

use super::words::{Style, Words, colour, font};
use crate::answer::{Block, blocks, runs};
use crate::colour::Colour;
use crate::theme::Look;

/// From one block to the next.
const GAP: f64 = 8.0;
/// Before the words of a list.
const INDENT: f64 = 22.0;

pub(crate) fn page(text: &str, look: Look, accent: Colour) -> Retained<NSMutableAttributedString> {
    let ink = look.ink();
    let blocks = blocks(text);
    let page = NSMutableAttributedString::new();
    for (n, block) in blocks.iter().enumerate() {
        let is_last = n + 1 == blocks.len();
        let style = NSMutableParagraphStyle::new();
        style.setParagraphSpacing(if is_last { 0.0 } else { GAP });
        let mut words = match block {
            Block::Heading(text) => Words::marked(&runs(text), true, ink),
            Block::Paragraph(text) => Words::marked(&runs(text), false, ink),
            Block::Bullet(text) => listed("•", accent, text, ink, &style),
            Block::Numbered(number, text) => listed(&format!("{number}."), accent, text, ink, &style),
            Block::Code(text) => {
                style.setParagraphSpacing(0.0);
                inside(&style, &Plate::new(look.sunken(), is_last));
                Words::new(text, Style::Code, ink)
            }
            Block::Rule => {
                // Its line of text is only there to carry it.
                style.setMaximumLineHeight(1.0);
                inside(&style, &rule(look.divider()));
                Words::new("\u{a0}", Style::Code, ink)
            }
        };
        if !is_last {
            words.add("\n", &font(Style::Body, false, false), ink);
        }
        words.lay(&style);
        page.appendAttributedString(words.text());
    }
    page
}

/// The sign stands alone at the start of the lines.
fn listed(sign: &str, accent: Colour, text: &str, ink: Colour, style: &NSMutableParagraphStyle) -> Words {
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
    let mut words = Words::strong(&format!("{sign}\t"), accent);
    words.join(&Words::marked(&runs(text), false, ink));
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
                NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(frame, 6.0, 6.0).fill();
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
        let look = Look::default();
        page(text, look, look.orange()).string().to_string()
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
