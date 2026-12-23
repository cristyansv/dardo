//! Where the companion is at each moment: after the pointer as on a spring,
//! or on its way to where the agent points and acts.

use std::f64::consts::TAU;
use std::sync::Arc;
use std::time::{Duration, Instant};

use freefall_system::Point;

use crate::choices::Speed;
use crate::curve::along;
use crate::flight::{self, Flight, Pose};
use crate::life::share;
use crate::mood::{Mood, State};
use crate::scene::{BREATH, Does, Scene, Trip};

/// How stiff the spring is, and how much it swings: 1 is not at all.
const STIFF: f64 = 240.0;
const DAMPED: f64 = 0.78;
/// How far the pointer goes from one that thinks before it comes along: else
/// nobody could press the button on its pill.
const NEAR: f64 = 120.0;
/// A step after standing still, and the longest one: more would throw it.
const FIRST_STEP: f64 = 1.0 / 60.0;
const LONGEST_STEP: f64 = 1.0 / 30.0;
const RIPPLE: Duration = Duration::from_millis(420);
const BURST: Duration = Duration::from_millis(520);
const SHAKES: Duration = Duration::from_millis(400);
/// How fast its light follows a voice that gets louder, or quieter.
const LOUDER: f64 = 0.04;
const QUIETER: f64 = 0.18;

#[derive(Default)]
pub(crate) struct Motion {
    tip: Point,
    speed: (f64, f64),
    voice: f64,
    /// `None`: it stood still.
    last_step: Option<Instant>,
    is_shown: bool,
    /// The last trip it heard of, and that one while it is not over.
    heard: Option<Trip>,
    going: Option<Going>,
    /// Where it has to be for what it says. `None`: by the pointer.
    place: Option<Point>,
    ripple: Option<(Point, Instant)>,
}

/// The companion at a moment.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Body {
    pub pose: Pose,
    /// Where it was a moment ago, the newest place first.
    pub trail: Vec<Point>,
    /// Where it landed, and how far its ripple is, from 0 to 1.
    pub ripple: Option<(Point, f64)>,
    /// How far to the side it is, after an error.
    pub shake: f64,
    /// How far the light that says "done" is, from 0 to 1.
    pub burst: Option<f64>,
    pub voice: f64,
    /// When it is somewhere else next: now while it moves. `None`: it stays
    /// until the scene or the pointer changes.
    pub changes: Option<Instant>,
}

impl Motion {
    /// `still`: the user wants no motion.
    pub fn step(&mut self, scene: &Scene, pointer: Point, still: bool, now: Instant) -> Body {
        let passed = |then: Instant| now.saturating_duration_since(then).as_secs_f64();
        let step = self.last_step.map_or(FIRST_STEP, |then| passed(then).min(LONGEST_STEP));
        let place = scene.place(now);
        let rest = place.unwrap_or_else(|| flight::beside(pointer));
        let is_shown = scene.shows_companion();
        if is_shown && !self.is_shown {
            self.going = None;
            self.rest_at(rest);
        }
        self.is_shown = is_shown;
        // Nobody sees a hidden one move.
        let jumps = still || !is_shown;
        let going = |trip: &Trip| Going::new(trip, self.tip, rest, scene.choices.speed, still, jumps);
        if self.heard != scene.trip {
            self.going = scene.trip.as_ref().map(going);
            self.heard = scene.trip.clone();
            self.speed = (0.0, 0.0);
        } else if std::mem::replace(&mut self.place, place) != place && self.going.is_none() {
            // To where it says that, or back.
            self.going = Some(going(&Trip {
                since: now,
                to: Some(rest),
                does: Does::Wait,
                stays: Duration::ZERO,
            }));
            self.speed = (0.0, 0.0);
        }

        let mut pose = Pose::still(self.tip);
        let mut trail = Vec::new();
        let mut changes = None;
        if let Some(going) = &mut self.going {
            pose = going.pose(now);
            trail = going.flight.trail(now);
            self.tip = pose.tip;
            changes = going.changes(now);
            if now >= going.flight.lands() && std::mem::take(&mut going.ripples) {
                self.ripple = Some((going.flight.to, going.flight.lands()));
            }
            if changes.is_none() {
                self.going = None;
            }
        }
        let State { mood, since, .. } = scene.moods.at(now);
        // Without internet it still hears them, and can be stopped.
        let does = scene.moods.does(now).mood;
        let stands = self.speed == (0.0, 0.0) && self.tip.distance(pointer) < NEAR;
        let waits = does == Mood::Thinking && stands;
        if self.going.is_none() && scene.follows_pointer(mood) && !waits {
            if jumps {
                self.rest_at(rest);
            } else if self.swing(rest, step) {
                changes = Some(now);
            }
            pose = Pose::still(self.tip);
        }

        let ripple = self.ripple.map(|(at, since)| (at, share(since, RIPPLE, now)));
        let ripple = ripple.filter(|(_, share)| *share < 1.0);
        self.ripple = self.ripple.filter(|_| ripple.is_some());
        let while_new = |wanted: Mood, lasts: Duration| {
            let share = (mood == wanted && !jumps).then(|| share(since, lasts, now));
            share.filter(|share| *share < 1.0)
        };
        let shakes = while_new(Mood::Error, SHAKES);
        let burst = while_new(Mood::Done, BURST);
        let heard = if does == Mood::Listening { scene.voice } else { 0.0 };
        self.hear(heard, step);
        if ripple.is_some() || shakes.is_some() || burst.is_some() || self.voice != heard {
            changes = Some(now);
        }
        self.last_step = changes.filter(|next| *next == now);
        Body {
            pose,
            trail,
            ripple,
            // Three times to each side, less each time.
            shake: shakes.map_or(0.0, |share| 6.0 * (3.0 * TAU * share).sin() * (1.0 - share)),
            burst,
            voice: self.voice,
            changes,
        }
    }

