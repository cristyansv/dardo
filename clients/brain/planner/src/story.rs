//! What a run did so far, as the next prompt and the user hear it.

use std::cell::{Ref, RefCell};
use std::fmt::Display;

use freefall_lines::Command;

#[derive(Debug, Default)]
pub struct Story {
    lines: RefCell<Vec<String>>,
    news: RefCell<Vec<String>>,
    said: RefCell<Vec<String>>,
}

impl Story {
    /// A line and how it ended: `click 10 20 (ok)`.
    pub fn ended(&self, cmd: &Command, how: impl Display) {
        self.lines.borrow_mut().push(format!("{} ({how})", cmd.as_written()));
    }

    /// Something the model hears on its next turn.
    pub fn tell(&self, news: impl Into<String>) {
        self.news.borrow_mut().push(news.into());
    }

    /// [`tell`](Self::tell), unless it is already waiting to be told.
    pub fn tell_once(&self, news: String) {
        if !self.news.borrow().contains(&news) {
            self.tell(news);
        }
    }

    pub fn say(&self, words: &str) {
        self.said.borrow_mut().push(words.to_owned());
    }

    pub fn lines(&self) -> Ref<'_, Vec<String>> {
        self.lines.borrow()
    }

    /// What the user was told, in order.
    pub fn said(&self) -> Ref<'_, Vec<String>> {
        self.said.borrow()
    }

    /// The news, once: they are part of the prompt from here on.
    pub fn take_news(&self) -> Vec<String> {
        self.news.take()
    }

    /// The prompt with these news never reached the model.
    pub fn put_back(&self, mut news: Vec<String>) {
        let mut later = self.news.borrow_mut();
        later.retain(|n| !news.contains(n));
        news.append(&mut later);
        *later = news;
    }

    /// The last `n` lines, for a question about the run.
    pub fn recent(&self, n: usize) -> String {
        let lines = self.lines.borrow();
        lines[lines.len().saturating_sub(n)..].join("; ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::line;

    #[test]
    fn news_are_told_once_and_come_back_when_nobody_heard_them() {
        let story = Story::default();
        story.tell("a");
        story.tell_once("a".into());
        let told = story.take_news();
        assert_eq!((told.as_slice(), story.take_news().len()), (&["a".to_owned()][..], 0));
        story.tell("a");
        story.tell("b");
        story.put_back(told);
        assert_eq!(story.take_news(), ["a", "b"]);
    }

    #[test]
    fn recent_lines_say_how_they_ended() {
        let story = Story::default();
        for (text, how) in [("click 1 2", "ok"), ("press return", "error: no"), ("wait 5", "ok")] {
            story.ended(&line(text), how);
        }
        assert_eq!(story.recent(2), "press return (error: no); wait 5 (ok)");
        assert!(story.recent(9).starts_with("click 1 2 (ok); "));
    }
}
