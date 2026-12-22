//! Where the brain looks.

use std::time::Instant;

use freefall_system::{Display, Point};
use objc2::rc::Retained;
use objc2_quartz_core::CALayer;

use super::beam::beam;
use super::canvas::{Canvas, cover, cut};
use super::outline::Outline;
use crate::life::earliest;
use crate::scene::{Ring, Scene};
use crate::theme::{Glow, WHITE};

pub(crate) struct Rings {
    pub layer: Retained<CALayer>,
    canvas: Canvas,
    display: Display,
    /// By their numbers.
    shown: Vec<(u64, Retained<CALayer>)>,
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

fn draw(canvas: Canvas, ring: &Ring) -> Retained<CALayer> {
    let outline = Outline::new();
    let outline = match ring.is_round {
        true => outline.oval(ring.area),
        false => outline.rounded(ring.area, 8.0),
    };
    let line = canvas.stroke(outline.path(), WHITE, 2.0);
    let area = ring.area.grown(2.0);
    let ends = (Point::new(area.x, area.y), Point::new(area.right(), area.bottom()));
    let pen = canvas.look.pen(None);
    let glow = Glow::new(pen[1].faded(0.75), 6.0, 0.0);
    let layer = beam(canvas, area, &[&line], &pen, ends, Some(glow));
    if let Some(clip) = &ring.clip {
        let windows = clip
            .iter()
            .fold(Outline::new(), |all, window| all.rounded(*window, 0.0));
        cut(&layer, &canvas.fill(windows.path(), WHITE));
    }
    layer
}
