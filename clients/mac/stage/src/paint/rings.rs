//! Where the brain looks.

use std::time::Instant;

use freefall_system::Display;
use objc2::rc::Retained;
use objc2_foundation::{NSArray, NSNumber};
use objc2_quartz_core::{CALayer, CAShapeLayer};

use super::canvas::{Canvas, cover};
use super::outline::Outline;
use crate::life::earliest;
use crate::scene::{Ring, Scene};
use crate::theme::WHITE;

pub(crate) struct Rings {
    pub layer: Retained<CALayer>,
    canvas: Canvas,
    display: Display,
    /// By their numbers.
    shown: Vec<(u64, Retained<CAShapeLayer>)>,
}

impl Rings {
    pub fn new(canvas: Canvas, display: Display) -> Rings {
        let layer = canvas.group();
        cover(&layer, display.area);
        layer.setGeometryFlipped(true);
        Rings {
            layer,
            canvas,
            display,
            shown: Vec::new(),
        }
    }

    /// Whether any is there now.
    pub fn are_on(scene: &Scene, display: Display, now: Instant) -> bool {
        on(scene, display, now).next().is_some()
    }

    /// Returns when it looks different the next time by itself.
    pub fn show(&mut self, scene: &Scene, now: Instant) -> Option<Instant> {
        let mut before = std::mem::take(&mut self.shown);
        let mut next = None;
        for ring in on(scene, self.display, now) {
            let layer = match before.iter().position(|(number, _)| *number == ring.number) {
                Some(place) => before.swap_remove(place).1,
                None => {
                    let layer = draw(self.canvas, ring);
                    self.layer.addSublayer(&layer);
                    layer
                }
            };
            let life = ring.life.seen_with(self.canvas.look);
            layer.setOpacity(life.opacity(now) as f32);
            next = earliest([next, life.changes(now)]);
            self.shown.push((ring.number, layer));
        }
        for (_, gone) in before {
            gone.removeFromSuperlayer();
        }
        next
    }
}

fn on(scene: &Scene, display: Display, now: Instant) -> impl Iterator<Item = &Ring> {
    let is_on = move |ring: &&Ring| ring.home.id == display.id && !ring.life.is_gone(now);
    scene.rings.iter().filter(is_on)
}

fn draw(canvas: Canvas, ring: &Ring) -> Retained<CAShapeLayer> {
    let orange = canvas.look.orange();
    let layer = if ring.is_round {
        canvas.stroke(Outline::new().oval(ring.area).path(), orange, 3.0)
    } else {
        let layer = canvas.stroke(Outline::new().rounded(ring.area, 6.0).path(), orange, 2.0);
        layer.setLineDashPattern(Some(&NSArray::from_retained_slice(&[6, 4].map(NSNumber::new_i32))));
        layer
    };
    if let Some(clip) = &ring.clip {
        let windows = clip
            .iter()
            .fold(Outline::new(), |all, window| all.rounded(*window, 0.0));
        // SAFETY: the mask belongs to nobody else.
        unsafe { layer.setMask(Some(&canvas.fill(windows.path(), WHITE))) };
    }
    layer
}
