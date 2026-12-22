//! Notice a planner that does the same thing over and over.
//!
//! The first turn that repeats the last one is warned; a third copy does not
//! run. A repeat counts only when the screen did not change meanwhile: the
//! same click on a wizard's Next, or the same scroll down a page, makes
//! progress.

use freefall_lines::Command;

use crate::refusal::Refusal;

/// How a finished turn compares with the one before.
#[derive(Debug, PartialEq, Eq)]
pub enum Repeat {
    No,
    /// The same actions, for the first time.
    First(Vec<String>),
    /// Every action of the turn was skipped as a third copy.
    Stuck(Vec<String>),
}

#[derive(Debug, Default)]
pub struct RepeatGuard {
    /// The action lines of this turn and of the last turn that had any.
    turn: Vec<String>,
    last: Vec<String>,
    /// Turns in a row that repeated the one before.
    streak: u32,
    /// How the skipped lines of this turn are shown.
    skipped: Vec<String>,
}

impl RepeatGuard {
    pub fn new_turn(&mut self) {
        self.turn.clear();
        self.skipped.clear();
    }

    /// Record a line that acts. It is refused when this turn is starting a
    /// third copy.
    pub fn refuse(&mut self, cmd: &Command) -> Option<Refusal> {
        if !cmd.acts() {
            return None;
        }
        self.turn.push(cmd.written.clone());
        if self.streak == 0 || !self.last.starts_with(&self.turn) {
            return None;
        }
        // What was typed never leaves the run.
        let shown = cmd.typed().map_or(cmd.written.as_str(), |_| "type [redacted]");
        self.skipped.push(shown.to_owned());
        Some(Refusal::skipped("the same action already ran in the last two turns"))
    }

    /// A line that was going to run did not.
    pub fn forget(&mut self, cmd: &Command) {
        self.turn.pop_if(|line| *line == cmd.written);
    }

    /// What this turn did, line by line.
    pub fn did(&self) -> Option<String> {
        (!self.turn.is_empty()).then(|| self.turn.join("\n"))
    }

    pub fn end_turn(&mut self, screen_changed: bool) -> Repeat {
        if self.turn.is_empty() {
            return Repeat::No; // say or wait neither repeats nor resets
        }
        self.streak = if self.turn == self.last && !screen_changed {
            self.streak + 1
        } else {
            0
        };
        self.last.clone_from(&self.turn);
        if self.skipped.len() == self.turn.len() {
            Repeat::Stuck(self.skipped.clone())
        } else if self.streak == 1 {
            Repeat::First(self.turn.clone())
        } else {
            Repeat::No
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::line;

    /// Play one turn: how many lines were refused, and what it means.
    fn turn(guard: &mut RepeatGuard, lines: &[&str], screen_changed: bool) -> (usize, Repeat) {
        guard.new_turn();
        let refused = lines.iter().filter(|text| guard.refuse(&line(text)).is_some()).count();
        (refused, guard.end_turn(screen_changed))
    }

    const CLICKS: [&str; 2] = ["click 1 1", "press return"];

    #[test]
    fn warns_once_then_is_stuck() {
        let mut guard = RepeatGuard::default();
        assert_eq!(turn(&mut guard, &CLICKS, false), (0, Repeat::No));
        let (skipped, outcome) = turn(&mut guard, &CLICKS, false);
        assert!(skipped == 0 && matches!(outcome, Repeat::First(l) if l == CLICKS));
        let (skipped, outcome) = turn(&mut guard, &CLICKS, false);
        assert!(skipped == 2 && matches!(outcome, Repeat::Stuck(l) if l == CLICKS));
    }

    #[test]
    fn a_changing_screen_is_progress() {
        let mut guard = RepeatGuard::default();
        for _ in 0..5 {
            assert_eq!(turn(&mut guard, &CLICKS, true), (0, Repeat::No));
        }
    }

    #[test]
    fn a_new_step_after_the_same_start_runs() {
        let mut guard = RepeatGuard::default();
        turn(&mut guard, &CLICKS, false);
        turn(&mut guard, &CLICKS, false);
        assert_eq!(turn(&mut guard, &["click 1 1", "click 2 2"], false), (1, Repeat::No));
    }

    #[test]
    fn a_turn_without_actions_neither_repeats_nor_resets() {
        let mut guard = RepeatGuard::default();
        turn(&mut guard, &CLICKS, false);
        turn(&mut guard, &CLICKS, false);
        assert_eq!(turn(&mut guard, &["say \"hm\"", "wait 5"], false), (0, Repeat::No));
        assert!(matches!(turn(&mut guard, &CLICKS, false).1, Repeat::Stuck(_)));
    }

    #[test]
    fn typed_text_stays_out_of_the_reason() {
        let mut guard = RepeatGuard::default();
        let lines = ["type \"my secret\""];
        turn(&mut guard, &lines, false);
        turn(&mut guard, &lines, false);
        assert_eq!(
            turn(&mut guard, &lines, false).1,
            Repeat::Stuck(vec!["type [redacted]".into()])
        );
    }

    #[test]
    fn a_line_that_was_stopped_does_not_count() {
        let mut guard = RepeatGuard::default();
        guard.new_turn();
        guard.refuse(&line("click 1 1"));
        guard.forget(&line("click 1 1"));
        assert_eq!(guard.end_turn(false), Repeat::No);
        assert!(guard.last.is_empty());
    }
}
