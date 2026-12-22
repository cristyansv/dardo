//! The companion's flight: up the screen and over to where it goes. The
//! place of the companion is that of its tip.

use std::f64::consts::PI;
use std::time::{Duration, Instant};

use freefall_system::Point;

use crate::choices::Speed;
use crate::curve::bend;
use crate::life::share;

/// Which way the tip points at rest: up and left.
const REST: f64 = 135.0;
const MOST_TILT: f64 = 40.0;
/// How long the light behind it stays, and at how many places it is looked at.
const LINGERS: Duration = Duration::from_millis(84);
const PLACES: u32 = 14;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Flight {
    from: Point,
    bend: Point,
    pub to: Point,
    since: Instant,
    lasts: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Pose {
    pub tip: Point,
    /// In degrees, clockwise.
    pub tilt: f64,
    pub scale: f64,
}

/// Where the companion rests: under the pointer, to the right.
pub(crate) fn beside(pointer: Point) -> Point {
    pointer.moved(24.0, 20.0)
}

/// How long a flight so far takes: nobody waits for it.
pub(crate) fn lasts(far: f64, speed: Speed) -> Duration {
    Duration::from_secs_f64((0.16 + far / 7000.0).min(0.34) / speed.factor())
}

impl Flight {
    pub fn new(from: Point, to: Point, since: Instant, lasts: Duration) -> Flight {
        Flight {
            from,
            bend: bend(from, to, 0.22, 110.0),
            to,
            since,
            lasts,
        }
    }

    pub fn lands(&self) -> Instant {
        self.since + self.lasts
    }

    /// When the light behind it has caught up.
    pub fn rests(&self) -> Instant {
        let lingers = if self.lasts.is_zero() { Duration::ZERO } else { LINGERS };
        self.lands() + lingers
    }

    pub fn pose(&self, now: Instant) -> Pose {
        if now >= self.lands() {
            return Pose::still(self.to);
        }
        let share = share(self.since, self.lasts, now);
        let eased = ease_out(share);
        let ahead = (self.from.toward(self.bend, eased), self.bend.toward(self.to, eased));
        let heading = (ahead.1.y - ahead.0.y).atan2(ahead.1.x - ahead.0.x).to_degrees();
        // The shorter way around, from -180 to 180.
        let turn = (heading + REST + 180.0).rem_euclid(360.0) - 180.0;
        let away = (PI * share).sin();
        Pose {
            tip: ahead.0.toward(ahead.1, eased),
            tilt: (turn * away).clamp(-MOST_TILT, MOST_TILT),
            scale: 1.0 + 0.12 * away,
        }
    }

    /// Where it was, the newest place first. When it has landed, that catches up.
    pub fn trail(&self, now: Instant) -> Vec<Point> {
        if now >= self.rests() {
            return Vec::new();
        }
        let then = |n: u32| now.checked_sub(LINGERS * n / (PLACES - 1));
        (0..PLACES)
            .map_while(|n| then(n).filter(|then| *then >= self.since))
            .map(|then| self.pose(then).tip)
            .collect()
    }
}

impl Pose {
    pub fn still(tip: Point) -> Pose {
        Pose {
            tip,
            tilt: 0.0,
            scale: 1.0,
        }
    }
}

/// Away at once, softly in.
fn ease_out(share: f64) -> f64 {
    1.0 - (1.0 - share).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: Point = Point::new(100.0, 500.0);
    const RIGHT: Point = Point::new(700.0, 500.0);

    #[test]
    fn it_goes_over_and_lands_on_the_target() {
        let start = Instant::now();
        for (from, to) in [(LEFT, RIGHT), (RIGHT, LEFT)] {
            let lasts = lasts(from.distance(to), Speed::Normal);
            let flight = Flight::new(from, to, start, lasts);
            assert_eq!(
                flight.pose(start),
                Pose {
                    tip: from,
                    tilt: 0.0,
                    scale: 1.0
                }
            );
            let soon = flight.pose(start + lasts / 4);
            assert!(
                from.distance(soon.tip) > 0.5 * from.distance(to),
                "it is off at once: {soon:?}"
            );
            let middle = flight.pose(start + lasts / 2);
            assert!(middle.tip.y < 480.0, "over, never under: {middle:?}");
            assert!((middle.scale - 1.12).abs() < 1e-3 && middle.tilt.abs() <= MOST_TILT);
            for now in [flight.lands(), flight.lands() + lasts] {
                assert_eq!(
                    flight.pose(now),
                    Pose {
                        tip: to,
                        tilt: 0.0,
                        scale: 1.0
                    }
                );
            }
        }
    }

    #[test]
    fn it_leans_to_where_it_goes() {
        let start = Instant::now();
        let second = Duration::from_secs(1);
        let tilt = |to: Point| Flight::new(LEFT, to, start, second).pose(start + second / 2).tilt;
        assert_eq!(tilt(RIGHT), MOST_TILT, "its tip turns to the right");
        assert_eq!(tilt(Point::new(-500.0, 500.0)), -MOST_TILT);
        assert!(
            tilt(Point::new(-500.0, -100.0)).abs() < MOST_TILT,
            "it points there already"
        );
    }

    #[test]
    fn it_leaves_light_behind_that_catches_up() {
        let start = Instant::now();
        let lasts = Duration::from_millis(300);
        let flight = Flight::new(LEFT, RIGHT, start, lasts);
        assert_eq!(flight.trail(start), [LEFT], "none before the start");
        let trail = flight.trail(start + lasts / 2);
        assert_eq!(
            (trail.len(), trail[0]),
            (PLACES as usize, flight.pose(start + lasts / 2).tip)
        );
        assert!(trail.is_sorted_by(|newer, older| newer.x > older.x));
        let long = |ms: u64| {
            let trail = flight.trail(flight.lands() + Duration::from_millis(ms));
            trail.first().map_or(0.0, |tip| tip.distance(trail[trail.len() - 1]))
        };
        assert!(long(0) > long(40) && long(40) > long(80) && long(80) > 0.0);
        assert_eq!((long(84), flight.rests()), (0.0, flight.lands() + LINGERS));
    }

    #[test]
    fn without_motion_nothing_is_left_behind() {
        let start = Instant::now();
        let flight = Flight::new(LEFT, RIGHT, start, Duration::ZERO);
        assert_eq!((flight.rests(), flight.trail(start)), (start, vec![]));
    }

    #[test]
    fn a_far_one_takes_longer_and_never_long() {
        let ms = |far, speed| lasts(far, speed).as_millis();
        assert_eq!([7.0, 700.0, 5000.0].map(|far| ms(far, Speed::Normal)), [161, 260, 340]);
        assert!(ms(700.0, Speed::Fast) < 260 && ms(700.0, Speed::Slow) > 260);
    }
}
