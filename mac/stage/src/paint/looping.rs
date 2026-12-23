//! Movements that go on by themselves: the window server shows them, and the
//! app sleeps meanwhile.

use std::f64::consts::PI;
use std::time::Duration;

use objc2::rc::Retained;
use objc2_foundation::{NSNumber, NSObjectNSKeyValueCoding, NSString};
use objc2_quartz_core::{
    CABasicAnimation, CACurrentMediaTime, CAFrameRateRange, CALayer, CAMediaTiming, CAMediaTimingFunction,
    kCAMediaTimingFunctionEaseInEaseOut, kCAMediaTimingFunctionLinear,
};

use super::canvas::Canvas;

/// These movements are soft and need no more frames than that.
const FRAMES: f32 = 60.0;

/// How long the light takes to run through the companion while it is busy.
pub(crate) const RUNS: Duration = Duration::from_millis(900);

/// One number of a layer goes from one value to another, again and again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Loop {
    /// Which one, as Core Animation names it.
    pub what: &'static str,
    pub from: f64,
    pub to: f64,
    /// From one end to the other.
    pub lasts: Duration,
    /// Softly there and softly back, or from the start again.
    pub returns: bool,
    pub waits: Duration,
    /// `None`: without end.
    pub times: Option<u32>,
    /// So many a second at most.
    pub frames: f32,
}

impl Loop {
    pub fn new(what: &'static str, from: f64, to: f64, lasts: Duration) -> Loop {
        Loop {
            what,
            from,
            to,
            lasts,
            returns: false,
            waits: Duration::ZERO,
            times: None,
            frames: FRAMES,
        }
    }

    pub fn returning(what: &'static str, from: f64, to: f64, lasts: Duration) -> Loop {
        Loop {
            returns: true,
            ..Loop::new(what, from, to, lasts)
        }
    }

    /// Its value so long after it began to move.
    pub fn at(self, passed: Duration) -> f64 {
        let ways = passed.as_secs_f64() / self.lasts.as_secs_f64();
        let share = if self.returns {
            (1.0 - (PI * ways).cos()) / 2.0
        } else {
            ways.fract()
        };
        self.from + (self.to - self.from) * share
    }

    /// Alone or, on a canvas that stands still, as it is at that moment.
    pub fn run(self, layer: &CALayer, canvas: Canvas) {
        let what = NSString::from_str(self.what);
        match canvas.still_at {
            _ if canvas.look.is_still => {}
            // SAFETY: every movement here is of a number.
            Some(passed) => unsafe {
                let value = self.at(passed.saturating_sub(self.waits));
                layer.setValue_forKeyPath(Some(&NSNumber::new_f64(value)), &what);
            },
            None => layer.addAnimation_forKey(&self.animation(&what), Some(&what)),
        }
    }

    fn animation(self, what: &NSString) -> Retained<CABasicAnimation> {
        let animation = CABasicAnimation::animationWithKeyPath(Some(what));
        // SAFETY: every movement here is of a number, and the names are
        // constants of Core Animation.
        let pace = unsafe {
            animation.setFromValue(Some(&NSNumber::new_f64(self.from)));
            animation.setToValue(Some(&NSNumber::new_f64(self.to)));
            if self.returns {
                kCAMediaTimingFunctionEaseInEaseOut
            } else {
                kCAMediaTimingFunctionLinear
            }
        };
        animation.setTimingFunction(Some(&CAMediaTimingFunction::functionWithName(pace)));
        animation.setDuration(self.lasts.as_secs_f64());
        animation.setAutoreverses(self.returns);
        animation.setRepeatCount(self.times.map_or(f32::INFINITY, |times| times as f32));
        animation.setBeginTime(CACurrentMediaTime() + self.waits.as_secs_f64());
        animation.setPreferredFrameRateRange(CAFrameRateRange {
            minimum: 30.0,
            maximum: self.frames,
            preferred: self.frames,
        });
        // It is still there when the display sleeps and wakes.
        animation.setRemovedOnCompletion(false);
        animation
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_goes_there_and_back_or_starts_again() {
        let second = Duration::from_secs(1);
        let values =
            |movement: Loop| [0, 500, 1000, 1500, 2000].map(|ms| movement.at(Duration::from_millis(ms)).round());
        assert_eq!(
            values(Loop::returning("opacity", 0.0, 10.0, second)),
            [0.0, 5.0, 10.0, 5.0, 0.0]
        );
        assert_eq!(
            values(Loop::new("opacity", 0.0, 10.0, second)),
            [0.0, 5.0, 0.0, 5.0, 0.0]
        );
    }
}
