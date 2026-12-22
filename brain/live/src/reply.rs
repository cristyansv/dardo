//! What a reply asks for, line by line while the model writes it.

use freefall_lines::{Cutter, all_said};

use crate::command::Command;
use crate::failure::Failure;

#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    /// Something to do, as it was written, or why that cannot be read.
    Do(String, Result<Command, String>),
    /// The commands finish the request. Then some words for the user, or none.
    Done(String),
    /// The request did not work, and the model goes on with it no longer.
    Failed(Failure),
    /// Nothing that was said was for the model.
    Silent,
    /// It has to see the screen first.
    Look,
    /// Words for the user.
    Said(String),
}

/// Cuts a stream of text into lines.
#[derive(Debug, Default)]
pub struct Lines {
    cutter: Cutter,
}

impl Lines {
    /// The lines this piece completes.
    pub fn feed(&mut self, piece: &str) -> Vec<Line> {
        let lines = self.cutter.feed(piece, is_command);
        lines.iter().filter_map(|line| read(line)).collect()
    }

    /// The last one, when the text ends without a break.
    pub fn end(&mut self) -> Option<Line> {
        read(&self.cutter.end(is_command)?)
    }
}

/// Its texts may have several lines.
fn is_command(line: &str) -> bool {
    Command::read(line).is_some() || after_failed(line).is_some()
}

/// `None` for a line without anything in it, such as the fence of a code
/// block.
fn read(line: &str) -> Option<Line> {
    let line = line.trim();
    let bare = line.trim_matches(['`', '*', ' ']);
    if bare.is_empty() {
        return None;
    }
    if let Some(words) = after(bare, "DONE") {
        return Some(Line::Done(
            words.trim_start_matches([' ', ':', '.', ',', '-']).to_owned(),
        ));
    }
    if let Some(failure) = after_failed(line).and_then(|texts| Failure::read(&all_said(texts))) {
        return Some(Line::Failed(failure));
    }
    if let Some(command) = Command::read(line) {
        return Some(Line::Do(line.to_owned(), command));
    }
    Some(match bare.trim_matches('.').to_ascii_uppercase().as_str() {
        "SILENT" => Line::Silent,
        "LOOK" => Line::Look,
        _ => Line::Said(line.to_owned()),
    })
}

/// The texts of `failed "what did not work" "what was tried"`. Without quotes
/// they are words for the user.
fn after_failed(line: &str) -> Option<&str> {
    let line = line.trim_start_matches(|c: char| !c.is_alphabetic());
    let (word, texts) = line.split_once(char::is_whitespace)?;
    let is_it = word.eq_ignore_ascii_case("failed") && texts.trim_start().starts_with('"');
    is_it.then_some(texts)
}

/// What follows a word that starts the line.
fn after<'a>(line: &'a str, word: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(word)?;
    (!rest.starts_with(|c: char| c.is_alphanumeric() || c == '_')).then(|| rest.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn act(line: &str) -> Line {
        Line::Do(line.into(), Ok(Command::Act(line.into())))
    }

    fn said(words: &str) -> Line {
        Line::Said(words.into())
    }

    fn failed(texts: &[&str]) -> Line {
        let texts: Vec<String> = texts.iter().map(|&text| text.into()).collect();
        Line::Failed(Failure::read(&texts).unwrap())
    }

    fn all(reply: &str) -> Vec<Line> {
        let mut lines = Lines::default();
        let mut all = lines.feed(reply);
        all.extend(lines.end());
        all
    }

    #[test]
    fn a_line_is_known_as_soon_as_it_ends() {
        let mut lines = Lines::default();
        assert_eq!(lines.feed("click 1"), []);
        assert_eq!(
            lines.feed(" 2\nDONE Al"),
            [act("click 1 2")],
            "it runs while the rest is still being written"
        );
        assert_eq!(lines.feed("l set.\n\nNow"), [Line::Done("All set.".into())]);
        assert_eq!(lines.feed("\n"), [said("Now")]);
    }

    #[test]
    fn reads_every_kind_of_line() {
        for (reply, read) in [
            ("SILENT", vec![Line::Silent]),
            ("`silent.`", vec![Line::Silent]),
            ("**LOOK**\n", vec![Line::Look]),
            ("DONE", vec![Line::Done("".into())]),
            ("DONE. All set.", vec![Line::Done("All set.".into())]),
            (
                "It is three.\r\n\r\nIn the afternoon.",
                vec![said("It is three."), said("In the afternoon.")],
            ),
            ("Look at the button", vec![said("Look at the button")]),
            ("DONEGAL is a county", vec![said("DONEGAL is a county")]),
            ("```\npress enter\n```", vec![act("press enter")]),
            (
                "open \"Mail\"\ntasks\nOpen it.",
                vec![
                    act("open \"Mail\""),
                    Line::Do("tasks".into(), Ok(Command::Tasks)),
                    said("Open it."),
                ],
            ),
            ("", vec![]),
            (
                "press escape\nfailed \"I could not.\" \"Open it: gone\" \"Look for it\"",
                vec![
                    act("press escape"),
                    failed(&["I could not.", "Open it: gone", "Look for it"]),
                ],
            ),
            ("`FAILED \"No.\"`", vec![failed(&["No."])]),
            (
                "failed \"I could\nnot.\" \"Open it:\n\"gone\"\"",
                vec![failed(&["I could not.", "Open it: \"gone\""])],
            ),
            ("failed to open it", vec![said("failed to open it")]),
            ("Failed.", vec![said("Failed.")]),
            // Nobody hears the text of a mail.
            (
                "type \"Dear Ann,\n\nBest, Tom\"\nDONE",
                vec![act("type \"Dear Ann,\\n\\nBest, Tom\""), Line::Done("".into())],
            ),
            (
                "type \"Dear Ann,\nIt is done.",
                vec![act("type \"Dear Ann,\\nIt is done.\\n")],
            ),
        ] {
            assert_eq!(all(reply), read, "{reply}");
        }
    }
}
