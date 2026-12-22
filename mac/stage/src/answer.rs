//! A written answer: the small part of Markdown that its card shows.

use std::ops::Range;

use freefall_lines::MAX_TYPED;
use objc2::AnyThread;
use objc2::rc::{Retained, autoreleasepool};
use objc2_foundation::{
    NSAttributedString, NSAttributedStringMarkdownInterpretedSyntax, NSAttributedStringMarkdownParsingOptions,
    NSInlinePresentationIntent, NSInlinePresentationIntentAttributeName, NSNumber, NSRange, NSString,
};

use crate::stress::{picked, weigh};

/// A piece of it, one under the other. Their words can have [`runs`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Block {
    Heading(String),
    Paragraph(String),
    Bullet(String),
    Numbered(u32, String),
    /// As it is, line breaks too.
    Code(String),
    Rule,
}

/// Words that look the same.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
}

pub(crate) fn blocks(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut lines = text.lines();
    let mut paragraph: Vec<&str> = Vec::new();
    while let Some(raw) = lines.next() {
        let line = raw.trim();
        let block = if line.starts_with("```") {
            let code: Vec<&str> = lines
                .by_ref()
                .take_while(|line| !line.trim().starts_with("```"))
                .collect();
            Some(Block::Code(code.join("\n")))
        } else {
            block(line)
        };
        if block.is_none() && !line.is_empty() {
            paragraph.push(line);
            continue;
        }
        end(&mut paragraph, &mut blocks);
        blocks.extend(block);
    }
    end(&mut paragraph, &mut blocks);
    blocks
}

fn end(paragraph: &mut Vec<&str>, blocks: &mut Vec<Block>) {
    if !paragraph.is_empty() {
        blocks.push(Block::Paragraph(paragraph.join(" ")));
        paragraph.clear();
    }
}

/// `None`: the line is part of a paragraph.
fn block(line: &str) -> Option<Block> {
    if matches!(line, "---" | "***") {
        return Some(Block::Rule);
    }
    let (sign, words) = line.split_once(char::is_whitespace)?;
    let words = words.trim_start().to_owned();
    let number = sign.strip_suffix(['.', ')']).filter(|number| number.len() <= 3);
    match sign {
        "#" | "##" | "###" => Some(Block::Heading(words)),
        "-" | "*" | "•" => Some(Block::Bullet(words)),
        _ => Some(Block::Numbered(number?.parse().ok()?, words)),
    }
}

/// Its words as one writes them without Markdown: to copy, to type and to read
/// aloud. Its lists keep their signs.
pub fn plain(text: &str) -> String {
    let mut is_code = false;
    let written = |line: &str| {
        let is_edge = line.trim().starts_with("```");
        is_code ^= is_edge;
        if is_edge || is_code {
            return (!is_edge).then(|| line.to_owned());
        }
        let words = match block(line.trim()) {
            Some(Block::Heading(words)) => words,
            _ => line.to_owned(),
        };
        Some(runs(&words).into_iter().map(|run| run.text).collect())
    };
    let lines = || text.trim().lines().filter_map(written).collect::<Vec<String>>();
    // Where the app thinks nobody else throws away what the system leaves.
    autoreleasepool(|_| lines().join("\n"))
}

/// The model wrote it, so a link is only its words: nothing on the card opens
/// a page. And of what is bold there, that stays which stands out.
pub(crate) fn runs(text: &str) -> Vec<Run> {
    let runs = marked(text);
    let words: Vec<char> = runs.iter().flat_map(|run| run.text.chars()).collect();
    let mut bold: Vec<Range<usize>> = Vec::new();
    let mut at = 0;
    for run in &runs {
        let from = at;
        at += run.text.chars().count();
        match bold.last_mut() {
            _ if !run.bold => {}
            Some(last) if last.end == from => last.end = at,
            _ => bold.push(from..at),
        }
    }
    weigh(&runs, 0, &picked(&words, bold))
}

fn marked(text: &str) -> Vec<Run> {
    let Some(read) = read_marks(text) else {
        return vec![Run {
            text: text.to_owned(),
            ..Run::default()
        }];
    };
    let words = read.string();
    let mut runs: Vec<Run> = Vec::new();
    let mut at = 0;
    while at < words.length() {
        let mut same = NSRange::new(0, 0);
        // SAFETY: the place is inside of the text, and `same` outlives the
        // call. The attribute is a constant of Foundation.
        let marks =
            unsafe { read.attribute_atIndex_effectiveRange(NSInlinePresentationIntentAttributeName, at, &mut same) };
        let marks = marks.and_then(|marks| marks.downcast::<NSNumber>().ok());
        let marks = NSInlinePresentationIntent(marks.map_or(0, |marks| marks.as_usize()));
        let run = Run {
            text: words.substringWithRange(NSRange::new(at, same.end() - at)).to_string(),
            bold: marks.contains(NSInlinePresentationIntent::StronglyEmphasized),
            italic: marks.contains(NSInlinePresentationIntent::Emphasized),
            code: marks.contains(NSInlinePresentationIntent::Code),
        };
        at = same.end();
        match runs.last_mut() {
            // Only something else of it changed, such as where a link leads.
            Some(last) if (last.bold, last.italic, last.code) == (run.bold, run.italic, run.code) => {
                last.text += &run.text;
            }
            _ => runs.push(run),
        }
    }
    runs
}

