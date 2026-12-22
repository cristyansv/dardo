//! The parts of a longer request, as the model wrote them down. The user sees
//! them as a list, and which of them are done.

use freefall_text::text::{is_printable_char, prefix, squash};

/// More is no list that one takes in with a look.
const MOST: usize = 9;
/// Of a part, in characters.
const LONGEST: usize = 80;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub steps: Vec<String>,
    /// So many of them, from the first one.
    pub done: usize,
}

impl Plan {
    /// These are left to do. What was done stays on the list, as far as there
    /// is room for it.
    pub fn go_on_with(&mut self, steps: &[String]) {
        let steps = steps.iter().map(|step| part(step)).filter(|step| !step.is_empty());
        let steps: Vec<String> = steps.take(MOST).collect();
        let goes = (self.done + steps.len()).saturating_sub(MOST);
        self.steps.truncate(self.done);
        self.steps.drain(..goes);
        self.done -= goes;
        self.steps.extend(steps);
    }

    /// The next one is done. False: there is none left.
    pub fn tick(&mut self) -> bool {
        let is_left = self.done < self.steps.len();
        self.done += usize::from(is_left);
        is_left
    }

    /// All of them are done. False: they were already.
    pub fn finish(&mut self) -> bool {
        let is_left = self.done < self.steps.len();
        self.done = self.steps.len();
        is_left
    }
}

/// On one line.
fn part(text: &str) -> String {
    let text: String = squash(text).chars().filter(|&c| is_printable_char(c)).collect();
    prefix(&text, LONGEST).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(steps: &[&str], done: usize) -> Plan {
        let steps = steps.iter().map(|&step| step.into()).collect();
        Plan { steps, done }
    }

    fn texts(steps: &[&str]) -> Vec<String> {
        steps.iter().map(|&step| step.into()).collect()
    }

    #[test]
    fn its_parts_are_crossed_off_one_after_another() {
        let mut list = Plan::default();
        assert!(!list.tick() && !list.finish(), "there is none");
        list.go_on_with(&texts(&["Look up the total", "", "Write\nit  to Ana"]));
        assert_eq!(list, plan(&["Look up the total", "Write it to Ana"], 0));
        assert!(list.tick() && list.tick() && !list.tick());
        assert_eq!(list.done, 2);
    }

    #[test]
    fn what_was_done_stays_when_the_rest_changes() {
        let mut list = plan(&["Find it", "Copy it", "Send it"], 1);
        list.go_on_with(&texts(&["Ask for it"]));
        assert_eq!(list, plan(&["Find it", "Ask for it"], 1));
        assert!(list.finish() && !list.finish());
        assert_eq!(list.done, 2);
    }

    #[test]
    fn it_stays_short() {
        let mut list = plan(&["1", "2", "3", "4"], 3);
        let more = texts(&["a", "b", "c", "d", "e", "f", "g"]);
        list.go_on_with(&more);
        assert_eq!(list, plan(&["2", "3", "a", "b", "c", "d", "e", "f", "g"], 2));
        list.go_on_with(&[more.clone(), more].concat());
        assert_eq!((list.steps.len(), list.done), (MOST, 0));
        list.go_on_with(&["é".repeat(LONGEST + 1)]);
        assert_eq!(list.steps, ["é".repeat(LONGEST)]);
    }
}
