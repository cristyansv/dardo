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
const DOTS: u32 = 12;
const DOT_EVERY: Duration = Duration::from_millis(22);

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

/// Of the trail behind it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Dot {
    pub at: Point,
    pub size: f64,
    pub opacity: f64,
}

/// Where the companion rests: under the pointer, to the right.
pub(crate) fn beside(pointer: Point) -> Point {
    pointer.moved(24.0, 20.0)
}

/// How long a flight so far takes.
pub(crate) fn lasts(far: f64, speed: Speed) -> Duration {
    Duration::from_secs_f64((far / 900.0).clamp(0.55, 1.2) / speed.factor())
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

    pub fn pose(&self, now: Instant) -> Pose {
        if now >= self.lands() {
            return Pose::still(self.to);
        }
        let share = share(self.since, self.lasts, now);
        let eased = ease_in_out(share);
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

    /// The newest first. None once it has landed.
    pub fn trail(&self, now: Instant) -> Vec<Dot> {
        if now >= self.lands() {
            return Vec::new();
        }
        let dot = |n: u32| {
            let then = now.checked_sub(DOT_EVERY * (n + 1)).filter(|then| *then > self.since)?;
            let age = f64::from(n) / f64::from(DOTS - 1);
            Some(Dot {
                at: self.pose(then).tip,
                size: 7.0 - 6.0 * age,
                opacity: 0.45 * (1.0 - age),
            })
        };
        (0..DOTS).map_while(dot).collect()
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

/// Slowly away, slowly in.
fn ease_in_out(share: f64) -> f64 {
    if share < 0.5 {
        4.0 * share.powi(3)
    } else {
        1.0 - (2.0 - 2.0 * share).powi(3) / 2.0
    }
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
            let middle = flight.pose(start + lasts / 2);
            assert!((middle.tip.y - 445.0).abs() < 1e-3, "over, never under: {middle:?}");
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
    fn a_trail_fades_behind_it() {
        let start = Instant::now();
        let second = Duration::from_secs(1);
        let flight = Flight::new(LEFT, RIGHT, start, second);
        assert!(flight.trail(start).is_empty());
        assert_eq!(
            flight.trail(start + Duration::from_millis(50)).len(),
            2,
            "none before the start"
        );
        let trail = flight.trail(start + second / 2);
        assert_eq!(trail.len(), DOTS as usize);
        assert!(trail.is_sorted_by(|a, b| a.at.x > b.at.x && a.size > b.size && a.opacity > b.opacity));
        assert_eq!((trail[0].size, trail[0].opacity), (7.0, 0.45));
        assert!(flight.trail(start + second).is_empty(), "none once it is there");
    }

    #[test]
    fn a_far_one_takes_longer_and_never_too_long() {
        let ms = |far, speed| lasts(far, speed).as_millis();
        assert_eq!(
            [10.0, 900.0, 5000.0].map(|far| ms(far, Speed::Normal)),
            [550, 1000, 1200]
        );
        assert!(ms(900.0, Speed::Fast) < 1000 && ms(900.0, Speed::Slow) > 1000);
    }
}
