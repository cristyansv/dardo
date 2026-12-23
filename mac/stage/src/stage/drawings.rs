//! What the agent's lines, the user and the windows under them do to the
//! drawings.

use std::sync::Arc;
use std::time::{Duration, Instant};

use freefall_protocol::brain::{DrawBy, DrawEvent, DrawKind};
use freefall_system::Point;

use super::Stage;
use crate::board::event;
use crate::bubble::Bubble;
use crate::flight;
use crate::following::{Host, Seen, Watch};
use crate::landing::{Erase, Landing, Look, Placed, Wish};
use crate::life::Life;
use crate::scene::{BREATH, Does, Ring, Scene, Trip};
use crate::shape::{Shape, Tool};
use crate::stress::read;

/// How long it stays after its last stroke, and where it points.
const AFTER_INK: Duration = Duration::from_millis(1500);
const AT_A_POINT: Duration = Duration::from_secs(6);
/// Rings and frames at once.
const RINGS: usize = 24;

impl Stage {
    /// What a line shows. The error is why it does not, in the words that the
    /// brain knows.
    pub fn draw(&mut self, landing: Landing, now: Instant) -> Result<(), &'static str> {
        self.board.forget_gone(now);
        match landing.0? {
            Wish::Draw(placed) => self.place(*placed, now)?,
            Wish::Point { at, marks, home } => {
                self.point(at, now);
                if !self.paused {
                    for mark in marks {
                        self.board.add(mark, home, Host::Nothing, now)?;
                    }
                }
            }
            Wish::Look(look) => self.look(look, now),
            Wish::Erase(Erase::Named(name)) => self.board.erase(&name),
            Wish::Erase(Erase::Area(area)) => self.board.erase_in(area),
            Wish::Clear => {
                self.clear(now);
            }
        }
        self.show_board();
        Ok(())
    }

    /// It goes there and stays, for the user to see where that is.
    pub fn point(&mut self, to: Point, now: Instant) {
        self.go(Some(to), Does::Act, AT_A_POINT, now);
    }

    #[cfg(test)]
    pub(crate) fn trace(&mut self, points: &[Point], since: Instant, lasts: Duration, now: Instant) {
        let points: Arc<[_]> = points.into();
        self.go(Some(points[0]), Does::Ink { points, since, lasts }, AFTER_INK, now);
    }

    fn place(&mut self, placed: Placed, now: Instant) -> Result<(), &'static str> {
        match placed.drawing.shape {
            // They asked for it, and have to know that nobody goes on with it.
            Shape::Failure => self.change(Scene::close_plan),
            _ if self.paused => return Err("draw_paused: the user turned drawing off"),
            _ => {}
        }
        if placed.over_password {
            return Err("draw_secure_field: never drawn over a password field");
        }
        let trip = self.hand(&placed, now);
        let answer = placed.drawing.is_answer().then(|| placed.drawing.words.clone());
        let begins = match &trip {
            Some(Trip {
                does: Does::Ink { since, .. },
                ..
            }) => *since,
            _ => now,
        };
        self.board.add(placed.drawing, placed.home, placed.host, begins)?;
        if trip.is_some() {
            self.change(|scene| scene.trip = trip);
        }
        if let Some(answer) = answer {
            // What is too long for the bubble comes as a card too.
            let (answer, _) = read(answer.trim());
            let is_same = |bubble: &mut Bubble| bubble.is_to_read() && bubble.text.starts_with(&answer);
            self.change(|scene| drop(scene.bubble.take_if(is_same)));
        }
        Ok(())
    }

    /// The companion holds the pen: the ink begins when it is there.
    fn hand(&self, placed: &Placed, now: Instant) -> Option<Trip> {
        let scene = self.scene.borrow();
        let Shape::Ink(Tool::Pen | Tool::Marker, points) = &placed.drawing.shape else {
            return None;
        };
        let start = points.first().filter(|_| scene.choices.companion)?;
        let there = scene.trip.as_ref().and_then(|trip| trip.still_at(now));
        let from = there.unwrap_or_else(|| flight::beside(placed.pointer));
        let flight = flight::lasts(from.distance(*start), scene.choices.speed);
        Some(Trip {
            since: now,
            to: Some(*start),
            does: Does::Ink {
                points: points.as_slice().into(),
                since: now + flight + BREATH,
                lasts: placed.drawing.draws,
            },
            stays: AFTER_INK,
        })
    }

    fn look(&mut self, look: Look, now: Instant) {
        self.rings += 1;
        let ring = Ring {
            number: self.rings,
            is_round: look.is_round,
            area: look.area,
            home: look.home,
            clip: look.clip,
            life: Life::brief(now, look.lasts),
        };
        self.change(|scene| {
            let there = scene.rings.iter().filter(|ring| !ring.life.is_gone(now)).cloned();
            let mut rings: Vec<Ring> = there.chain([ring]).collect();
            rings.drain(..rings.len().saturating_sub(RINGS));
            scene.rings = rings.into();
        });
    }

    /// Everything drawn or said goes, as when the user presses Esc. Returns
    /// what the brain has to hear, as everything here that returns an event
    /// does.
    pub fn clear(&mut self, now: Instant) -> Option<DrawEvent> {
        self.board.forget_gone(now);
        let cleared = self.board.clear();
        self.show_board();
        self.change(|scene| {
            scene.bubble = None;
            scene.moods.forget();
            scene.close_plan();
            scene.rings = Arc::default();
            // One that shows something has nothing to show any more.
            scene.trip.take_if(|trip| !trip.stays.is_zero());
        });
        cleared
    }

    /// The user turned drawing off, or on again.
    pub fn pause(&mut self, paused: bool, now: Instant) -> Option<DrawEvent> {
        if self.paused == paused {
            return None;
        }
        self.paused = paused;
        if paused {
            self.clear(now);
        }
        let kind = if paused { DrawKind::Paused } else { DrawKind::Resumed };
        Some(event(kind, Vec::new(), DrawBy::User))
    }

    /// What the drawings hang on, to look at it again every
    /// [`Watch::EVERY`]. `None`: nothing until the next one is drawn.
    pub fn watch(&mut self, now: Instant) -> Option<Watch> {
        self.board.forget_gone(now);
        self.board.watch()
    }

    pub fn follow(&mut self, seen: Seen, now: Instant) -> Vec<DrawEvent> {
        let events = self.board.follow(seen, now);
        self.show_board();
        events
    }

    pub(super) fn show_board(&self) {
        self.change(|scene| scene.marks = self.board.marks());
    }
}

