//! Here-documents: `<<E`, and the lines up to one that says `E`.

use std::collections::HashMap;

use freefall_text::text::is_space;

use super::grammar::ends_word;

/// One whose lines begin after the line it stands on.
pub(super) struct Document {
    delimiter: Vec<char>,
    /// Quotes in the delimiter: nothing in the lines means anything.
    pub(super) quoted: bool,
    /// `<<-`: the tabs before the delimiter do not count.
    tabs: bool,
}

impl Document {
    /// The one that what follows a `<<` asks for, and how long that is.
    /// `None`: there is no word for its delimiter.
    pub(super) fn asked(text: &[char]) -> (Option<Document>, usize) {
        let tabs = text.first() == Some(&'-');
        let blanks = text.iter().skip(usize::from(tabs));
        let start = usize::from(tabs) + blanks.take_while(|&&c| c == ' ' || c == '\t').count();
        let word: Vec<char> = text[start..]
            .iter()
            .copied()
            .take_while(|&c| !is_space(c) && !ends_word(c))
            .collect();
        let is_quote = |c: &char| matches!(c, '\'' | '"' | '\\');
        let document = Document {
            delimiter: word.iter().copied().filter(|c| !is_quote(c)).collect(),
            quoted: word.iter().any(is_quote),
            tabs,
        };
        let end = start + word.len();
        ((!document.delimiter.is_empty()).then_some(document), end)
    }
}

/// Start and end of every line, by what it says: finding the end of a
/// document takes the same time in a long text.
pub(super) struct Lines<'t> {
    whole: Places<'t>,
    without_tabs: Places<'t>,
}

type Places<'t> = HashMap<&'t [char], Vec<(usize, usize)>>;

impl<'t> Lines<'t> {
    pub(super) fn of(text: &'t [char]) -> Lines<'t> {
        let (mut whole, mut without_tabs) = (Places::new(), Places::new());
        let mut start = 0;
        for line in text.split(|&c| c == '\n') {
            let end = start + line.len();
            let tabs = line.iter().take_while(|&&c| c == '\t').count();
            whole.entry(line).or_default().push((start, end));
            without_tabs.entry(&line[tabs..]).or_default().push((start, end));
            start = end + 1;
        }
        Lines { whole, without_tabs }
    }

    /// The line that ends a document whose lines begin at `from`.
    pub(super) fn last(&self, document: &Document, from: usize) -> Option<(usize, usize)> {
        let lines = if document.tabs { &self.without_tabs } else { &self.whole };
        let places = lines.get(document.delimiter.as_slice())?;
        places.get(places.partition_point(|&(start, _)| start < from)).copied()
    }
}
