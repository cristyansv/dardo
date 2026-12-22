//! What the model may draw over the user's screen, and what became of it.

use std::cell::RefCell;
use std::collections::BTreeSet;

use freefall_lines::drawing::{Drawing, Erase, Shape};
use freefall_lines::{Command, Verb};
use freefall_protocol::brain::{DrawBy, DrawEvent, DrawKind};

use crate::refusal::Refusal;

const PER_TURN: usize = 12;
const ANSWERS_PER_TURN: usize = 2;
/// A model that is stuck cannot fill the screen: at most so many in so many
/// seconds.
const MOST_AT_ONCE: usize = 24;
const AT_ONCE_S: f64 = 10.0;
/// Drawings that stay until a line erases them.
const MAX_KEPT: usize = 8;

pub struct Drawings {
    /// The app draws, and the user lets it.
    allowed: bool,
    budget: RefCell<Budget>,
}

impl Drawings {
    pub fn new(allowed: bool) -> Drawings {
        Drawings {
            allowed,
            budget: RefCell::default(),
        }
    }

    pub fn new_turn(&self) {
        let mut budget = self.budget.borrow_mut();
        (budget.drawn, budget.answers) = (0, 0);
    }

    /// Count a line that draws. A refused drawing is not an action: the run
    /// goes on.
    pub fn refuse(&self, cmd: &Command, now: f64) -> Option<Refusal> {
        // What was said goes with it, too, where nothing is drawn.
        if !cmd.draws() || cmd.verb == Verb::Clear && !self.allowed {
            return None;
        }
        let counted = match self.allowed {
            true => self.budget.borrow_mut().count(&cmd.verb, now),
            false => Err("nothing is drawn here; use say, and point to show where".into()),
        };
        let why = format!("not drawn: {}", counted.err()?);
        Some(Refusal {
            advice: Some(format!("{} {why}", cmd.written)),
            why,
            ends_turn: false,
        })
    }

    /// A line that was counted never reached the screen.
    pub fn not_shown(&self, cmd: &Command) {
        if let Verb::Draw(drawing) = &cmd.verb
            && drawing.keep
        {
            self.budget.borrow_mut().is_gone(drawing.id.as_deref());
        }
    }

    pub fn changed(&self, event: &DrawEvent) {
        let mut budget = self.budget.borrow_mut();
        match (event.kind, event.ids.as_deref().unwrap_or_default()) {
            (DrawKind::Cleared, _) => budget.clear(),
            (DrawKind::Dismissed, []) => budget.is_gone(None),
            (DrawKind::Dismissed, ids) => ids.iter().for_each(|id| budget.is_gone(Some(id))),
            (DrawKind::Moved | DrawKind::Paused | DrawKind::Resumed, _) => {}
        }
    }
}

/// How much was drawn, and what of it stays.
#[derive(Default)]
struct Budget {
    /// In this turn.
    drawn: usize,
    answers: usize,
    /// When each of the last ones was drawn.
    times: Vec<f64>,
    kept: BTreeSet<String>,
    kept_without_name: usize,
}

impl Budget {
    /// An error says why the line draws nothing.
    fn count(&mut self, verb: &Verb, now: f64) -> Result<(), String> {
        match verb {
            Verb::Draw(drawing) => return self.draw(drawing, now),
            Verb::Erase(Erase::Named(name)) => drop(self.kept.remove(name)),
            Verb::Clear => self.clear(),
            _ => {}
        }
        Ok(())
    }

    fn draw(&mut self, drawing: &Drawing, now: f64) -> Result<(), String> {
        self.times.retain(|drawn| now - drawn < AT_ONCE_S);
        let is_answer = drawing.shape == Shape::Answer;
        let is_kept = drawing.id.as_ref().is_some_and(|id| self.kept.contains(id));
        if self.drawn >= PER_TURN {
            return Err(format!("at most {PER_TURN} drawings in one turn"));
        }
        if self.times.len() >= MOST_AT_ONCE {
            return Err(format!("at most {MOST_AT_ONCE} drawings in {AT_ONCE_S:.0} s"));
        }
        if is_answer && self.answers >= ANSWERS_PER_TURN {
            return Err(format!("at most {ANSWERS_PER_TURN} answer cards in one turn"));
        }
        if drawing.keep && !is_kept && self.kept.len() + self.kept_without_name >= MAX_KEPT {
            return Err(format!("at most {MAX_KEPT} kept drawings; erase or clear first"));
        }
        match (&drawing.id, drawing.keep) {
            (Some(id), true) => drop(self.kept.insert(id.clone())),
            // Drawn again, and this time it goes by itself.
            (Some(id), false) => drop(self.kept.remove(id)),
            (None, keep) => self.kept_without_name += usize::from(keep),
        }
        self.drawn += 1;
        self.answers += usize::from(is_answer);
        self.times.push(now);
        Ok(())
    }

    /// `None`: one of those without a name.
    fn is_gone(&mut self, id: Option<&str>) {
        match id {
            Some(id) => drop(self.kept.remove(id)),
            None => self.kept_without_name = self.kept_without_name.saturating_sub(1),
        }
    }

    fn clear(&mut self) {
        self.kept.clear();
        self.kept_without_name = 0;
    }
}

