//! Cuts a text that is still being written into its lines.

use std::mem::{replace, take};

/// As a line carries it.
const BREAK: &str = "\\n";

/// A command may go on in the next lines, with a text in quotes that has more than one. All of them are one line then.
#[derive(Debug, Default)]
pub struct Cutter {
    /// What came after the last break.
    rest: String,
    /// The command whose text has not ended yet.
    open: Option<String>,
}

impl Cutter {
    /// The lines that end with this piece. `is_command`: in any other line a quote means nothing.
    pub fn feed(&mut self, piece: &str, is_command: impl Fn(&str) -> bool) -> Vec<String> {
        self.rest.push_str(piece);
        let Some(end) = self.rest.rfind('\n') else {
            return vec![];
        };
        let rest = self.rest.split_off(end + 1);
        let whole = replace(&mut self.rest, rest);
        whole.lines().filter_map(|line| self.join(line, &is_command)).collect()
    }

    /// The text ended, and its last line with it. A command that waited for the end of its text is cut off.
    pub fn end(&mut self, is_command: impl Fn(&str) -> bool) -> Option<String> {
        let last = take(&mut self.rest);
        let whole = (!last.is_empty()).then(|| self.join(&last, &is_command)).flatten();
        whole.or_else(|| self.open.take())
    }

    /// What is written of a line that has not ended.
    pub fn unfinished(&self) -> String {
        let open = self.open.as_deref().unwrap_or_default();
        format!("{open}{}", self.rest).trim().to_owned()
    }

    fn join(&mut self, line: &str, is_command: &impl Fn(&str) -> bool) -> Option<String> {
        let Some(text) = self.open.take() else {
            if !leaves_open(line) || !is_command(line) {
                return Some(line.to_owned());
            }
            // The text may begin after the break.
            let has_begun = !ends_in_quote(line);
            self.open = Some(format!("{line}{}", if has_begun { BREAK } else { "" }));
            return None;
        };
        if quotes(line).is_multiple_of(2) || !ends_in_quote(line) {
            self.open = Some(text + line + BREAK);
            return None;
        }
        // And end before it.
        let has_more = line.trim().chars().nth(1).is_some();
        let text = text.strip_suffix(BREAK).filter(|_| !has_more).unwrap_or(&text);
        Some(format!("{text}{line}"))
    }
}

/// A text begins here and does not end here.
fn leaves_open(line: &str) -> bool {
    let begins = |before: char| before.is_whitespace() || matches!(before, '@' | '(');
    let letters = line.char_indices().zip(line.chars().skip(1));
    let mut starts = letters.filter(|((_, before), letter)| begins(*before) && is_quote(*letter));
    let Some(((at, before), _)) = starts.next() else {
        return false;
    };
    let count = quotes(&line[at + before.len_utf8()..]);
    count == 1 || (count % 2 == 1 && !ends_in_quote(line))
}

/// How many there are, without those after a `\`.
fn quotes(line: &str) -> usize {
    let mut letters = line.chars();
    let mut count = 0;
    while let Some(letter) = letters.next() {
        match letter {
            '\\' => drop(letters.next()),
            _ => count += usize::from(is_quote(letter)),
        }
    }
    count
}

fn ends_in_quote(line: &str) -> bool {
    line.trim_end_matches(['`', ' ', '\t']).ends_with(is_quote)
}

/// As a model writes them.
fn is_quote(letter: char) -> bool {
    matches!(letter, '"' | '“' | '”' | '„')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(text: &str) -> Vec<String> {
        let is_command = |line: &str| line.starts_with(char::is_lowercase);
        let mut cutter = Cutter::default();
        let mut lines = cutter.feed(text, is_command);
        lines.extend(cutter.end(is_command));
        lines.retain(|line| !line.is_empty());
        lines
    }

    #[test]
    fn a_text_goes_on_until_its_quote() {
        for (written, lines) in [
            (
                "type \"One\nTwo\"\npress return",
                &["type \"One\\nTwo\"", "press return"][..],
            ),
            ("type \"One\n\nTwo\"", &["type \"One\\n\\nTwo\""]),
            // On lines of its own.
            ("type \"\nOne\nTwo\n\"\ndone", &["type \"One\\nTwo\"", "done"]),
            ("type @\"To\" \"One\nTwo\"", &["type @\"To\" \"One\\nTwo\""]),
            ("type “One\nTwo”", &["type “One\\nTwo”"]),
            (
                "type \"One\nthe \"big\" one\nTwo\"",
                &["type \"One\\nthe \"big\" one\\nTwo\""],
            ),
            (
                "type \"One\nsay \\\"hi\\\" to her\nTwo\"`",
                &["type \"One\\nsay \\\"hi\\\" to her\\nTwo\"`"],
            ),
        ] {
            assert_eq!(cut(written), lines, "{written}");
        }
    }

    #[test]
    fn a_line_that_ends_is_one_line() {
        for line in [
            "type \"One\"",
            "type \"5\" nails\"",
            "type 5\" nails",
            "type \"a \\\" b\"",
            "type it's",
            "click @\"Send\"",
            "press return",
            "He said \"wait",
        ] {
            assert_eq!(cut(&format!("{line}\nafter")), [line, "after"]);
        }
    }

    #[test]
    fn a_text_without_an_end_takes_the_rest_along() {
        assert_eq!(
            cut("type \"One\npress return\ndone"),
            ["type \"One\\npress return\\ndone\\n"]
        );
    }

    #[test]
    fn what_is_not_whole_yet_can_be_read() {
        let mut cutter = Cutter::default();
        assert_eq!(cutter.feed("type \"One\nTw", |_| true), [""; 0]);
        assert_eq!(cutter.unfinished(), "type \"One\\nTw");
        assert_eq!(cutter.feed("o\"\n", |_| true), ["type \"One\\nTwo\""]);
        assert_eq!(cutter.unfinished(), "");
    }
}
