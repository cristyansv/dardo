//! The light that the companion leaves behind when it flies.

use freefall_system::{Point, Rect};
use objc2::rc::Retained;
use objc2_core_foundation::CGPoint;
use objc2_quartz_core::{CAGradientLayer, CAShapeLayer};

use super::canvas::{Canvas, cut};
use super::outline::Outline;
use super::place::rect;
use crate::geometry::{around, moved};
use crate::theme::WHITE;

/// Half of how wide it is where it begins. It ends in a point.
const WIDE: f64 = 4.0;

pub(crate) struct Ribbon {
    pub layer: Retained<CAGradientLayer>,
    shape: Retained<CAShapeLayer>,
}

impl Ribbon {
    pub fn new(canvas: Canvas) -> Ribbon {
        let light = canvas.look.light(crate::mood::Mood::Working);
        let fades = [light[1], light[2].faded(0.8), light[3].faded(0.45), light[4].faded(0.0)];
        let layer = canvas.gradient(Rect::default(), &fades, (0.0, 0.0), (1.0, 1.0));
        let shape = canvas.fill(Outline::new().path(), WHITE);
        cut(&layer, &shape);
        layer.setHidden(true);
        Ribbon { layer, shape }
    }

    /// Where the companion was, the newest first.
    pub fn show(&self, trail: &[Point]) {
        let area = around(trail).map(|area| area.grown(WIDE)).filter(|_| trail.len() > 2);
        self.layer.setHidden(area.is_none());
        let Some(area) = area else { return };
        self.layer.setFrame(rect(area));
        let share = |place: Point| CGPoint::new((place.x - area.x) / area.w, (place.y - area.y) / area.h);
        self.layer.setStartPoint(share(trail[0]));
        self.layer.setEndPoint(share(trail[trail.len() - 1]));
        self.shape.setFrame(rect(moved(area, -area.x, -area.y)));
        let places: Vec<Point> = trail.iter().map(|place| place.moved(-area.x, -area.y)).collect();
        self.shape.setPath(Some(outline(&places).path()));
    }
}

/// Down one side and up the other.
fn outline(places: &[Point]) -> Outline {
    let last = places.len() - 1;
    let side = |n: usize, out: f64| {
        let (from, to) = (places[n.saturating_sub(1)], places[(n + 1).min(last)]);
        let far = from.distance(to).max(0.01);
        let wide = out * WIDE * (1.0 - n as f64 / last as f64);
        places[n].moved(wide * (to.y - from.y) / far, wide * (from.x - to.x) / far)
    };
    let there = (1..=last).map(|n| side(n, 1.0));
    let back = (0..last).rev().map(|n| side(n, -1.0));
    there
        .chain(back)
        .fold(Outline::new().start(side(0, 1.0)), Outline::line)
        .close()
}