#[cfg(test)]
mod tests {
    use freefall_protocol::Label;
    use freefall_protocol::brain::InkShape;
    use freefall_system::{Handle, Rect};

    use super::super::tests::{PICTURE, World};
    use super::*;
    use crate::choices::Choices;
    use crate::testing::line;
    use crate::touch::Touch;

    fn by_user(kind: DrawKind, ids: &[&str]) -> Option<DrawEvent> {
        Some(event(kind, ids.iter().map(|id| id.to_string()).collect(), DrawBy::User))
    }

    /// What did not work, after so many milliseconds.
    fn fails(world: &mut World, ms: u64) {
        let landing = Landing::of_failure(&world.desk, "It is gone.", &["Look for it".into()]);
        world.stage.draw(landing, world.at(ms)).unwrap();
    }

    #[test]
    fn what_did_not_work_stays_until_they_close_it_or_ask_for_more() {
        const GONE: &[&str] = &[];
        const FAILED: &[&str] = &["## It is gone.\n- Look for it"];
        let hour = 60 * 60 * 1000;
        let mut world = World::new();
        fails(&mut world, 0);
        assert!(world.stage.watch(world.at(hour)).is_none(), "it hangs on nothing");
        assert_eq!(world.drawn(), FAILED);
        assert!(world.scene().card(world.at(hour)).is_some() && world.stage.is_read(world.at(hour)));
        let closes: [&dyn Fn(&mut World); 4] = [
            &|world| {
                let number = world.scene().marks[0].number;
                let closed = world.stage.touched(&Touch::Dismiss(number), world.at(hour));
                assert_eq!(closed, by_user(DrawKind::Dismissed, &[]));
            },
            &|world| {
                let closed = world.stage.touched(&Touch::Clear, world.at(hour));
                assert_eq!(closed, by_user(DrawKind::Cleared, &[]), "with Esc");
            },
            &|world| world.draw_at("clear", hour).unwrap(),
            &|world| world.stage.user_begins(),
        ];
        for close in closes {
            fails(&mut world, 0);
            assert_eq!(world.drawn(), FAILED);
            close(&mut world);
            assert_eq!(world.drawn(), GONE);
        }
    }