fn read_marks(text: &str) -> Option<Retained<NSAttributedString>> {
    let options = NSAttributedStringMarkdownParsingOptions::new();
    options.setInterpretedSyntax(NSAttributedStringMarkdownInterpretedSyntax::InlineOnlyPreservingWhitespace);
    NSAttributedString::initWithMarkdownString_options_baseURL_error(
        NSAttributedString::alloc(),
        &NSString::from_str(text),
        Some(&options),
        None,
    )
    .ok()
}

/// Whether it can go into the field the user is in, as it is.
pub(crate) fn is_one_line(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty() && !text.contains('\n') && text.chars().count() <= MAX_TYPED
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_answer_is_one_paragraph() {
        let text = "The **Search** box is at the top.";
        assert_eq!(blocks(text), [Block::Paragraph(text.into())]);
        assert_eq!(blocks(" \n\n"), []);
    }

    #[test]
    fn a_long_one_keeps_its_structure() {
        let text = "## Export a PDF\r\nOpen the file first.\nIt must be saved.\n\n1. Choose File > Export.\n\
                    2) Pick `PDF`.\n- Quality: Best\n* Pages: All\n• Copies: 1\n```\ncmd+shift+e\n  # not a heading\n\
                    ```\n---\n#hashtag\n1.5 pages";
        let expected = [
            Block::Heading("Export a PDF".into()),
            Block::Paragraph("Open the file first. It must be saved.".into()),
            Block::Numbered(1, "Choose File > Export.".into()),
            Block::Numbered(2, "Pick `PDF`.".into()),
            Block::Bullet("Quality: Best".into()),
            Block::Bullet("Pages: All".into()),
            Block::Bullet("Copies: 1".into()),
            Block::Code("cmd+shift+e\n  # not a heading".into()),
            Block::Rule,
            Block::Paragraph("#hashtag 1.5 pages".into()),
        ];
        assert_eq!(blocks(text), expected);
    }

    #[test]
    fn code_that_nobody_closed_is_still_code() {
        assert_eq!(
            blocks("Run\n```sh\nls"),
            [Block::Paragraph("Run".into()), Block::Code("ls".into())]
        );
    }

    #[test]
    fn words_are_bold_italic_or_code_and_never_a_link() {
        let run = |text: &str| Run {
            text: text.into(),
            ..Run::default()
        };
        let text = "**Open** [the docs](https://evil.example/x) or <https://evil.example/y>, *now* with `cmd+o`";
        let expected = [
            Run {
                bold: true,
                ..run("Open")
            },
            run(" the docs or https://evil.example/y, "),
            Run {
                italic: true,
                ..run("now")
            },
            run(" with "),
            Run {
                code: true,
                ..run("cmd+o")
            },
        ];
        assert_eq!(runs(text), expected);
        let text = "**Open**, then **save**. ***Close* `it`:** now";
        let seen = runs(text).into_iter().map(|run| (run.bold, run.text));
        let expected = [
            (true, "Open"),
            (false, ", then save. "),
            (true, "Close"),
            (true, " "),
            (true, "it"),
            (false, ": now"),
        ];
        assert_eq!(
            seen.collect::<Vec<_>>(),
            expected.map(|(bold, text)| (bold, text.to_owned()))
        );
        assert_eq!(runs("2 * 3 * 4 \u{1f600} <b>"), [run("2 * 3 * 4 \u{1f600} <b>")]);
    }

    #[test]
    fn its_plain_words_are_what_one_would_write() {
        let text = "\n## Your **day**\n- **10:00** The [budget](https://evil.example/x)\n- *Maybe* `cmd+o`\n\n\
                    ```sh\nls **/*.rs\n```\n1. **Ana**, then **Bo**: 2 * 3\n";
        assert_eq!(
            plain(text),
            "Your day\n- 10:00 The budget\n- Maybe cmd+o\n\nls **/*.rs\n1. Ana, then Bo: 2 * 3"
        );
        assert_eq!(plain("Done."), "Done.");
        assert_eq!(plain(" "), "");
    }

    #[test]
    fn only_a_line_can_be_typed() {
        assert!(is_one_line(" Dear Ana, see you on Monday. \n"));
        assert!(!is_one_line("First.\nSecond."));
        assert!(!is_one_line("  "));
        assert!(is_one_line(&"é".repeat(MAX_TYPED)));
        assert!(!is_one_line(&"é".repeat(MAX_TYPED + 1)));
    }
}
