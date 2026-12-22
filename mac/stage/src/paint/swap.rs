//! One thing takes the place of another.

use std::time::{Duration, Instant};

use objc2::Message;
use objc2::rc::Retained;
use objc2_foundation::{NSNumber, ns_string};
use objc2_quartz_core::{
    CABasicAnimation, CALayer, CAMediaTiming, CAMediaTimingFunction, kCAMediaTimingFunctionEaseIn,
    kCAMediaTimingFunctionEaseOut,
};

use super::canvas::Canvas;

const LASTS: Duration = Duration::from_millis(180);
/// Words are in the way of those that come in their place.
const MAKES_ROOM: Duration = Duration::from_millis(90);

/// All of it is on one layer.
pub(crate) trait Layered {
    fn layer(&self) -> &CALayer;
}

impl Layered for Retained<CALayer> {
    fn layer(&self) -> &CALayer {
        self
    }
}

/// What goes, and when nobody sees it any more.
pub(crate) struct Leaving<T = Retained<CALayer>>(Vec<(Instant, T)>);

impl<T> Default for Leaving<T> {
    fn default() -> Leaving<T> {
        Leaving(Vec::new())
    }
}

impl Leaving {
    /// The new one comes over the old one, which goes. In a picture that is
    /// over already.
    pub fn swap(&mut self, canvas: Canvas, on: &CALayer, old: Option<&CALayer>, new: Option<&CALayer>, now: Instant) {
        if let Some(new) = new {
            on.addSublayer(new);
            if canvas.still_at.is_none() {
                // It comes fast and the other goes late, so that nothing
                // shines through both.
                fade(new, (0.0, 1.0), LASTS, &fast());
            }
        }
        if let Some(old) = old {
            self.go(canvas, old.retain(), LASTS, &late(), now);
        }
    }
}

impl<T: Layered> Leaving<T> {
    /// It makes room for what comes in its place.
    pub fn leave(&mut self, canvas: Canvas, old: T, now: Instant) {
        self.go(canvas, old, MAKES_ROOM, &fast(), now);
    }

    fn go(&mut self, canvas: Canvas, old: T, lasts: Duration, pace: &CAMediaTimingFunction, now: Instant) {
        if canvas.still_at.is_some() {
            return old.layer().removeFromSuperlayer();
        }
        fade(old.layer(), (1.0, 0.0), lasts, pace);
        self.0.push((now + lasts, old));
    }

    /// All that is still seen.
    pub fn all(&self) -> impl Iterator<Item = &T> {
        self.0.iter().map(|(_, old)| old)
    }

    /// Takes away what has gone. Returns when the next one has.
    pub fn sweep(&mut self, now: Instant) -> Option<Instant> {
        self.0.retain(|(until, old)| {
            let is_there = now < *until;
            if !is_there {
                old.layer().removeFromSuperlayer();
            }
            is_there
        });
        self.0.iter().map(|(until, _)| *until).min()
    }
}

fn fast() -> Retained<CAMediaTimingFunction> {
    // SAFETY: a constant of Core Animation.
    CAMediaTimingFunction::functionWithName(unsafe { kCAMediaTimingFunctionEaseOut })
}

fn late() -> Retained<CAMediaTimingFunction> {
    // SAFETY: a constant of Core Animation.
    CAMediaTimingFunction::functionWithName(unsafe { kCAMediaTimingFunctionEaseIn })
}

fn fade(layer: &CALayer, (from, to): (f32, f32), lasts: Duration, pace: &CAMediaTimingFunction) {
    layer.setOpacity(to);
    let fade = CABasicAnimation::animationWithKeyPath(Some(ns_string!("opacity")));
    // SAFETY: an opacity is a number.
    unsafe { fade.setFromValue(Some(&NSNumber::new_f32(from))) };
    fade.setDuration(lasts.as_secs_f64());
    fade.setTimingFunction(Some(pace));
    layer.addAnimation_forKey(&fade, None);
}
