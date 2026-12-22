//! Lines out of a text that is still being written.

use crate::command::Command;
use crate::grammar::{Grammar, Rejected};

pub struct Stream<'a> {
    grammar: Grammar<'a>,
    /// What came after the last whole line.
    rest: String,
}

impl<'a> Stream<'a> {
    pub fn new(grammar: Grammar<'a>) -> Stream<'a> {
        Stream {
            grammar,
            rest: String::new(),
        }
    }

    /// The lines that end with this piece. Prose is left out.
    pub fn feed(&mut self, piece: &str) -> Vec<Result<Command, Rejected>> {
        self.rest.push_str(piece);
        let Some(end) = self.rest.rfind('\n') else {
            return vec![];
        };
        let rest = self.rest.split_off(end + 1);
        let whole = std::mem::replace(&mut self.rest, rest);
        whole.split('\n').filter_map(|line| self.grammar.read(line)).collect()
    }

    /// The text ended, and its last line with it.
    pub fn end(&mut self) -> Option<Result<Command, Rejected>> {
        self.grammar.read(&std::mem::take(&mut self.rest))
    }

    pub fn unfinished(&self) -> &str {
        self.rest.trim()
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
    fn a_block_of_code_is_read_as_its_lines() {
        let mut stream = Stream::new(Grammar::default());
        let block = "```text\nclick 1 2\n```\n```press return```\n";
        assert_eq!(told(stream.feed(block)), ["click 1 2", "press return"]);
    }
}
