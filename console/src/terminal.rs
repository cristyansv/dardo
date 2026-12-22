//! Words with the user, in the terminal the program was started from.

use std::io::{IsTerminal, Write, stderr, stdin, stdout};

pub trait Terminal {
    /// `None`: nobody is there to answer.
    fn ask(&mut self, question: &str) -> Option<String>;
    fn tell(&mut self, words: &str);
}

pub struct Console;

impl Terminal for Console {
    fn ask(&mut self, question: &str) -> Option<String> {
        let input = stdin();
        if !input.is_terminal() {
            return None;
        }
        // Not among the words that another program may be reading.
        let _ = write!(stderr(), "{question} ");
        let mut answer = String::new();
        let read = input.read_line(&mut answer).ok()?;
        (read > 0).then(|| answer.trim().into())
    }

    fn tell(&mut self, words: &str) {
        // Whoever read them may be gone by now.
        let _ = writeln!(stdout(), "{words}");
    }
}