    fn rest_at(&mut self, place: Point) {
        self.tip = place;
        self.speed = (0.0, 0.0);
    }

    /// A step on the spring. `false`: it has settled.
    fn swing(&mut self, goal: Point, step: f64) -> bool {
        let damp = 2.0 * STIFF.sqrt() * DAMPED;
        self.speed.0 += (STIFF * (goal.x - self.tip.x) - damp * self.speed.0) * step;
        self.speed.1 += (STIFF * (goal.y - self.tip.y) - damp * self.speed.1) * step;
        self.tip = self.tip.moved(self.speed.0 * step, self.speed.1 * step);
        let moves = self.tip.distance(goal) > 0.1 || self.speed.0.hypot(self.speed.1) > 1.0;
        if !moves {
            self.rest_at(goal);
        }
        moves
    }

    fn hear(&mut self, level: f64, step: f64) {
        let pace = if level > self.voice { LOUDER } else { QUIETER };
        self.voice += (level - self.voice) * (1.0 - (-step / pace).exp());
        if (level - self.voice).abs() < 0.002 {
            self.voice = level;
        }
    }
}

/// A trip that is not over.
struct Going {
    flight: Flight,
    /// The points it draws along, when, and for how long.
    ink: Option<(Arc<[Point]>, Instant, Duration)>,
    until: Instant,
    /// A click is to be seen when it lands.
    ripples: bool,
}

impl Going {
    fn new(trip: &Trip, from: Point, rest: Point, speed: Speed, still: bool, jumps: bool) -> Going {
        let to = trip.to.unwrap_or(rest);
        let flight = |lasts: Duration| Flight::new(from, to, trip.since, if jumps { Duration::ZERO } else { lasts });
        match &trip.does {
            Does::Act | Does::Wait => {
                let flight = flight(flight::lasts(from.distance(to), speed));
                Going {
                    until: flight.lands() + trip.stays,
                    flight,
                    ink: None,
                    ripples: trip.does == Does::Act && !still,
                }
            }
            Does::Ink { points, since, lasts } => {
                // Without motion all of the ink is there already.
                let ink = if jumps {
                    (trip.since, Duration::ZERO)
                } else {
                    (*since, *lasts)
                };
                Going {
                    until: *since + *lasts + trip.stays,
                    flight: flight(since.saturating_duration_since(trip.since).saturating_sub(BREATH)),
                    ink: Some((points.clone(), ink.0, ink.1)),
                    ripples: false,
                }
            }
        }
    }

    fn pose(&self, now: Instant) -> Pose {
        match &self.ink {
            Some((points, since, lasts)) if now >= self.flight.lands() => {
                let place = along(points, share(*since, *lasts, now));
                Pose::still(place.unwrap_or(self.flight.to))
            }
            _ => self.flight.pose(now),
        }
    }

