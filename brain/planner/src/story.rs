//! What a run did so far, as the next prompt and the user hear it.

use std::cell::{Ref, RefCell};
use std::fmt;

use freefall_lines::quote;

use crate::behind::STAYED_BEHIND;
use crate::journal::without_tabs;
use crate::reaction::Posted;

/// How a line ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum How {
    Ran,
    /// It ran after a window of Freefall itself had stepped aside for it. No
    /// picture showed that one.
    MadeWay,
    /// It opened an app or went to something in one, and that one is not in
    /// front: Background is on.
    StayedBehind,
    /// It ran in a dry run, where nobody is asked. Outside one the user would
    /// have been.
    WouldAsk,
    /// It could not run as things were.
    Skipped(String),
    /// The safety gate or the user said no.
    Denied(String),
    /// The user was asked about it, and said this instead of a yes or a no.
    Answered(String),
    /// It went out and failed, or could not go out.
    Failed(String),
}

impl fmt::Display for How {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            How::Ran => f.write_str("ok"),
            How::MadeWay => f.write_str("ok, a window of Freefall itself was in the way and has stepped aside"),
            How::StayedBehind => f.write_str(STAYED_BEHIND),
            How::WouldAsk => f.write_str("ok, would ask user"),
            How::Skipped(why) => f.write_str(why),
            How::Denied(why) => write!(f, "denied: {why}"),
            How::Answered(words) => write!(
                f,
                "not run: the user was asked about it, and said this instead: {}",
                quote(words)
            ),
            How::Failed(why) => write!(f, "error: {why}"),
        }
    }
}

/// A line that had its turn. It reads `click 10 20 on "Send" (ok)`.
#[derive(Debug, Clone, PartialEq)]
pub struct Ended {
    pub line: String,
    /// What it acted on, by the name the app gives it.
    pub on: Option<String>,
    pub how: How,
    /// When the app did it, if it did.
    pub posted: Option<Posted>,
}

impl Ended {
    pub fn ran(&self) -> bool {
        matches!(self.how, How::Ran | How::MadeWay | How::StayedBehind | How::WouldAsk)
    }

    pub fn denied(&self) -> bool {
        matches!(self.how, How::Denied(_))
    }
}

impl fmt::Display for Ended {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let on = self.on.iter().map(|name| format!(" on {name}")).collect::<String>();
        write!(f, "{}{on} ({})", self.line, self.how)
    }
}

#[derive(Debug, Default)]
pub struct Story {
    lines: RefCell<Vec<Ended>>,
    news: RefCell<Vec<String>>,
    said: RefCell<Vec<String>>,
}

impl Story {
    pub fn ended(&self, line: Ended) {
        self.lines.borrow_mut().push(line);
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

    pub fn lines(&self) -> Ref<'_, Vec<Ended>> {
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
        let last = lines[lines.len().saturating_sub(n)..].iter();
        last.map(|line| without_tabs(&line.to_string()))
            .collect::<Vec<_>>()
            .join("; ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        for (text, on, how) in [
            ("click 1 2", Some("\"Send\""), How::Ran),
            ("press return", None, How::Failed("no".into())),
            ("wait 5", None, How::MadeWay),
        ] {
            story.ended(Ended {
                line: text.into(),
                on: on.map(String::from),
                how,
                posted: None,
            });
        }
        assert_eq!(
            story.recent(2),
            "press return (error: no); wait 5 (ok, a window of Freefall itself was in the way and has stepped aside)"
        );
        assert!(story.recent(9).starts_with("click 1 2 on \"Send\" (ok); "));
        assert_eq!(
            story.lines().iter().map(Ended::ran).collect::<Vec<_>>(),
            [true, false, true]
        );
    }

    /// Who judges a run may be another than who writes its lines.
    #[test]
    fn a_question_about_the_run_leaves_the_names_of_the_tabs_out() {
        let story = Story::default();
        let why = "no_tab: Mail: \"The divorce\"";
        for (line, how) in [("tab \"Ana\"", How::Failed(why.into())), ("wait 5", How::Ran)] {
            story.ended(Ended {
                line: line.into(),
                on: None,
                how,
                posted: None,
            });
        }
        assert_eq!(story.recent(2), "tab \"Ana\" (error: no_tab); wait 5 (ok)");
        assert!(
            story.lines()[0].to_string().contains("The divorce"),
            "Live chooses from them"
        );
    }
}
