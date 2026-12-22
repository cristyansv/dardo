//! A light along the edge of the glass that runs out, back to the companion.

use std::time::{Duration, Instant};

use freefall_system::Rect;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSArray, NSNumber, NSString};
use objc2_quartz_core::{
    CAGradientLayer, CAKeyframeAnimation, CALayer, CAMediaTiming, CAShapeLayer, kCAAnimationDiscrete,
};

use super::canvas::{Canvas, cut, shade};
use super::outline::Outline;
use super::place::rect;
use crate::geometry::{Size, moved};
use crate::mood::Mood;
use crate::theme::{Glow, WHITE};
use crate::wait::Wait;

/// How wide it is, and how far it lies inside of the edge.
const LIGHT: f64 = 1.75;
const INSET: f64 = 0.75;
/// Without motion it goes in steps, and stands still between them.
const STEP: Duration = Duration::from_secs(1);

pub(crate) struct Fuse {
    /// It shines beyond the glass.
    pub layer: Retained<CALayer>,
    canvas: Canvas,
    ring: Retained<CAGradientLayer>,
    /// The part of it that is lit.
    lit: Retained<CAShapeLayer>,
    /// The companion is at its left, and there it ends.
    is_right: bool,
    /// Whether its time stood still when it was last lit.
    is_held: Option<bool>,
}

impl Fuse {
    /// In the light of a mood.
    pub fn new(canvas: Canvas, mood: Mood, is_right: bool) -> Fuse {
        let colours = canvas.look.light(mood);
        let ring = canvas.gradient(Rect::default(), &colours[1..], (0.0, 0.5), (1.0, 0.5));
        let lit = canvas.stroke(Outline::new().path(), WHITE, LIGHT);
        cut(&ring, &lit);
        let layer = canvas.group();
        shade(&layer, Glow::new(colours[2], 6.0, 0.0));
        layer.addSublayer(&ring);
        Fuse {
            layer,
            canvas,
            ring,
            lit,
            is_right,
            is_held: None,
        }
    }

    pub fn fit(&self, size: Size, round: f64) {
        let area = size.at(0.0, 0.0);
        self.ring.setFrame(rect(area.grown(LIGHT)));
        let way = moved(area.grown(-INSET), LIGHT, LIGHT);
        let way = Outline::new().around(way, round - INSET, self.is_right);
        self.lit.setPath(Some(way.path()));
    }

    /// It burns by itself until somebody holds it.
    pub fn show(&mut self, wait: &Wait, now: Instant) {
        if self.is_held == Some(wait.is_held()) {
            return;
        }
        self.is_held = Some(wait.is_held());
        let burns = burns(wait.left(now), wait.lasts, self.canvas.look.is_still);
        let is_still = wait.is_held() || self.canvas.still_at.is_some();
        self.lit.removeAllAnimations();
        // What it is like when nothing moves it any more.
        let rests = if is_still { burns.first() } else { burns.last() };
        let [start, end] = ends(rests.map_or(0.0, |(_, lit)| *lit));
        self.lit.setStrokeStart(start);
        self.lit.setStrokeEnd(end);
        if is_still {
            return;
        }
        for (which, what) in ["strokeStart", "strokeEnd"].into_iter().enumerate() {
            let what = NSString::from_str(what);
            let runs = CAKeyframeAnimation::animationWithKeyPath(Some(&what));
            let numbers = |of: &dyn Fn(&(f64, f64)) -> f64| -> Vec<Retained<NSNumber>> {
                burns.iter().map(|step| NSNumber::new_f64(of(step))).collect()
            };
            let mut values = numbers(&|(_, lit)| ends(*lit)[which]);
            if self.canvas.look.is_still {
                // SAFETY: a constant of Core Animation.
                runs.setCalculationMode(unsafe { kCAAnimationDiscrete });
                // Each lasts until the next one, and the last is its end.
                values.pop();
            }
            let values: Vec<Retained<AnyObject>> = values.into_iter().map(Into::into).collect();
            // SAFETY: both ends of a stroke are numbers.
            unsafe { runs.setValues(Some(&NSArray::from_retained_slice(&values))) };
            runs.setKeyTimes(Some(&NSArray::from_retained_slice(&numbers(&|(when, _)| *when))));
            runs.setDuration(wait.left(now).as_secs_f64());
            // The system would take it away whenever it likes.
            runs.setRemovedOnCompletion(false);
            self.lit.addAnimation_forKey(&runs, Some(&what));
        }
    }
}

/// From which share of the way to which one it is lit.
fn ends(lit: f64) -> [f64; 2] {
    [0.5 - lit / 2.0, 0.5 + lit / 2.0]
}

/// How much of it is lit when, from now until its end: shares of the time
/// that is left, and of all of its way.
fn burns(left: Duration, lasts: Duration, in_steps: bool) -> Vec<(f64, f64)> {
    let lit = |left: Duration| left.as_secs_f64() / lasts.as_secs_f64();
    let begins = (0.0, lit(left));
    let whole = left.as_secs_f64() / STEP.as_secs_f64();
    let steps = if in_steps { whole.ceil() as u32 } else { 0 };
    let step = |to_go: u32| {
        let still = STEP * to_go;
        (1.0 - still.as_secs_f64() / left.as_secs_f64(), lit(still))
    };
    let between = (1..steps).rev().map(step);
    [begins].into_iter().chain(between).chain([(1.0, 0.0)]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_burns_evenly_or_a_step_each_second() {
        let burns = |left: u64, in_steps: bool| -> Vec<(i64, i64)> {
            let all = super::burns(Duration::from_millis(left), Duration::from_secs(4), in_steps);
            let percent = |share: f64| (share * 100.0).round() as i64;
            all.into_iter()
                .map(|(when, lit)| (percent(when), percent(lit)))
                .collect()
        };
        assert_eq!(burns(4000, false), [(0, 100), (100, 0)]);
        assert_eq!(burns(1000, false), [(0, 25), (100, 0)], "after it was held");
        assert_eq!(burns(4000, true), [(0, 100), (25, 75), (50, 50), (75, 25), (100, 0)]);
        assert_eq!(burns(2500, true), [(0, 63), (20, 50), (60, 25), (100, 0)]);
        assert_eq!(burns(0, true), [(0, 0), (100, 0)], "it is over");
    }

    #[test]
    fn it_ends_dark_and_stands_still_when_it_is_held() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        for is_still in [false, true] {
            let canvas = Canvas {
                look: crate::theme::Look {
                    is_still,
                    ..crate::theme::Look::default()
                },
                scale: 2.0,
                still_at: None,
            };
            let mut fuse = Fuse::new(canvas, Mood::Working, true);
            let rests = |fuse: &Fuse| (fuse.lit.strokeStart(), fuse.lit.strokeEnd());
            let runs = |fuse: &Fuse| fuse.lit.animationKeys().map_or(0, |keys| keys.count());
            let mut wait = Wait::new(Duration::from_secs(4), start);
            fuse.show(&wait, start);
            assert_eq!((rests(&fuse), runs(&fuse)), ((0.5, 0.5), 2), "nothing is lit after it");
            wait.hold(true, at(2000));
            fuse.show(&wait, at(2000));
            assert_eq!((rests(&fuse), runs(&fuse)), ((0.25, 0.75), 0));
            wait.hold(false, at(9000));
            fuse.show(&wait, at(9000));
            assert_eq!(runs(&fuse), 2, "it goes on");
        }
    }
}
