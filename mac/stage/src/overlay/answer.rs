//! The answer, in a window of its own: its words can be selected, and it takes
//! the keyboard only for that.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use freefall_system::{Display, Rect};

use super::card::Card;
use super::panel::{Closes, Level, Setting, Window};
use super::watching::hear_moves;
use crate::board::Mark;
use crate::geometry::display_of;
use crate::life::earliest;
use crate::mood::Mood;
use crate::scene::Scene;
use crate::taken::Taken;
use crate::touch::Touch;
use crate::underline::grown;

/// It goes elsewhere when it hides that much: any words, or half of a shape.
const TOO_MUCH: f64 = 0.5;

#[derive(Default)]
pub(super) struct OnAnswer(Option<Shown>);

struct Shown {
    number: u64,
    card: Card,
    window: Window,
    /// What it is about and its display, when it got its place.
    placed: Option<(Option<Rect>, Rect)>,
}

impl OnAnswer {
    /// `taken`: what it leaves free on each display. Returns when it looks
    /// different the next time by itself.
    pub fn show(
        &mut self,
        scene: &Scene,
        setting: &Setting,
        touch: &Rc<dyn Fn(Touch)>,
        taken: impl Fn(Display) -> Taken,
        now: Instant,
    ) -> Option<Instant> {
        let is_there = |mark: &&Arc<Mark>| mark.drawing.is_answer() && !mark.life.is_gone(now);
        let mark = scene.marks.iter().find(is_there);
        let Some((mark, home)) = mark.and_then(|mark| Some((mark, home(mark, &setting.displays)?))) else {
            self.clear();
            return None;
        };
        let (shown, _before) = match self.0.take() {
            Some(shown) if shown.number == mark.number => (shown, None),
            // That one goes when this one is there.
            before => (Shown::new(setting, home, mark, touch), before),
        };
        let shown = self.0.insert(shown);
        let life = mark.life.seen_with(setting.look);
        shown.window.fade(life.opacity(now));
        let lines = grown(life.arrived(), now);
        shown.card.underline(lines);
        shown.place(mark.drawing.shape.bounds(), home.area, &taken(home));
        shown.window.let_see(scene.choices.drawings_seen);
        shown.window.show();
        if scene.moods.at(now).mood == Mood::Working {
            // The agent is about to type into an app.
            shown.window.give_back_keyboard();
        }
        earliest([life.changes(now), (lines < 1.0).then_some(now)])
    }

    pub fn clear(&mut self) {
        self.0 = None;
    }

    pub fn window(&self) -> Option<&Window> {
        self.0.as_ref().map(|shown| &shown.window)
    }

    /// Its number, and where it is.
    pub fn area(&self) -> Option<(u64, Rect)> {
        self.0.as_ref().map(|shown| (shown.number, shown.window.area()))
    }
}

/// It is there to be read also when its display is not: then it is on the
/// nearest one.
fn home(mark: &Mark, displays: &[Display]) -> Option<Display> {
    let same = displays.iter().find(|display| display.id == mark.home.id);
    same.copied().or_else(|| display_of(mark.home.area.center(), displays))
}

impl Shown {
    fn new(setting: &Setting, home: Display, mark: &Mark, touch: &Rc<dyn Fn(Touch)>) -> Shown {
        let number = mark.number;
        let card = Card::new(
            setting.marker,
            setting.canvas(home),
            number,
            &mark.drawing,
            home.area,
            touch.clone(),
        );
        if setting.look.is_glass() {
            card.blur(setting.marker);
        }
        hear_moves(&card.view);
        let touch = touch.clone();
        let closes = Closes::new(card.cross, move || touch(Touch::Dismiss(number)));
        let area = card.place(None, home.area, &Taken::default());
        let window = Window::new(setting, Level::Answer, &card.view, area, Some(closes));
        Shown {
            number,
            card,
            window,
            placed: None,
        }
    }

    /// Somebody reads it: it stays where it is unless that hides too much.
    fn place(&mut self, about: Option<Rect>, display: Rect, taken: &Taken) {
        let by = Some((about, display));
        let hides = taken.hidden_by(self.window.area());
        if self.placed == by && hides < TOO_MUCH {
            return;
        }
        let best = self.card.place(about, display, taken);
        if self.placed != by || taken.hidden_by(best) < hides {
            self.window.place(best);
        }
        self.placed = by;
    }
}