    #[test]
    fn what_did_not_work_takes_the_place_of_the_list() {
        let mut world = World::new();
        world.stage.label(Label::Working, world.start);
        let steps = ["Find it", "Copy it", "Send it"].map(String::from);
        world.stage.plan(&steps, 1, world.at(0));
        assert!(world.scene().list(world.at(100)).is_some());
        fails(&mut world, 100);
        assert!(world.scene().list(world.at(100)).is_none(), "nobody goes on with it");
        assert!(world.scene().card(world.at(100)).is_some());
    }

    #[test]
    fn there_is_one_card_and_what_did_not_work_is_always_told() {
        let mut world = World::new();
        world.draw("answer \"It is there.\"").unwrap();
        fails(&mut world, 100);
        assert_eq!(world.drawn(), ["## It is gone.\n- Look for it"]);
        world.draw_at("answer \"It is there.\"", 200).unwrap();
        assert_eq!(world.drawn(), ["It is there."]);
        world.stage.pause(true, world.at(300));
        assert!(world.draw_at("answer \"It is there.\"", 400).is_err());
        fails(&mut world, 400);
        assert_eq!(world.drawn().len(), 1, "they have asked for it");
    }

    #[test]
    fn lines_draw_and_erase() {
        let mut world = World::new();
        for text in [
            "box 100 100 200 100 \"Save\" @save keep",
            "step 1 300 300 \"First\"",
            "answer \"It is there.\"",
        ] {
            world.draw(text).unwrap();
        }
        assert_eq!(world.drawn(), ["@save", "First", "It is there."]);
        world.draw("erase @save").unwrap();
        world.draw("erase 290 290 20 20").unwrap();
        assert_eq!(world.drawn(), ["It is there."]);
        world.draw("clear").unwrap();
        assert!(world.drawn().is_empty());
    }

    #[test]
    fn clear_takes_what_was_said_too() {
        let tells: [fn(&mut World); 4] = [
            |world| world.stage.say("It is Tuesday.", world.start),
            |world| world.stage.typing("Hi Ana", world.start),
            |world| world.stage.error("No connection", world.start),
            |world| world.draw("answer \"It is Tuesday.\" @a").unwrap(),
        ];
        for tell in tells {
            let mut world = World::new();
            tell(&mut world);
            assert_eq!(world.scene().says(world.start).is_some(), world.drawn().is_empty());
            world.draw("clear").unwrap();
            assert_eq!(world.scene().says(world.start), None);
            assert!(world.drawn().is_empty());
        }
    }

    #[test]
    fn the_same_words_are_not_there_twice() {
        let mut world = World::new();
        let long = "One **more** line of it. ".repeat(8);
        world.stage.say(&long, world.start);
        world.draw(&format!("answer \"{}\"", long.trim())).unwrap();
        assert_eq!((world.drawn().len(), world.scene().bubble), (1, None));
        world.stage.say("Opening it", world.start);
        world.draw("answer \"It is Tuesday.\"").unwrap();
        assert!(world.scene().bubble.is_some(), "that says something else");
    }

