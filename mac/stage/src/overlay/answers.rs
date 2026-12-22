//! The answers, each in a window of its own: its words can be selected, and it
//! takes the keyboard only for that.

use std::rc::Rc;
use std::time::Instant;

use freefall_system::{Display, Rect};

use super::card::Card;
use super::panel::{Level, Setting, Window};
use crate::board::Mark;
use crate::geometry::display_of;
use crate::life::earliest;
use crate::mood::Mood;
use crate::scene::Scene;
use crate::shape::Shape;
use crate::taken::Taken;
use crate::touch::Touch;

/// It goes elsewhere when it hides that much: any words, or half of a shape.
const TOO_MUCH: f64 = 0.5;

#[derive(Default)]
pub(super) struct Answers(Vec<Answer>);

struct Answer {
    number: u64,
    card: Card,
    window: Window,
    /// What it is about and its display, when it got its place.
    placed: Option<(Option<Rect>, Rect)>,
}

impl Answers {
    /// `taken`: what they leave free on each display. Returns when they look
    /// different the next time by themselves.
    pub fn show(
        &mut self,
        scene: &Scene,
        setting: &Setting,
        touch: &Rc<dyn Fn(Touch)>,
        taken: impl Fn(Display) -> Taken,
        now: Instant,
    ) -> Option<Instant> {
        let is_at_work = scene.moods.at(now).mood == Mood::Working;
        let mut before = std::mem::take(&mut self.0);
        let mut next = None;
        for mark in scene.marks.iter().filter(|mark| !mark.life.is_gone(now)) {
            let (Shape::Answer(about), Some(home)) = (&mark.drawing.shape, home(mark, &setting.displays)) else {
                continue;
            };
            let mut answer = match before.iter().position(|answer| answer.number == mark.number) {
                Some(place) => before.swap_remove(place),
                None => Answer::new(setting, home, mark, touch),
            };
            let life = mark.life.seen_with(setting.look);
            next = earliest([next, life.changes(now)]);
            answer.window.fade(life.opacity(now));
            let mut taken = taken(home);
            taken.words.extend(self.areas().map(|(_, area)| area));
            answer.place(*about, home.area, &taken);
            answer.window.let_see(scene.choices.drawings_seen);
            answer.window.show();
            if is_at_work {
                // The agent is about to type into an app.
                answer.window.give_back_keyboard();
            }
            self.0.push(answer);
        }
        next
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn windows(&self) -> impl Iterator<Item = &Window> + Clone {
        self.0.iter().map(|answer| &answer.window)
    }

    /// Where each of them is.
    pub fn areas(&self) -> impl Iterator<Item = (u64, Rect)> {
        self.0.iter().map(|answer| (answer.number, answer.window.area()))
    }
}

/// An answer is there until the user closes it, also when its display is not:
/// then it is on the nearest one.
fn home(mark: &Mark, displays: &[Display]) -> Option<Display> {
    let same = displays.iter().find(|display| display.id == mark.home.id);
    same.copied().or_else(|| display_of(mark.home.area.center(), displays))
}

impl Answer {
    fn new(setting: &Setting, home: Display, mark: &Mark, touch: &Rc<dyn Fn(Touch)>) -> Answer {
        let number = mark.number;
        let card = Card::new(
            setting.marker,
            setting.canvas(home),
            number,
            &mark.drawing,
            touch.clone(),
        );
        if setting.look.is_glass() {
            card.blur(setting.marker);
        }
        let touch = touch.clone();
        let escape = Box::new(move || touch(Touch::Dismiss(number)));
        let area = card.place(None, home.area, &Taken::default());
        let window = Window::new(setting, Level::Answer, &card.view, area, Some(escape));
        Answer {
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
