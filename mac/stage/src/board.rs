//! The drawings there are, and how many there may be.

use std::sync::Arc;
use std::time::Instant;

use freefall_protocol::NotDone;
use freefall_protocol::brain::{DrawBy, DrawEvent, DrawKind};
use freefall_system::{Display, Rect};

use crate::drawing::Drawing;
use crate::following::Host;
use crate::life::Life;
use crate::shape::Shape;

pub(crate) const ON_SCREEN: usize = 24;
pub(crate) const KEPT: usize = 8;
/// Names in one event: the brain takes no more.
const NAMES: usize = 32;

const ERASE_FIRST: &str = "at most 8 kept drawings; erase some first";

/// A drawing on the screen.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Mark {
    /// Of this one alone, also when another takes its name.
    pub number: u64,
    pub drawing: Drawing,
    /// The display it is on: its words stay inside.
    pub home: Display,
    pub life: Life,
    /// Others may be on the same window.
    pub is_on_window: bool,
}

pub(crate) struct Item {
    pub mark: Arc<Mark>,
    pub host: Host,
    /// When it last moved, until the brain hears of it.
    pub moved: Option<Instant>,
}

#[derive(Default)]
pub(crate) struct Board {
    pub(crate) items: Vec<Item>,
    last: u64,
}

impl Board {
    pub fn marks(&self) -> Arc<[Arc<Mark>]> {
        self.items.iter().map(|item| item.mark.clone()).collect()
    }

    /// Drawn from `since` on, which can be ahead. It takes the place of the
    /// one with its name, and an answer that of the one before.
    pub fn add(&mut self, drawing: Drawing, home: Display, host: Host, since: Instant) -> Result<(), String> {
        let same = |item: &Item| {
            let there = &item.mark.drawing;
            let is_named = drawing.name.is_some() && there.name == drawing.name;
            is_named || drawing.is_answer() && there.is_answer()
        };
        let place = self.items.iter().position(same);
        let is_kept = |item: &Item| item.mark.life.is_kept();
        let others = self.items.iter().filter(|item| is_kept(item) && !same(item)).count();
        if drawing.keep && others >= KEPT {
            return Err(NotDone::DrawLimit.saying(ERASE_FIRST));
        }
        self.items.retain(|item| !same(item));
        self.last += 1;
        let life = match drawing.shape {
            Shape::Answer(_) => Life::to_read(&drawing.words, since),
            Shape::Failure => Life::open(since),
            _ => Life::new(since, drawing.draws, drawing.keep),
        };
        let item = Item {
            mark: Arc::new(Mark {
                number: self.last,
                life,
                drawing,
                home,
                is_on_window: host.window_id().is_some(),
            }),
            host,
            moved: None,
        };
        match place {
            Some(place) => self.items.insert(place, item),
            None => {
                if self.items.len() >= ON_SCREEN
                    && let Some(oldest) = self.items.iter().position(|item| !is_kept(item))
                {
                    self.items.remove(oldest);
                }
                self.items.push(item);
            }
        }
        Ok(())
    }

    pub fn erase(&mut self, name: &str) {
        self.take(|item| item.mark.drawing.name.as_deref() == Some(name));
    }

    pub fn erase_in(&mut self, area: Rect) {
        self.take(|item| {
            let bounds = item.mark.drawing.shape.bounds();
            bounds.is_some_and(|bounds| bounds.grown(2.0).common(area).is_some())
        });
    }

    /// By the user. `None`: it was gone already.
    pub fn dismiss(&mut self, number: u64) -> Option<DrawEvent> {
        let names = self.take(|item| item.mark.number == number)?;
        Some(event(DrawKind::Dismissed, names, DrawBy::User))
    }

    /// The ones on the same window as that one.
    pub fn dismiss_window_of(&mut self, number: u64) -> Option<DrawEvent> {
        let asked = self.items.iter().find(|item| item.mark.number == number)?;
        let Some(window) = asked.host.window_id() else {
            return self.dismiss(number);
        };
        let names = self.take(|item| item.host.window_id() == Some(window))?;
        Some(event(DrawKind::Dismissed, names, DrawBy::User))
    }

    /// `None`: there was none.
    pub fn clear(&mut self) -> Option<DrawEvent> {
        Some(event(DrawKind::Cleared, self.take(|_| true)?, DrawBy::User))
    }

    /// Nobody reads them any more.
    pub fn drop_answers(&mut self) {
        self.items.retain(|item| !item.mark.drawing.is_answer());
    }

