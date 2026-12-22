//! Reads whole command lines out of a reply the model is still writing.

use freefall_kernel::{Delta, Frame, ModelError, Platform};
use freefall_lines::elements::ElementTable;
use freefall_lines::{Command, Elements, LineParser, Parsed};

use crate::settings::Settings;
use crate::story::Story;
use crate::stream_guard::{Diverged, StreamGuard};

/// A finished line, and when the model began and ended it.
#[derive(Debug, PartialEq)]
pub struct Written {
    pub cmd: Command,
    pub started: f64,
    pub ended: f64,
}

pub struct Reply<'a> {
    /// Where the model hears what became of its reply.
    story: &'a Story,
    parser: LineParser,
    guard: StreamGuard,
    line_started: Option<f64>,
    lines: usize,
    /// `done` ends the reply: what the model wrote after it never runs.
    done: bool,
    /// A line that made no sense ends it too, because the lines after it
    /// were written as if it had run: `press return` after a refused `type`
    /// submits what the field held before.
    rejected: bool,
    skipped: Vec<String>,
}

impl<'a> Reply<'a> {
    pub fn new(frame: &Frame, table: Option<&ElementTable>, settings: &Settings, story: &'a Story) -> Reply<'a> {
        let parser = LineParser {
            width: Some(frame.width.into()),
            height: Some(frame.height.into()),
            space: settings.space.as_str().into(),
            elements: table.map(Elements::from),
            windows_keys: settings.platform == Platform::Windows,
            buffer: String::new(),
            count: 0,
            in_fence: false,
            prose: vec![],
        };
        Reply {
            story,
            parser,
            guard: StreamGuard::default(),
            line_started: None,
            lines: 0,
            done: false,
            rejected: false,
            skipped: vec![],
        }
    }

    /// The whole reply so far.
    pub fn text(&self) -> &str {
        self.guard.text()
    }

    /// The lines that end with this piece.
    pub fn feed(&mut self, piece: &Delta, now: f64) -> Result<Vec<Written>, Diverged> {
        let text = self.guard.feed(piece).inspect_err(|_| {
            self.story.tell(
                "Your reply started over with different lines after some had already run. Look at the new screenshot \
                 and plan from there.",
            );
        })?;
        if !text.trim().is_empty() {
            self.line_started.get_or_insert(now);
        }
        let parsed = self.parser.feed(&text);
        let written = self.take(parsed, now);
        if text.contains('\n') {
            self.line_started = (!self.parser.buffer.trim().is_empty()).then_some(now);
        }
        Ok(written)
    }

    /// The reply ended. `cut`: at the token limit, so its last line may be
    /// `click 640 3` of a `click 640 300` and must not run.
    pub fn end(&mut self, cut: bool, now: f64) -> Result<Vec<Written>, ModelError> {
        let rest = self.parser.buffer.trim();
        let mut last = vec![];
        if self.guard.missing() > 0 {
            self.story
                .tell("Part of your reply was lost in transit; the lines after it did not run.");
        } else if self.guard.text().trim().is_empty() {
            // Asking again with the same screen would waste a turn.
            return Err(ModelError::other("the planner returned no text"));
        } else if cut && !rest.is_empty() {
            self.story.tell(format!(
                "Your reply was cut off at the token limit, so its last line {:?} did not run. Resend that command, and \
                 keep replies shorter.",
                shown(rest)
            ));
        } else {
            let parsed = self.parser.flush();
            last = self.take(parsed, now);
            if self.lines == 0 && self.skipped.is_empty() {
                self.story
                    .tell("Your last reply had no valid command lines. Reply with commands only.");
            }
        }
        if !self.skipped.is_empty() {
            let shown: Vec<_> = self
                .skipped
                .iter()
                .take(5)
                .map(|raw| format!("{:?}", shown(raw)))
                .collect();
            let more = if self.skipped.len() > 5 { "; ..." } else { "" };
            self.story.tell(format!(
                "The {} line(s) after the rejected line did not run: {}{more}. Look at the new screenshot and plan from \
                 there.",
                self.skipped.len(),
                shown.join("; ")
            ));
        }
        Ok(last)
    }

    fn take(&mut self, parsed: Vec<Parsed>, now: f64) -> Vec<Written> {
        let started = self.line_started.unwrap_or(now);
        let mut written = vec![];
        for parsed in parsed {
            match parsed {
                _ if self.done => {}
                Parsed::Command(cmd) if !self.rejected => {
                    self.lines += 1;
                    self.done = cmd.verb == "done";
                    written.push(Written {
                        cmd,
                        started,
                        ended: now,
                    });
                }
                Parsed::Rejected(line) if !self.rejected => {
                    self.rejected = true;
                    self.story.tell(format!("rejected {:?}: {}", line.raw, line.reason));
                }
                Parsed::Command(Command { raw, .. }) => self.skipped.push(raw),
                Parsed::Rejected(line) => self.skipped.push(line.raw),
            }
        }
        written
    }
}

fn shown(raw: &str) -> String {
    raw.chars().take(80).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{frame_at, settings};

    /// Read pieces that arrive at 1 s, 2 s, ...: the lines and the news.
    fn read(pieces: &[&str], cut: bool) -> (Vec<String>, Vec<String>) {
        let story = Story::default();
        let mut reply = Reply::new(&frame_at(1, 0.0), None, &settings(), &story);
        let mut lines = vec![];
        for (i, piece) in pieces.iter().enumerate() {
            lines.extend(reply.feed(&(*piece).into(), 1.0 + i as f64).unwrap());
        }
        lines.extend(reply.end(cut, 9.0).unwrap());
        (lines.into_iter().map(|w| w.cmd.raw).collect(), story.take_news())
    }

    #[test]
    fn hands_over_each_line_as_soon_as_it_ends() {
        let story = Story::default();
        let mut reply = Reply::new(&frame_at(1, 0.0), None, &settings(), &story);
        assert_eq!(reply.feed(&"cli".into(), 1.0).unwrap(), []);
        let written = reply.feed(&"ck 1 2\nwait".into(), 2.0).unwrap();
        assert_eq!(
            (written[0].cmd.raw.as_str(), written[0].started, written[0].ended),
            ("click 1 2", 1.0, 2.0)
        );
        let written = reply.end(false, 4.0).unwrap();
        assert_eq!(written.len(), 0, "wait needs a number");
        assert_eq!(reply.text(), "click 1 2\nwait");
        assert!(story.take_news()[0].starts_with("rejected \"wait\""));
    }

    #[test]
    fn nothing_after_done_runs() {
        let (lines, news) = read(&["click 1 2\ndone \"ok\"\nclick 9 9\n", "nonsense click"], false);
        assert_eq!(
            (lines.as_slice(), news.len()),
            (&["click 1 2".to_owned(), "done \"ok\"".into()][..], 0)
        );
    }

    #[test]
    fn nothing_after_a_line_that_makes_no_sense_runs() {
        let (lines, news) = read(&["wait 5\nclick 5000 1\npress return\nclick -1 -1\n"], false);
        assert_eq!(lines, ["wait 5"]);
        assert!(news[0].starts_with("rejected \"click 5000 1\""), "{news:?}");
        assert!(
            news[1].contains("The 2 line(s)") && news[1].contains("press return"),
            "{news:?}"
        );
    }

    #[test]
    fn a_line_cut_at_the_token_limit_does_not_run() {
        let (lines, news) = read(&["wait 5\nclick 640 3"], true);
        assert_eq!(lines, ["wait 5"]);
        assert!(news[0].contains("\"click 640 3\" did not run"));
        assert_eq!(read(&["wait 5\n"], true).1, Vec::<String>::new());
    }

    #[test]
    fn says_when_there_was_nothing_to_run() {
        let (lines, news) = read(&["Sure, I will do that."], false);
        assert!(lines.is_empty() && news[0].contains("no valid command lines"));
        let story = Story::default();
        let mut reply = Reply::new(&frame_at(1, 0.0), None, &settings(), &story);
        reply.feed(&" \n".into(), 1.0).unwrap();
        assert!(reply.end(false, 2.0).is_err());
    }
}
