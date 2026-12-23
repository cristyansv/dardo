//! What was said and done so far, as the model is told it.
//!
//! A model that remembers is told what is new. One that has just started,
//! because the last one was let go, is told all of it.

use std::collections::VecDeque;
use std::mem::take;

use freefall_kernel::model::{Message, Role};

const KEPT: usize = 24;
/// Nothing runs before they have finished, a first step that the model was told
/// of neither.
const CORRECTION: &str = "[Freefall note] The user was still talking: what you were told last was only the start, and \
                          nothing has run for it. This is all of it.";

#[derive(Debug, Default)]
pub struct History {
    messages: VecDeque<Message>,
    /// So many of the last ones are new to the model.
    new: usize,
    /// So many of the last ones stand only if the user had finished talking.
    supposed: Option<usize>,
    /// The model was told something that did not stand.
    misled: bool,
    /// They asked for something, and the model cannot be told now. Nothing is
    /// forgotten until it is.
    pub waits: bool,
}

impl History {
    /// Something for the model to read: words of the user, what came of its
    /// commands, a note.
    pub fn tell(&mut self, news: impl Into<String>) {
        self.add(Role::User, news.into());
        self.new += 1;
    }

    /// What the model answered to all it was told.
    pub fn wrote(&mut self, reply: &str) {
        debug_assert_eq!(self.new, 0, "it answers what it has read");
        self.add(Role::Assistant, reply.trim().to_owned());
    }

    fn add(&mut self, role: Role, text: String) {
        self.messages.push_back(Message::new(role, text));
        self.supposed = self.supposed.map(|n| n + 1);
        if !self.waits {
            let old = self.messages.len().saturating_sub(KEPT);
            self.messages.drain(..old);
        }
    }

    /// What is added from now on stands only if the user had finished talking.
    pub fn suppose(&mut self) {
        self.supposed = Some(0);
    }

    /// They had.
    pub fn settle(&mut self) {
        self.supposed = None;
    }

    /// They had not.
    pub fn take_back(&mut self) {
        let wrong = self.supposed.take().unwrap_or(0);
        self.misled |= wrong > self.new;
        self.new = self.new.saturating_sub(wrong);
        self.messages.truncate(self.messages.len().saturating_sub(wrong));
    }

    /// What to tell the model now. `all`: it remembers nothing.
    pub fn next_message(&mut self, all: bool) -> String {
        let new = take(&mut self.new);
        self.waits = false;
        if all {
            self.misled = false;
            return self.whole();
        }
        // It comes with the words that set it right.
        let misled = new > 0 && take(&mut self.misled);
        let new = self.messages.iter().rev().take(new).rev().map(|m| m.content.as_str());
        misled
            .then_some(CORRECTION)
            .into_iter()
            .chain(new)
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    fn whole(&self) -> String {
        if self.messages.len() < 2 {
            return self.messages.iter().map(|m| m.content.as_str()).collect();
        }
        let messages = self
            .messages
            .iter()
            .map(|m| format!("\n\n[{}]\n{}", m.role.as_str(), m.content));
        format!("Earlier in this conversation:{}", messages.collect::<String>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_that_remembers_hears_only_what_is_new() {
        let mut history = History::default();
        assert_eq!(history.next_message(true), "");
        history.tell("open Slack");
        assert_eq!(history.next_message(true), "open Slack");
        history.wrote("press tab\n");
        history.tell("it is open");
        history.tell("now close it");
        assert_eq!(history.next_message(false), "it is open\n\nnow close it");
        assert_eq!(history.next_message(false), "");
        assert_eq!(
            history.next_message(true),
            "Earlier in this conversation:\n\n[user]\nopen Slack\n\n[assistant]\npress tab\n\n[user]\nit is \
             open\n\n[user]\nnow close it"
        );
    }

    #[test]
    fn words_that_were_only_the_start_are_taken_back() {
        let mut history = History::default();
        history.tell("hello");
        // The model never heard them: nothing to correct.
        history.suppose();
        history.tell("open");
        history.take_back();
        assert_eq!(history.next_message(false), "hello");
        history.wrote("Hi");
        // It heard them, and answered.
        history.suppose();
        history.tell("open the");
        assert_eq!(history.next_message(false), "open the");
        history.wrote("LOOK");
        history.take_back();
        assert_eq!(history.next_message(false), "", "they still talk");
        history.suppose();
        history.tell("open the mail");
        history.settle();
        history.take_back();
        assert_eq!(history.next_message(false), format!("{CORRECTION}\n\nopen the mail"));
        assert_eq!(history.next_message(false), "", "it is told once");
        // One that starts now hears it as it was.
        assert!(
            history
                .next_message(true)
                .ends_with("[assistant]\nHi\n\n[user]\nopen the mail")
        );
    }

    #[test]
    fn keeps_the_last_messages() {
        let mut history = History::default();
        for i in 0..KEPT + 5 {
            history.tell(format!("message {i}"));
        }
        assert!(history.next_message(false).starts_with("message 5\n\nmessage 6"));
        assert!(!history.next_message(true).contains("message 4\n"));
    }

    #[test]
    fn forgets_nothing_that_the_model_waits_for() {
        let mut history = History::default();
        history.tell("open the mail");
        history.waits = true;
        for i in 0..5 * KEPT {
            history.tell(format!("message {i}"));
        }
        assert!(history.next_message(false).starts_with("open the mail\n\nmessage 0\n"));
        history.wrote("press tab");
        assert!(!history.next_message(true).contains("open the mail"), "it was told");
    }
}