/// What the model hears about its drawings.
pub fn drawing_news(event: &DrawEvent) -> String {
    let ids = event
        .ids
        .iter()
        .flatten()
        .map(|id| format!("@{id}"))
        .collect::<Vec<_>>();
    let which = if ids.is_empty() {
        "a drawing".into()
    } else {
        ids.join(", ")
    };
    let by_client = event.by == Some(DrawBy::Client);
    match event.kind {
        DrawKind::Cleared if by_client => "Your drawings were cleared.".into(),
        DrawKind::Cleared => "The user cleared your drawings. Do not draw them again unless asked.".into(),
        DrawKind::Dismissed if by_client => format!("The client removed {which}."),
        DrawKind::Dismissed => format!("The user dismissed {which}. Do not draw it again unless asked."),
        DrawKind::Moved => {
            format!("{which} moved with its window or element: the screen changed, look again before clicking.")
        }
        DrawKind::Paused => {
            "The user paused drawing: draw lines are not shown until they turn it back on. Answer with say.".into()
        }
        DrawKind::Resumed => "Drawing is back on.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::line;

    fn event(kind: DrawKind, ids: &[&str], by: Option<DrawBy>) -> DrawEvent {
        let ids = (!ids.is_empty()).then(|| ids.iter().map(|id| id.to_string()).collect());
        DrawEvent { kind, ids, by }
    }

    /// Draw these in one turn that starts at `now`: why the last one is not
    /// drawn, if it is not.
    fn turn(drawings: &Drawings, now: f64, lines: &[&str]) -> Option<String> {
        drawings.new_turn();
        let refused = lines.iter().map(|text| drawings.refuse(&line(text), now));
        Some(refused.last()??.why)
    }

    #[test]
    fn nothing_is_drawn_when_the_app_or_the_user_does_not_want_it() {
        let off = Drawings::new(false);
        assert_eq!(off.refuse(&line("point 10 10 \"here\""), 0.0), None);
        assert_eq!(off.refuse(&line("clear"), 0.0), None, "what was said goes with it");
        for text in ["circle 10 10 5", "answer \"Because.\"", "erase @one"] {
            let refusal = off.refuse(&line(text), 0.0).unwrap();
            assert!(refusal.why.contains("nothing is drawn here") && !refusal.ends_turn);
            assert_eq!(Drawings::new(true).refuse(&line(text), 0.0), None);
        }
    }

    #[test]
    fn a_turn_draws_only_so_much() {
        let (circle, answer) = ("circle 10 10 5", "answer \"Because.\"");
        let drawings = Drawings::new(true);
        assert_eq!(turn(&drawings, 0.0, &[circle; 12]), None);
        assert_eq!(turn(&drawings, 1.0, &[answer; 2]), None);
        assert_eq!(
            turn(&drawings, 2.0, &[answer; 3]).unwrap(),
            "not drawn: at most 2 answer cards in one turn"
        );
        assert_eq!(
            turn(&drawings, 20.0, &[circle; 13]).unwrap(),
            "not drawn: at most 12 drawings in one turn"
        );
        assert_eq!(turn(&drawings, 21.0, &[circle; 12]), None);
        assert_eq!(
            turn(&drawings, 29.9, &[circle]).unwrap(),
            "not drawn: at most 24 drawings in 10 s"
        );
        assert_eq!(turn(&drawings, 30.0, &[circle]), None);
    }

    #[test]
    fn a_kept_drawing_that_is_gone_frees_its_place() {
        let drawings = Drawings::new(true);
        let draws = |text: &str, now| turn(&drawings, now, &[text]).is_none();
        for n in 0..4 {
            assert!(draws(&format!("circle 10 10 5 @c{n} keep"), 0.0));
            assert!(draws("circle 10 10 5 keep", 0.0));
        }
        let (another, nameless) = ("box 1 1 9 9 @new keep", "box 1 1 9 9 keep");
        let refusal = drawings.refuse(&line(another), 100.0).unwrap();
        assert!(
            refusal
                .advice
                .unwrap()
                .ends_with("at most 8 kept drawings; erase or clear first")
        );
        assert!(draws("circle 20 20 5 @c1 keep", 100.0), "it takes its own place");
        assert!(!draws(nameless, 100.0) && draws("circle 1 1 5", 100.0));
        for (gone, next) in [
            (Some(event(DrawKind::Dismissed, &["c1"], None)), another),
            (Some(event(DrawKind::Dismissed, &[], None)), nameless),
            (None, another),
        ] {
            match gone {
                Some(event) => drawings.changed(&event),
                None => drawings.not_shown(&line(another)),
            }
            assert!(draws(next, 200.0) && !draws("circle 1 1 5 keep", 200.0));
        }
        for frees_one in ["erase @c2", "circle 1 1 5 @c3"] {
            assert!(draws(frees_one, 300.0) && draws("circle 1 1 5 keep", 300.0));
            assert!(!draws("circle 1 1 5 keep", 300.0));
        }
        drawings.changed(&event(DrawKind::Cleared, &[], None));
        assert!((0..8).all(|_| draws(nameless, 400.0)) && !draws(nameless, 400.0));
        assert!(draws("clear", 400.0) && draws(nameless, 400.0));
    }

    #[test]
    fn tells_who_removed_what() {
        for (kind, ids, by, news) in [
            (DrawKind::Cleared, &[][..], None, "The user cleared"),
            (
                DrawKind::Cleared,
                &[],
                Some(DrawBy::Client),
                "Your drawings were cleared",
            ),
            (
                DrawKind::Dismissed,
                &["a", "b"],
                Some(DrawBy::User),
                "The user dismissed @a, @b.",
            ),
            (
                DrawKind::Dismissed,
                &[],
                Some(DrawBy::Client),
                "The client removed a drawing.",
            ),
            (DrawKind::Moved, &["a"], None, "@a moved with its window"),
        ] {
            let told = drawing_news(&event(kind, ids, by));
            assert!(told.starts_with(news), "{told}");
        }
    }
}
