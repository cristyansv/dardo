//! Lines out of a text that is still being written.

use crate::command::Command;
use crate::cutter::Cutter;
use crate::grammar::{Grammar, Rejected};

pub struct Stream<'a> {
    grammar: Grammar<'a>,
    cutter: Cutter,
}

impl<'a> Stream<'a> {
    pub fn new(grammar: Grammar<'a>) -> Stream<'a> {
        Stream {
            grammar,
            cutter: Cutter::default(),
        }
    }

    /// The lines that end with this piece. Prose is left out.
    pub fn feed(&mut self, piece: &str) -> Vec<Result<Command, Rejected>> {
        let read = |line: &str| self.grammar.read(line);
        let lines = self.cutter.feed(piece, |line| read(line).is_some());
        lines.iter().filter_map(|line| read(line)).collect()
    }

    /// The text ended, and its last line with it.
    pub fn end(&mut self) -> Option<Result<Command, Rejected>> {
        let read = |line: &str| self.grammar.read(line);
        let line = self.cutter.end(|line| read(line).is_some())?;
        read(&line)
    }

    pub fn unfinished(&self) -> String {
        self.cutter.unfinished()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(read: impl IntoIterator<Item = Result<Command, Rejected>>) -> Vec<String> {
        let told = |line: Result<Command, Rejected>| line.map_or_else(|no| no.reason, |line| line.to_string());
        read.into_iter().map(told).collect()
    }

    #[test]
    fn a_line_is_read_as_soon_as_it_ends() {
        let mut stream = Stream::new(Grammar::default());
        assert_eq!(told(stream.feed("click 1")), [""; 0]);
        assert_eq!(stream.unfinished(), "click 1");
        assert_eq!(
            told(stream.feed("0 20\nOpen the menu.\npress nokey\nwait")),
            ["click 10 20", "unknown key in 'nokey'"]
        );
        assert_eq!(told(stream.end()), ["wait needs MS"]);
        assert_eq!(told(stream.end()), [""; 0]);
    }

    #[test]
    fn a_text_may_have_more_than_one_line() {
        let mut stream = Stream::new(Grammar::default());
        assert_eq!(told(stream.feed("type \"Dear Ann,\n\nAll set.\n")), [""; 0]);
        assert_eq!(
            told(stream.feed("Best,\nTom\"\npress cmd+return\n")),
            ["type \"Dear Ann,\\n\\nAll set.\\nBest,\\nTom\"", "press cmd+return"]
        );
        // Nothing of it is a command, and nothing runs.
        assert_eq!(told(stream.feed("type \"Dear Ann,\npress return\n")), [""; 0]);
        assert_eq!(told(stream.end()), ["unterminated quoted string"]);
    }

    #[test]
    fn a_block_of_code_is_read_as_its_lines() {
        let mut stream = Stream::new(Grammar::default());
        let block = "```text\nclick 1 2\n```\n```press return```\n";
        assert_eq!(told(stream.feed(block)), ["click 1 2", "press return"]);
    }
}