    #[test]
    fn a_refused_line_shows_nothing() {
        let mut world = World::new();
        let field = |_: &Handle| vec![Rect::new(240.0, 90.0, 120.0, 24.0)];
        let landing = Landing::find(
            &world.desk,
            &line("box 260 60 200 120"),
            Some(PICTURE),
            None,
            None,
            field,
        );
        let refused = world.stage.draw(landing, world.start);
        assert_eq!(refused, Err("draw_secure_field: never drawn over a password field"));
        let nowhere = Landing::find(&world.desk, &line("box 1 1 5 5"), None, None, None, |_: &Handle| {
            Vec::new()
        });
        assert_eq!(world.stage.draw(nowhere, world.start), Err("no_frame_mapping"));
        for n in 0..8 {
            world.draw(&format!("box 10 10 20 20 @k{n} keep")).unwrap();
        }
        let full = world.draw("box 10 10 20 20 keep");
        assert!(full.unwrap_err().starts_with("draw_limit: "));
        assert_eq!(world.drawn().len(), 8);
    }

    #[test]
    fn paused_drawing_refuses_until_it_is_back_on() {
        let mut world = World::new();
        world.draw("box 10 10 20 20 @a").unwrap();
        assert_eq!(world.stage.pause(true, world.start), by_user(DrawKind::Paused, &[]));
        assert_eq!(world.stage.pause(true, world.start), None, "nothing new");
        assert!(world.drawn().is_empty(), "what there was goes");
        assert_eq!(
            world.draw("box 10 10 20 20"),
            Err("draw_paused: the user turned drawing off")
        );
        world.draw("point 10 10 \"Here\"").unwrap();
        assert!(
            world.drawn().is_empty() && world.scene().trip.is_some(),
            "the companion still points"
        );
        world.draw("erase @a").unwrap();
        assert_eq!(world.stage.pause(false, world.start), by_user(DrawKind::Resumed, &[]));
        world.draw("box 10 10 20 20").unwrap();
    }

    #[test]
    fn the_user_erases_and_the_brain_hears_it() {
        let mut world = World::new();
        for text in [
            "box 10 10 20 20 @a keep",
            "box 10 90 20 20 @b",
            "box 90 10 20 20 @c",
            "answer \"Hi\"",
        ] {
            world.draw(text).unwrap();
        }
        let numbers: Vec<u64> = world.scene().marks.iter().map(|mark| mark.number).collect();
        let now = world.start;
        assert_eq!(
            world.stage.touched(&Touch::Dismiss(numbers[1]), now),
            by_user(DrawKind::Dismissed, &["b"])
        );
        assert_eq!(
            world.stage.touched(&Touch::DismissWindow(numbers[0]), now),
            by_user(DrawKind::Dismissed, &["a", "c"])
        );
        assert_eq!(world.drawn(), ["Hi"]);
        assert_eq!(world.stage.touched(&Touch::Clear, now), by_user(DrawKind::Cleared, &[]));
        assert_eq!(world.stage.clear(now), None, "nothing to erase, nothing to tell");
        assert_eq!(world.stage.touched(&Touch::Stop, now), None);
    }

    #[test]
    fn a_faded_drawing_is_not_erased() {
        let mut world = World::new();
        world.draw("box 10 10 20 20 @a").unwrap();
        assert!(world.stage.watch(world.at(7249)).is_some());
        assert!(
            world.stage.watch(world.at(7250)).is_none(),
            "nobody looks at its window any more"
        );
        assert_eq!(world.stage.clear(world.at(7250)), None);
    }

