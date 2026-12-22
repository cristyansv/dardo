//! The companion itself: a drop with its tip up and to the left, whose colour
//! and sign say its mood.

use std::time::Duration;

use freefall_system::{Point, Rect};
use objc2::rc::Retained;
use objc2_quartz_core::{CALayer, CAShapeLayer};

use super::canvas::{Canvas, cover, shade};
use super::looping::{Loop, SWEEP};
use super::outline::Outline;
use super::place::{grown, point, rect, turned};
use crate::colour::Colour;
use crate::mood::Mood;
use crate::theme::WHITE;

/// It is drawn in this square, and turns and grows around the middle of its
/// round part.
const SQUARE: Rect = Rect::new(0.0, 0.0, 28.0, 28.0);
pub(crate) const TIP: Point = Point::new(3.0, 3.0);
pub(crate) const MIDDLE: Point = Point::new(16.0, 16.0);
/// With the light around it.
const ROOM: f64 = 52.0;

pub(crate) struct Figure {
    /// Its middle is where the layer around it begins.
    pub layer: Retained<CALayer>,
    /// While it listens.
    rings: Option<[Retained<CAShapeLayer>; 2]>,
}

impl Figure {
    pub fn new(canvas: Canvas, mood: Mood) -> Figure {
        let layer = canvas.group();
        cover(&layer, Rect::at(MIDDLE).grown(ROOM));
        layer.setPosition(point(Point::default()));
        let rings = (mood == Mood::Listening).then(|| {
            let ring = |width: f64, opacity: f32| {
                let ring = ring(canvas, canvas.look.orange(), 11.0, width);
                ring.setPosition(point(MIDDLE));
                ring.setOpacity(opacity);
                layer.addSublayer(&ring);
                ring
            };
            [ring(1.6, 0.55), ring(1.2, 0.22)]
        });
        let figure = canvas.group();
        cover(&figure, Rect::at(MIDDLE).grown(ROOM));
        figure.setPosition(point(MIDDLE));
        layer.addSublayer(&figure);
        for part in body(canvas, mood) {
            figure.addSublayer(&part);
        }
        if let Some(sign) = sign(canvas, mood) {
            figure.addSublayer(&sign);
        }
        breathe(canvas, &figure, mood);
        let figure = Figure { layer, rings };
        figure.hear(canvas, 0.0);
        figure
    }

    /// How loud the user speaks, from 0 to 1.
    pub fn hear(&self, canvas: Canvas, level: f64) {
        let Some([near, far]) = &self.rings else { return };
        if canvas.look.is_still {
            near.setAffineTransform(grown(1.3));
            near.setOpacity((0.2 + level * 0.5) as f32);
            far.setHidden(true);
        } else {
            near.setAffineTransform(grown(1.0 + level * 0.9));
            far.setAffineTransform(grown(1.3 + level * 1.3));
        }
    }
}

/// Around a point: place it there, and then make it grow.
pub(crate) fn ring(canvas: Canvas, ink: Colour, radius: f64, width: f64) -> Retained<CAShapeLayer> {
    canvas.stroke(Outline::new().circle(Point::new(0.0, 0.0), radius).path(), ink, width)
}

fn drop() -> Outline {
    // Where the lines from the tip touch the circle.
    let (from, to) = (Point::new(18.43, 7.34), Point::new(7.34, 18.43));
    let angle = |place: Point| (place.y - MIDDLE.y).atan2(place.x - MIDDLE.x);
    let line = Outline::new().start(TIP).line(from);
    line.arc(MIDDLE, 9.0, angle(from), angle(to) - angle(from)).close()
}

