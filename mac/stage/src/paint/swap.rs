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

/// What goes, and when nobody sees it any more.
#[derive(Default)]
pub(crate) struct Leaving(Vec<(Instant, Retained<CALayer>)>);

impl Leaving {
    /// The new one comes over the old one, which goes. In a picture that is
    /// over already.
    pub fn swap(&mut self, canvas: Canvas, on: &CALayer, old: Option<&CALayer>, new: Option<&CALayer>, now: Instant) {
        if let Some(new) = new {
            on.addSublayer(new);
            if canvas.still_at.is_none() {
                // It comes fast and the other goes late, so that nothing
                // shines through both.
                // SAFETY: a constant of Core Animation.
                let fast = unsafe { kCAMediaTimingFunctionEaseOut };
                fade(new, (0.0, 1.0), &CAMediaTimingFunction::functionWithName(fast));
            }
        }
        if let Some(old) = old {
            self.leave(canvas, old, now);
        }
    }

    /// It goes, and nothing takes its place.
    pub fn leave(&mut self, canvas: Canvas, old: &CALayer, now: Instant) {
        if canvas.still_at.is_some() {
            return old.removeFromSuperlayer();
        }
        // SAFETY: a constant of Core Animation.
        let late = unsafe { kCAMediaTimingFunctionEaseIn };
        fade(old, (1.0, 0.0), &CAMediaTimingFunction::functionWithName(late));
        self.0.push((now + LASTS, old.retain()));
    }

    /// Takes away what has gone. Returns when the next one has.
    pub fn sweep(&mut self, now: Instant) -> Option<Instant> {
        self.0.retain(|(until, layer)| {
            let is_there = now < *until;
            if !is_there {
                layer.removeFromSuperlayer();
            }
            is_there
        });
        self.0.iter().map(|(until, _)| *until).min()
    }
}

fn fade(layer: &CALayer, (from, to): (f32, f32), pace: &CAMediaTimingFunction) {
    layer.setOpacity(to);
    let fade = CABasicAnimation::animationWithKeyPath(Some(ns_string!("opacity")));
    // SAFETY: an opacity is a number.
    unsafe { fade.setFromValue(Some(&NSNumber::new_f32(from))) };
    fade.setDuration(LASTS.as_secs_f64());
    fade.setTimingFunction(Some(pace));
    layer.addAnimation_forKey(&fade, None);
}
