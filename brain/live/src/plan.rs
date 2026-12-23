//! The parts of a longer request, as the model wrote them down. The user sees
//! them as a list, which of them are done, and which they asked for meanwhile.

use freefall_text::text::on_one_line;

/// More is no list that one takes in with a look.
const MOST: usize = 9;
/// Of a part, in characters.
const LONGEST: usize = 80;

/// What the model reads of the parts that are left.
pub fn still_on_it(left: &[String]) -> String {
    let left: Vec<String> = left.iter().map(|step| format!("\"{step}\"")).collect();
    format!("Still on the list: {}.", left.join(", "))
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    pub steps: Vec<Step>,
    /// So many of them, from the first one.
    pub done: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub says: String,
    /// They asked for it while the agent was at something else.
    pub is_added: bool,
}

impl Plan {
    /// These are left to do, with a + before each that was added. What was done
    /// stays on the list, as far as there is room for it.
    pub fn go_on_with(&mut self, steps: &[String]) {
        let before = self.steps.split_off(self.done);
        // It stays so, also when it is written down again without that.
        let was_added = |says: &str| before.iter().any(|step| step.is_added && step.says == says);
        let steps = steps.iter().map(|step| {
            let bare = step.trim_start();
            let says = on_one_line(bare.strip_prefix('+').unwrap_or(bare), LONGEST);
            Step {
                is_added: bare.starts_with('+') || was_added(&says),
                says,
            }
        });
        let steps = steps.filter(|step| !step.says.is_empty()).take(MOST);
        let steps: Vec<Step> = steps.collect();
        let goes = (self.done + steps.len()).saturating_sub(MOST);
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

    /// What is still to do.
    pub fn left(&self) -> &[Step] {
        &self.steps[self.done..]
    }
}

/// `+`: they asked for that one while the agent was at something else.
#[cfg(test)]
pub fn plan(steps: &[&str], done: usize) -> Plan {
    let step = |step: &&str| Step {
        says: step.trim_start_matches('+').into(),
        is_added: step.starts_with('+'),
    };
    Plan {
        steps: steps.iter().map(step).collect(),
        done,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(steps: &[&str]) -> Vec<String> {
        steps.iter().map(|&step| step.into()).collect()
    }

    #[test]
    fn its_parts_are_crossed_off_one_after_another() {
        let mut list = Plan::default();
        assert!(!list.tick() && list.left().is_empty(), "there is none");
        list.go_on_with(&texts(&["Look up the total", "", "Write\nit  to Ana"]));
        assert_eq!(list, plan(&["Look up the total", "Write it to Ana"], 0));
        assert!(list.tick());
        assert_eq!(list.left(), plan(&["Write it to Ana"], 0).steps);
        assert!(list.tick() && !list.tick());
        assert!(list.done == 2 && list.left().is_empty());
    }

    #[test]
    fn what_was_done_stays_when_the_rest_changes() {
        let mut list = plan(&["Find it", "Copy it", "Send it"], 1);
        list.go_on_with(&texts(&["Ask for it"]));
        assert_eq!(list, plan(&["Find it", "Ask for it"], 1));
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
        assert_eq!(list, plan(&[&"é".repeat(LONGEST)], 0));
    }

    #[test]
    fn it_knows_what_they_asked_for_meanwhile() {
        // It wrote to Ana, which was no list.
        let mut list = Plan::default();
        list.go_on_with(&texts(&["Write to Ana", "+Book the court"]));
        assert_eq!(list, plan(&["Write to Ana", "+Book the court"], 0));
        list.tick();
        list.go_on_with(&texts(&["+ Find the invoice", "Open the club", "Book the court", "+"]));
        let all = ["Write to Ana", "+Find the invoice", "Open the club", "+Book the court"];
        assert_eq!(list, plan(&all, 1), "it need not say so again");
    }
}