    /// The pointer is on the answer with that number, or on none.
    pub fn point(&mut self, on: Option<u64>, now: Instant) {
        for item in self.items.iter_mut().filter(|item| item.mark.drawing.is_answer()) {
            let mut life = item.mark.life;
            life.point(on == Some(item.mark.number), now);
            if life != item.mark.life {
                Arc::make_mut(&mut item.mark).life = life;
            }
        }
    }

    pub fn forget_gone(&mut self, now: Instant) {
        self.items.retain(|item| !item.mark.life.is_gone(now));
    }

    /// Takes them out, and returns their names if there was any.
    pub(crate) fn take(&mut self, goes: impl Fn(&Item) -> bool) -> Option<Vec<String>> {
        let gone: Vec<Item> = self.items.extract_if(.., |item| goes(item)).collect();
        let names = gone.iter().filter_map(|item| item.mark.drawing.name.clone());
        (!gone.is_empty()).then(|| names.collect())
    }
}

/// `ids` are the names of the drawings that have one.
pub(crate) fn event(kind: DrawKind, mut ids: Vec<String>, by: DrawBy) -> DrawEvent {
    ids.truncate(NAMES);
    DrawEvent {
        kind,
        ids: (!ids.is_empty()).then_some(ids),
        by: Some(by),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use freefall_system::Point;

    use super::*;

    const HOME: Display = Display {
        id: 1,
        area: Rect::new(0.0, 0.0, 1440.0, 900.0),
        scale: 2.0,
    };

    fn a_box(name: &str) -> Drawing {
        Drawing {
            name: Some(name.to_owned()),
            ..Drawing::plain(Shape::Box(Rect::new(10.0, 10.0, 20.0, 20.0)), "")
        }
    }

    fn kept(name: &str) -> Drawing {
        Drawing {
            keep: true,
            ..a_box(name)
        }
    }

    fn answer(name: &str) -> Drawing {
        Drawing {
            name: Some(name.to_owned()),
            ..Drawing::plain(Shape::Answer(None), "Yes.")
        }
    }

    fn on(id: u32) -> Host {
        let area = Rect::new(0.0, 0.0, 500.0, 500.0);
        Host::Window { id, area }
    }

    fn add(board: &mut Board, drawing: Drawing) -> Result<(), String> {
        board.add(drawing, HOME, Host::default(), Instant::now())
    }

    fn seen(board: &Board) -> Vec<String> {
        let names = board.items.iter().filter_map(|item| item.mark.drawing.name.clone());
        names.collect()
    }

    #[test]
    fn too_many_push_out_the_oldest_that_is_not_kept() {
        let mut board = Board::default();
        add(&mut board, kept("k")).unwrap();
        for n in 1..=ON_SCREEN {
            add(&mut board, a_box(&n.to_string())).unwrap();
        }
        assert_eq!(board.items.len(), ON_SCREEN);
        assert_eq!(seen(&board)[..3], ["k", "2", "3"]);
    }

    #[test]
    fn only_so_many_are_kept() {
        let mut board = Board::default();
        for n in 0..KEPT {
            add(&mut board, kept(&n.to_string())).unwrap();
        }
        let full = Err(format!("draw_limit: {ERASE_FIRST}"));
        assert_eq!(add(&mut board, kept("more")), full);
        add(&mut board, answer("yes")).unwrap();
        add(&mut board, a_box("short")).unwrap();
        assert_eq!(add(&mut board, kept("short")), full, "nor by drawing one again");
        add(&mut board, kept("0")).unwrap();
        board.erase("0");
        add(&mut board, kept("more")).unwrap();
    }

    #[test]
    fn one_with_the_same_name_takes_its_place() {
        let mut board = Board::default();
        add(&mut board, a_box("a")).unwrap();
        add(&mut board, a_box("b")).unwrap();
        let before = board.marks();
        let moved = Drawing {
            shape: Shape::Box(Rect::new(50.0, 50.0, 5.0, 5.0)),
            ..a_box("a")
        };
        add(&mut board, moved.clone()).unwrap();
        assert_eq!(seen(&board), ["a", "b"]);
        let after = board.marks();
        assert_eq!(after[0].drawing, moved);
        assert_ne!(after[0].number, before[0].number, "it is drawn anew");
        assert_eq!(after[1], before[1]);
    }

    #[test]
    fn there_is_one_answer_at_a_time() {
        let mut board = Board::default();
        for drawing in [answer("a"), a_box("b"), answer("c")] {
            add(&mut board, drawing).unwrap();
        }
        assert_eq!(seen(&board), ["c", "b"], "in the place of the one before");
        add(&mut board, answer("b")).unwrap();
        assert_eq!(seen(&board), ["b"], "and of the box with its name");
        add(&mut board, a_box("d")).unwrap();
        board.drop_answers();
        assert_eq!(seen(&board), ["d"]);
    }

    #[test]
    fn an_answer_goes_when_it_was_read_and_waits_for_the_pointer() {
        let mut board = Board::default();
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        board.add(answer("a"), HOME, Host::default(), start).unwrap();
        let number = board.marks()[0].number;
        // 3 seconds for "Yes.", its 4 letters, and it fades.
        board.forget_gone(at(4039));
        board.point(Some(number + 1), at(4039));
        assert_eq!(seen(&board), ["a"]);
        board.point(Some(number), at(4039));
        board.forget_gone(at(60_000));
        assert_eq!(seen(&board), ["a"], "somebody reads it");
        board.point(None, at(60_000));
        board.forget_gone(at(63_799));
        assert_eq!(seen(&board), ["a"]);
        board.forget_gone(at(63_800));
        assert!(board.items.is_empty());
    }

    #[test]
    fn the_eraser_takes_what_it_touches() {
        let mut board = Board::default();
        add(&mut board, a_box("box")).unwrap();
        let at = |x: f64, y: f64| Point::new(x, y);
        for (name, shape) in [
            ("line", Shape::Line(at(100.0, 100.0), at(100.0, 200.0))),
            ("label", Shape::Label(at(300.0, 300.0))),
            ("answer", Shape::Answer(None)),
        ] {
            let name = Some(name.to_owned());
            let drawing = Drawing {
                name,
                ..Drawing::plain(shape, "x")
            };
            add(&mut board, drawing).unwrap();
        }
        board.erase_in(Rect::new(500.0, 500.0, 50.0, 50.0));
        assert_eq!(seen(&board), ["box", "line", "label", "answer"]);
        board.erase_in(Rect::new(31.0, 0.0, 10.0, 100.0));
        assert_eq!(seen(&board), ["line", "label", "answer"], "nearly touching is enough");
        board.erase_in(Rect::new(90.0, 150.0, 20.0, 5.0));
        assert_eq!(seen(&board), ["label", "answer"], "a line has no width of its own");
        board.erase_in(Rect::new(290.0, 290.0, 5.0, 5.0));
        assert_eq!(seen(&board), ["answer"]);
        board.erase("nobody");
        board.erase("answer");
        assert!(board.items.is_empty());
    }

    #[test]
    fn the_brain_hears_what_the_user_erases() {
        let by_user = |kind, ids: &[&str]| {
            let ids = ids.iter().map(|id| id.to_string()).collect();
            Some(event(kind, ids, DrawBy::User))
        };
        let mut board = Board::default();
        let now = Instant::now();
        for (name, window) in [("a", 7), ("b", 8), ("c", 7), ("d", 9)] {
            board.add(a_box(name), HOME, on(window), now).unwrap();
        }
        let unnamed = Drawing {
            name: None,
            ..a_box("")
        };
        add(&mut board, unnamed.clone()).unwrap();
        let numbers: Vec<u64> = board.marks().iter().map(|mark| mark.number).collect();
        assert_eq!(board.dismiss(numbers[1]), by_user(DrawKind::Dismissed, &["b"]));
        assert_eq!(board.dismiss(numbers[1]), None, "gone already");
        assert_eq!(
            board.dismiss_window_of(numbers[0]),
            by_user(DrawKind::Dismissed, &["a", "c"])
        );
        assert_eq!(
            board.dismiss_window_of(numbers[4]),
            by_user(DrawKind::Dismissed, &[]),
            "on none: itself"
        );
        assert_eq!(board.clear(), by_user(DrawKind::Cleared, &["d"]));
        assert_eq!(board.clear(), None, "nothing to tell");
        assert_eq!(
            serde_json::to_value(by_user(DrawKind::Cleared, &[])).unwrap(),
            serde_json::json!({"kind": "cleared", "by": "user"})
        );
    }

    #[test]
    fn faded_ones_are_forgotten() {
        let mut board = Board::default();
        let start = Instant::now();
        for drawing in [kept("a"), a_box("b")] {
            board.add(drawing, HOME, Host::default(), start).unwrap();
        }
        board.forget_gone(start + Duration::from_millis(7249));
        assert_eq!(board.items.len(), 2);
        board.forget_gone(start + Duration::from_millis(7250));
        assert_eq!(seen(&board), ["a"]);
    }
}
