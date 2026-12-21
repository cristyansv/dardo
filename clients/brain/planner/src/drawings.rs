//! What the model may draw on the client's overlay, and what became of it.

use std::cell::RefCell;

use freefall_lines::Command;
use freefall_lines::draw::{DrawBudget, is_plain_ink};
use freefall_protocol::brain::{DrawBy, DrawEvent, DrawKind};

use crate::refusal::Refusal;

pub struct Drawings {
    /// The client draws shapes, cards and ink, not only the plain marks every
    /// client knows.
    any_shape: bool,
    budget: RefCell<DrawBudget>,
}

impl Drawings {
    pub fn new(any_shape: bool) -> Drawings {
        Drawings {
            any_shape,
            budget: RefCell::default(),
        }
    }

    pub fn new_turn(&self) {
        self.budget.borrow_mut().new_turn();
    }

    /// Count a line that draws. A refused drawing is not an action: the run
    /// goes on.
    pub fn refuse(&self, cmd: &Command, now: f64) -> Option<Refusal> {
        if !cmd.draws() {
            return None;
        }
        let why = if self.any_shape || is_plain_ink(cmd) {
            self.budget.borrow_mut().check(&cmd.verb, &cmd.args, now)?
        } else {
            "this client cannot draw that; use say, point, or plain circle, arrow and highlight lines without \
             labels, ids or options"
                .into()
        };
        let why = format!("not drawn: {why}");
        Some(Refusal {
            advice: Some(format!("{} {why}", cmd.as_written())),
            why,
            ends_turn: false,
        })
    }

    /// A line that was counted never reached the screen.
    pub fn not_shown(&self, cmd: &Command) {
        if cmd.draws() {
            self.budget.borrow_mut().release(&cmd.verb, &cmd.args);
        }
    }

    pub fn changed(&self, event: &DrawEvent) {
        match event.kind {
            DrawKind::Cleared => self.budget.borrow_mut().cleared(),
            DrawKind::Dismissed => self
                .budget
                .borrow_mut()
                .dismissed(event.ids.as_deref().unwrap_or_default()),
            DrawKind::Moved | DrawKind::Paused | DrawKind::Resumed => {}
        }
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

    #[test]
    fn a_client_that_cannot_draw_still_gets_plain_marks() {
        let plain = Drawings::new(false);
        assert_eq!(plain.refuse(&line("circle 10 10 5"), 0.0), None);
        assert_eq!(plain.refuse(&line("click 10 10"), 0.0), None);
        let refusal = plain.refuse(&line("circle 10 10 5 \"here\""), 0.0).unwrap();
        assert!(refusal.why.contains("cannot draw that") && !refusal.ends_turn);
        assert_eq!(Drawings::new(true).refuse(&line("circle 10 10 5 \"here\""), 0.0), None);
    }

    #[test]
    fn a_kept_drawing_that_is_gone_frees_its_place() {
        let drawings = Drawings::new(true);
        let mut n = 0;
        let mut draw = |drawings: &Drawings| {
            n += 1;
            drawings.new_turn();
            let kept = line(&format!("circle 10 10 5 @c{n} keep"));
            (drawings.refuse(&kept, f64::from(n) * 100.0), kept)
        };
        let mut last = draw(&drawings);
        while last.0.is_none() {
            last = draw(&drawings);
        }
        assert!(last.0.unwrap().advice.unwrap().contains("kept drawings"));
        drawings.changed(&event(DrawKind::Dismissed, &["c1"], None));
        let (refusal, kept) = draw(&drawings);
        assert_eq!(refusal, None);
        assert!(draw(&drawings).0.is_some());
        drawings.not_shown(&kept);
        assert_eq!(draw(&drawings).0, None);
        drawings.changed(&event(DrawKind::Cleared, &[], None));
        assert_eq!(draw(&drawings).0, None);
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