    #[test]
    fn a_drawing_moves_with_its_window() {
        let mut world = World::new();
        world.draw("box 100 100 200 100 @a").unwrap();
        let before = world.scene().marks[0].drawing.shape.bounds().unwrap();
        world.desk.close_window(9);
        world.desk.open_window(9, 50, Rect::new(130.0, 50.0, 500.0, 250.0));
        let seen = world.stage.watch(world.start).unwrap().look(&world.desk);
        assert_eq!(world.stage.follow(seen, world.start), []);
        let after = world.scene().marks[0].drawing.shape.bounds().unwrap();
        assert!((after.x - before.x - 30.0).abs() < 1e-9 && after.y == before.y);
        world.desk.close_window(9);
        let seen = world.stage.watch(world.start).unwrap().look(&world.desk);
        let gone = event(DrawKind::Dismissed, vec!["a".into()], DrawBy::Client);
        assert_eq!(world.stage.follow(seen, world.start), [gone]);
        assert!(world.drawn().is_empty());
    }

    #[test]
    fn it_points_and_stays_a_while() {
        let mut world = World::new();
        world.draw("point 20 20 \"Search\"").unwrap();
        let trip = world.scene().trip.unwrap();
        assert_eq!(
            (trip.to, trip.stays),
            (Some(Point::new(110.3, 60.3)), Duration::from_secs(6))
        );
        assert_eq!(world.drawn(), ["Search"]);
        world.draw_at("clear", 1000).unwrap();
        assert_eq!(
            (world.scene().trip, world.drawn().len()),
            (None, 0),
            "there is nothing left to point at"
        );
    }

    #[test]
    fn ink_waits_for_the_companion() {
        let mut world = World::new();
        world.desk.point(Point::new(986.0, 40.0));
        world.draw("pen 20 20 700 0").unwrap();
        let Scene { marks, trip, .. } = world.scene();
        let begins = marks[0].life.changes(world.start).unwrap();
        let ms = begins.duration_since(world.start).as_millis();
        assert_eq!(ms, 338, "so long for 900 points, and a moment more");
        let trip = trip.unwrap();
        assert_eq!((trip.to, trip.stays), (Some(Point::new(110.3, 60.3)), AFTER_INK));
        let Does::Ink { points, since, lasts } = trip.does else {
            panic!("it draws nothing")
        };
        assert_eq!((points.len(), since, lasts), (2, begins, Duration::from_millis(500)));
    }

    #[test]
    fn the_next_stroke_begins_where_the_last_one_ended() {
        let mut world = World::new();
        world.desk.point(Point::new(1400.0, 800.0));
        world.draw("pen 20 20 700 0").unwrap();
        world.draw_at("marker 730 20 100 0", 2000).unwrap();
        let trip = world.scene().trip.unwrap();
        let Does::Ink { since, .. } = trip.does else {
            panic!("it draws nothing")
        };
        let waits = since.duration_since(world.at(2000)).as_millis();
        assert_eq!(waits, 210, "the shortest flight, though the pointer is far");
    }

    #[test]
    fn only_the_companion_makes_ink_wait() {
        let mut world = World::new();
        world.draw("stroke 20 20 900 20").unwrap();
        assert_eq!(world.scene().trip, None, "points, not a hand");
        world.stage.choose(Choices {
            companion: false,
            ..Choices::default()
        });
        world.draw("pen 20 20 700 0").unwrap();
        let scene = world.scene();
        assert_eq!(
            (scene.marks[1].life.changes(world.start), scene.trip),
            (Some(world.start), None)
        );
    }

    #[test]
    fn a_look_shows_for_its_time() {
        let mut world = World::new();
        for n in 0..30 {
            let area = Rect::new(f64::from(n), 0.0, 40.0, 40.0);
            let landing = Landing::of_look(&world.desk, InkShape::Circle, area, Duration::ZERO, None);
            world.stage.draw(landing, world.start).unwrap();
        }
        let rings = world.scene().rings;
        assert_eq!((rings.len(), rings[0].area.x), (24, 6.0), "the oldest go");
        world.draw_at("clear", 10).unwrap();
        assert!(world.scene().rings.is_empty());
    }
}