    /// As in [`Body::changes`]. `None`: the trip is over.
    fn changes(&self, now: Instant) -> Option<Instant> {
        let ink = self.ink.as_ref().map(|(_, since, lasts)| *since + *lasts);
        let arrives = ink.unwrap_or_else(|| self.flight.rests());
        match now {
            now if now < arrives => Some(now),
            now if now < self.until => Some(self.until),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use freefall_protocol::Label;

    use super::*;
    use crate::choices::Choices;
    use crate::stage::Stage;

    const POINTER: Point = Point::new(100.0, 100.0);
    const REST: Point = Point::new(124.0, 120.0);
    const TARGET: Point = Point::new(640.0, 300.0);

    struct World {
        stage: Stage,
        scene: tokio::sync::watch::Receiver<Scene>,
        motion: Motion,
        start: Instant,
        pointer: Point,
        still: bool,
    }

    impl World {
        /// It has been beside the pointer for a while.
        fn new() -> World {
            let start = Instant::now();
            let (stage, scene) = Stage::new(Choices::default(), start);
            let mut world = World {
                stage,
                scene,
                motion: Motion::default(),
                start,
                pointer: POINTER,
                still: false,
            };
            world.step(0);
            world
        }

        fn at(&self, ms: u64) -> Instant {
            self.start + Duration::from_millis(ms)
        }

        fn step(&mut self, ms: u64) -> Body {
            let now = self.at(ms);
            self.motion.step(&self.scene.borrow(), self.pointer, self.still, now)
        }

        /// At every frame, as a screen does. Returns the last.
        fn run(&mut self, ms: std::ops::RangeInclusive<u64>) -> Body {
            let end = *ms.end();
            ms.step_by(10).for_each(|ms| drop(self.step(ms)));
            self.step(end)
        }
    }

    #[test]
    fn it_follows_the_pointer_and_settles() {
        let mut world = World::new();
        let body = world.step(0);
        assert_eq!(
            (body.pose, body.changes),
            (Pose::still(REST), None),
            "nothing runs while nothing moves"
        );
        world.pointer = Point::new(300.0, 100.0);
        let body = world.step(100);
        assert!(
            body.changes == Some(world.at(100)) && body.pose.tip.x < 200.0,
            "it lags: {body:?}"
        );
        let furthest = (110..=1000)
            .step_by(10)
            .map(|ms| world.step(ms).pose.tip.x)
            .fold(0.0, f64::max);
        assert!((324.5..345.0).contains(&furthest), "it swings a little: {furthest}");
        let body = world.run(1000..=3000);
        assert_eq!((body.pose.tip, body.changes), (Point::new(324.0, 120.0), None));
    }

    #[test]
    fn it_does_not_jump_after_a_long_rest() {
        let mut world = World::new();
        world.step(0);
        world.pointer = Point::new(300.0, 100.0);
        assert!(world.step(60_000).pose.tip.x < 140.0);
        assert!(world.step(61_000).pose.tip.x < 200.0, "nor when a frame is late");
    }

    #[test]
    fn it_stays_while_the_agent_works() {
        let ways: [fn(&mut World); 3] = [
            |world| world.stage.label(Label::Working, world.start),
            |world| world.stage.ask("Press Send", Duration::from_secs(3), world.start),
            |world| {
                world.stage.choose(Choices {
                    follows_pointer: false,
                    ..Choices::default()
                })
            },
        ];
        for keep in ways {
            let mut world = World::new();
            keep(&mut world);
            world.pointer = Point::new(300.0, 100.0);
            let body = world.run(0..=500);
            assert_eq!((body.pose.tip, body.changes), (REST, None));
        }
    }

    #[test]
    fn while_it_thinks_the_pointer_can_reach_it() {
        let mut world = World::new();
        world.stage.label(Label::Thinking, world.start);
        world.pointer = Point::new(170.0, 170.0);
        let body = world.run(0..=1000);
        assert_eq!((body.pose.tip, body.changes), (REST, None), "to press Stop");
        world.pointer = Point::new(500.0, 100.0);
        let there = Point::new(524.0, 120.0);
        assert_eq!(world.run(1000..=4000).pose.tip, there, "it went elsewhere");
        world.pointer = Point::new(480.0, 100.0);
        assert_eq!(world.run(4000..=5000).pose.tip, there);
        world.stage.microphone(true, world.at(5000));
        assert_eq!(
            world.run(5000..=8000).pose.tip,
            Point::new(504.0, 120.0),
            "it is not in the way of who speaks"
        );
    }

    #[test]
    fn without_internet_it_hears_and_can_be_stopped_as_ever() {
        let mut world = World::new();
        world.stage.offline(Some("No internet"), world.start);
        world.stage.microphone(true, world.start);
        world.stage.level(1.0);
        assert_eq!(world.run(0..=500).voice, 1.0, "they see that it hears them");
        world.stage.microphone(false, world.at(500));
        world.stage.label(Label::Thinking, world.at(500));
        world.pointer = Point::new(170.0, 170.0);
        assert_eq!(world.run(500..=1500).pose.tip, REST, "the pointer can reach the button");
    }

    #[test]
    fn it_flies_and_lands_with_a_ripple() {
        let mut world = World::new();
        world.stage.fly(TARGET, world.at(0));
        let body = world.step(100);
        assert!(!body.trail.is_empty() && body.pose.scale > 1.0 && body.ripple.is_none());
        assert_eq!(body.changes, Some(world.at(100)));
        // 547 points take 238 ms.
        let body = world.step(343);
        assert_eq!(
            body.pose,
            Pose {
                tip: body.pose.tip,
                ..Pose::still(TARGET)
            }
        );
        let (at, share) = body.ripple.unwrap();
        assert!(at == TARGET && (0.24..0.26).contains(&share), "{share}");
        let body = world.run(350..=4000);
        assert_eq!((body.ripple, body.pose.tip), (None, REST), "it goes back by itself");
    }

    #[test]
    fn it_flies_from_where_it_is() {
        let mut world = World::new();
        world.stage.fly(TARGET, world.at(0));
        let half = world.step(100).pose.tip;
        world.stage.fly(REST, world.at(100));
        let body = world.step(100);
        assert!(body.pose.tip.distance(half) < 0.1);
        assert_eq!(world.run(100..=2000).pose.tip, REST);
        assert_eq!(body.ripple, None, "it never landed there");
    }

    #[test]
    fn a_preview_ends_without_a_click() {
        let mut world = World::new();
        world.stage.label(Label::Working, world.start);
        world.stage.preview(TARGET, world.at(0));
        for ms in 0..100 {
            assert_eq!(world.step(ms * 20).ripple, None);
        }
        let body = world.step(2000);
        assert_eq!((body.pose.tip, body.changes), (TARGET, None), "it waits there");
        world.stage.cancel_preview(world.at(2000));
        assert!(world.step(2100).pose.scale > 1.0, "it flies back");
        let body = world.step(4000);
        assert_eq!((body.pose.tip, body.ripple), (REST, None));
    }

    #[test]
    fn it_points_for_a_while_and_comes_back() {
        let mut world = World::new();
        world.stage.point(TARGET, world.at(0));
        assert_eq!(world.step(1300).pose.tip, TARGET);
        let body = world.step(2500);
        let lands = world.at(0) + flight::lasts(REST.distance(TARGET), Speed::Normal);
        assert_eq!(
            (body.pose.tip, body.changes),
            (TARGET, Some(lands + Duration::from_secs(6)))
        );
        assert_eq!(world.run(6700..=9000).pose.tip, REST);
    }

    #[test]
    fn it_is_where_it_says_what_it_waits_for() {
        let mut world = World::new();
        world.stage.hint(Some("Loading, 1%"), Some(TARGET), world.at(0));
        assert!(world.step(0).changes.is_some());
        assert!(world.step(100).pose.scale > 1.0, "it flies there");
        world.pointer = Point::new(300.0, 100.0);
        let body = world.run(110..=600_000);
        assert_eq!((body.pose.tip, body.changes), (TARGET, None), "for as long as it takes");
        assert_eq!(body.ripple, None, "it did nothing there");
        world.stage.hint(Some("Loading, 2%"), Some(TARGET), world.at(600_000));
        assert_eq!(world.step(600_010).pose, Pose::still(TARGET));

        world.stage.say("It is Tuesday.", world.at(601_000));
        world.step(601_000);
        assert!(world.step(601_100).pose.scale > 1.0, "that is said by the pointer");
        assert_eq!(world.run(601_110..=604_000).pose.tip, Point::new(324.0, 120.0));
        world.run(604_000..=609_000);
        assert_eq!(world.step(609_000).pose.tip, TARGET, "and then it goes there again");
        world.stage.hint(None, None, world.at(610_000));
        assert_eq!(world.run(610_000..=613_000).pose.tip, Point::new(324.0, 120.0));
    }

    #[test]
    fn it_goes_there_once_it_has_done_what_it_did() {
        let mut world = World::new();
        world.stage.fly(REST.moved(200.0, 0.0), world.at(0));
        world.step(50);
        world.stage.hint(Some("Loading, 1%"), Some(TARGET), world.at(50));
        let lands = flight::lasts(200.0, Speed::Normal).as_millis() as u64;
        assert_eq!(world.step(lands + 1).pose.tip, REST.moved(200.0, 0.0));
        assert_eq!(world.run(lands + 10..=4000).pose.tip, TARGET);
    }

    #[test]
    fn it_moves_along_its_ink() {
        let mut world = World::new();
        let points = [Point::new(100.0, 100.0), Point::new(300.0, 100.0)];
        world
            .stage
            .trace(&points, world.at(1000), Duration::from_secs(1), world.at(0));
        assert!(world.step(500).pose.scale > 1.0, "it flies to its start");
        assert_eq!(world.step(960).pose.tip, points[0], "and is there a moment before");
        let body = world.step(1500);
        assert!((body.pose.tip.x - 200.0).abs() < 0.1 && body.pose.tip.y == 100.0);
        assert_eq!(world.step(3499).pose.tip, points[1], "it stays where the pen stopped");
        assert_eq!(world.run(3500..=6000).pose.tip, REST);
    }

    #[test]
    fn clearing_lets_it_go() {
        let mut world = World::new();
        world.stage.point(TARGET, world.at(0));
        world.step(1000);
        world.stage.clear(world.at(1000));
        assert_eq!(world.run(1000..=3000).pose.tip, REST);
    }

    #[test]
    fn without_motion_it_is_there_at_once() {
        let mut world = World::new();
        world.still = true;
        world.stage.point(TARGET, world.at(0));
        let body = world.step(0);
        assert_eq!(
            (body.pose, body.trail.len(), body.ripple),
            (Pose::still(TARGET), 0, None)
        );
        assert_eq!(body.changes, Some(world.at(6000)));
        assert_eq!(world.step(6000).pose.tip, REST);
        world.pointer = Point::new(300.0, 100.0);
        let body = world.step(6010);
        assert_eq!((body.pose.tip, body.changes), (Point::new(324.0, 120.0), None));
        let points = [POINTER, TARGET];
        world
            .stage
            .trace(&points, world.at(7000), Duration::from_secs(1), world.at(6100));
        assert_eq!(world.step(6100).pose.tip, TARGET, "its ink is all there too");
    }

    #[test]
    fn a_hidden_one_leaves_only_the_ripple() {
        let mut world = World::new();
        world.stage.choose(Choices {
            companion: false,
            ..Choices::default()
        });
        world.stage.fly(TARGET, world.at(0));
        let body = world.step(150);
        assert_eq!(
            (body.trail.len(), body.ripple.unwrap().0),
            (0, TARGET),
            "a click is seen when it happens"
        );
        assert_eq!(world.step(700).changes, None, "nothing runs for one that is not there");
        world.pointer = Point::new(300.0, 100.0);
        world.stage.ask("Press Send", Duration::from_secs(3), world.at(800));
        assert_eq!(
            world.step(800).pose.tip,
            Point::new(324.0, 120.0),
            "it comes out beside the pointer to ask"
        );
    }

    #[test]
    fn it_shakes_its_head_at_an_error() {
        let mut world = World::new();
        world.stage.error("No connection", world.at(0));
        let sides = [world.step(33).shake, world.step(100).shake, world.step(160).shake];
        assert!(sides[0] > 5.0 && sides[1] < -4.0 && sides[2] > 0.0, "{sides:?}");
        assert_eq!(world.step(160).changes, Some(world.at(160)));
        let body = world.step(400);
        assert_eq!((body.shake, body.changes), (0.0, None));
        world.still = true;
        world.stage.error("No connection", world.at(500));
        assert_eq!(world.step(533).shake, 0.0);
    }

    #[test]
    fn it_says_done_with_a_light() {
        let mut world = World::new();
        world.stage.done(world.at(0));
        assert_eq!(world.step(260).burst, Some(0.5));
        let body = world.step(600);
        assert_eq!((body.burst, body.changes), (None, None));
    }

    #[test]
    fn its_light_follows_the_voice() {
        let mut world = World::new();
        world.stage.microphone(true, world.start);
        world.step(0);
        world.stage.level(1.0);
        let loud = world.run(0..=40).voice;
        assert!((0.5..0.8).contains(&loud), "fast up: {loud}");
        let body = world.run(50..=500);
        assert_eq!((body.voice, body.changes), (1.0, None));
        world.stage.level(0.0);
        let quiet = world.run(500..=540).voice;
        assert!((0.7..0.9).contains(&quiet), "slowly down: {quiet}");
        world.stage.microphone(false, world.at(550));
        world.run(550..=3000);
        world.stage.microphone(true, world.at(3000));
        assert_eq!(world.step(3000).voice, 0.0);
    }
}