fn body(canvas: Canvas, mood: Mood) -> Vec<Retained<CALayer>> {
    let drop = drop();
    let look = canvas.look;
    let mut parts: Vec<Retained<CALayer>> = Vec::new();
    let light = canvas.fill(drop.path(), look.orange());
    shade(&light, look.glow(mood));
    light.setShadowPath(Some(drop.path()));
    parts.push(light.into_super());
    parts.push(
        canvas
            .gradient(SQUARE, &look.body(mood), (0.0, 0.0), (1.0, 1.0))
            .into_super(),
    );
    if mood == Mood::Thinking {
        parts.push(band(canvas));
    }
    // Only inside of the drop.
    for part in &parts[1..] {
        // SAFETY: the mask belongs to nobody else.
        unsafe { part.setMask(Some(&canvas.fill(drop.path(), WHITE))) };
    }
    let shine = canvas.fill(
        Outline::new().oval(Rect::new(-4.5, -3.0, 9.0, 6.0)).path(),
        WHITE.faded(0.35),
    );
    shine.setPosition(point(Point::new(12.5, 12.5)));
    shine.setAffineTransform(turned(-45.0));
    parts.push(shine.into_super());
    if look.is_strong {
        parts.push(canvas.stroke(drop.path(), look.ink().faded(0.6), 2.6).into_super());
    }
    parts.push(canvas.stroke(drop.path(), WHITE.faded(0.95), 1.6).into_super());
    parts
}

/// A light that passes over it while it thinks.
fn band(canvas: Canvas) -> Retained<CALayer> {
    let sky = canvas.look.sky().faded(0.5);
    let light = [WHITE.faded(0.0), WHITE.faded(0.8), sky, sky.faded(0.0)];
    let band = canvas.gradient(Rect::new(7.0, -10.0, 14.0, 48.0), &light, (0.0, 0.5), (1.0, 0.5));
    band.setAffineTransform(turned(25.0));
    let moving = canvas.group();
    moving.setFrame(rect(SQUARE));
    moving.addSublayer(&band);
    Loop::new("transform.translation.x", -24.0, 24.0, SWEEP).run(&moving, canvas);
    let inside = canvas.group();
    inside.setFrame(rect(SQUARE));
    // Without motion it is not there at all.
    inside.setHidden(canvas.look.is_still);
    inside.addSublayer(&moving);
    inside
}

/// It lives, also when nothing happens.
fn breathe(canvas: Canvas, figure: &CALayer, mood: Mood) {
    let half = Duration::from_millis(1800);
    let breath = Loop {
        waits: Duration::from_secs(2),
        // At rest it falls asleep: it is on the screen all day.
        times: (mood == Mood::Idle).then_some(10),
        ..Loop::returning("transform.scale", 1.0, 1.035, half)
    };
    breath.run(figure, canvas);
    let lift = Loop {
        what: "transform.translation.y",
        from: 0.0,
        to: -1.5,
        ..breath
    };
    lift.run(figure, canvas);
}

/// In the middle of it.
fn sign(canvas: Canvas, mood: Mood) -> Option<Retained<CALayer>> {
    let at = |x: f64, y: f64| MIDDLE.moved(x, y);
    let sign = match mood {
        Mood::Asking | Mood::Paused => {
            let bar =
                |outline: Outline, x: f64| outline.rounded(Rect::new(at(x, 0.0).x, at(0.0, -3.5).y, 2.2, 7.0), 0.8);
            canvas.fill(bar(bar(Outline::new(), -3.3), 1.1).path(), WHITE)
        }
        Mood::Error => {
            let line = Outline::new().start(at(0.0, -3.4)).line(at(0.0, 0.7));
            canvas.stroke(line.start(at(0.0, 3.4)).line(at(0.0, 3.4)).path(), WHITE, 1.9)
        }
        Mood::Done => {
            let check = Outline::new()
                .start(at(-3.0, 0.3))
                .line(at(-0.9, 2.4))
                .line(at(3.0, -2.3));
            canvas.stroke(check.path(), WHITE, 1.8)
        }
        Mood::Idle | Mood::Listening | Mood::Thinking | Mood::Working => return None,
    };
    Some(sign.into_super())
}
