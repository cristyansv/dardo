//! The companion itself: a dart of light, whose colour and whose movement say
//! its mood.

use std::time::Duration;

use freefall_system::{Point, Rect};
use objc2::rc::Retained;
use objc2_quartz_core::{CAGradientLayer, CALayer};

use super::canvas::{Canvas, cover, cut, shade};
use super::looping::{Loop, RUNS};
use super::place::{grown, laid, point, posed, rect, turned};
use crate::dart::{MIDDLE, SIDE, dart, mark, needle};
use crate::geometry::Size;
use crate::mood::Mood;
use crate::theme::{BLACK, Glow, WHITE};

/// It is drawn in this square, and turns and grows around its middle.
const SQUARE: Rect = Rect::new(0.0, 0.0, SIDE, SIDE);
/// With the light around it, which is so wide while nobody speaks.
const ROOM: f64 = 80.0;
const HALO: [f64; 2] = [50.0, 72.0];
/// How much larger the light gets when somebody speaks as loud as they can.
const LOUD: [f64; 2] = [0.5, 0.9];
/// At rest it takes less of the screen.
const AT_REST: f64 = 0.86;
/// Dark, so that one sees it on white.
const SHADOW: Glow = Glow::new(BLACK.faded(0.34), 2.5, 1.5);

pub(crate) struct Figure {
    /// Its middle is where the layer around it begins.
    pub layer: Retained<CALayer>,
    /// Near it, and farther out.
    halo: [Retained<CAGradientLayer>; 2],
}

impl Figure {
    pub fn new(canvas: Canvas, mood: Mood) -> Figure {
        let layer = canvas.group();
        cover(&layer, Rect::at(MIDDLE).grown(ROOM));
        layer.setPosition(point(Point::default()));
        let halo = halo(canvas, mood);
        let figure = canvas.group();
        cover(&figure, Rect::at(MIDDLE).grown(ROOM));
        figure.setPosition(point(MIDDLE));
        for light in &halo {
            layer.addSublayer(light);
        }
        layer.addSublayer(&figure);
        for part in body(canvas, mood) {
            figure.addSublayer(&part);
        }
        if matches!(mood, Mood::Idle | Mood::Paused | Mood::StillOffline) {
            layer.setAffineTransform(grown(AT_REST));
        }
        breathe(canvas, &figure, mood);
        Figure { layer, halo }
    }

    /// How loud the user speaks, from 0 to 1.
    pub fn hear(&self, canvas: Canvas, level: f64) {
        for (light, loud) in self.halo.iter().zip(LOUD) {
            let grows = if canvas.look.is_still { 0.0 } else { loud * level };
            light.setAffineTransform(grown(1.0 + grows));
            light.setOpacity((1.0 + level) as f32 / 2.0);
        }
    }
}

fn halo(canvas: Canvas, mood: Mood) -> [Retained<CAGradientLayer>; 2] {
    let [near, far] = canvas.look.halo(mood);
    [(near, HALO[0]), (far, HALO[1])].map(|(ink, wide)| {
        let fades = [1.0, 0.55, 0.18, 0.0].map(|share| ink.faded(share));
        let light = canvas.radial(Size::new(wide, wide).around(MIDDLE), &fades);
        if mood == Mood::Thinking {
            Loop::returning("transform.scale", 0.9, 1.25, 2 * RUNS).run(&light, canvas);
        }
        light
    })
}

fn body(canvas: Canvas, mood: Mood) -> Vec<Retained<CALayer>> {
    let (dart, needle) = (dart(), needle());
    let look = canvas.look;
    let light = look.light(mood);
    let ground = canvas.fill(&dart, light[2]);
    shade(&ground, SHADOW);
    ground.setShadowPath(Some(&dart));
    let along = |colours: &[_]| canvas.gradient(SQUARE, colours, (0.1, 0.1), (0.85, 0.85));

    let glass = canvas.group();
    glass.setFrame(rect(SQUARE));
    glass.addSublayer(&along(&light));
    if matches!(mood, Mood::Thinking | Mood::Working) {
        glass.addSublayer(&beam(canvas, runs(RUNS)));
    }
    cut(&glass, &canvas.fill(&dart, WHITE));

    let edge = canvas.stroke(&dart, WHITE.faded(0.55), 0.75);
    // It is white in the dart, and takes the colour of its tail behind it.
    let ray = along(&[WHITE, WHITE, WHITE, light[1].faded(0.95), light[3].faded(0.25)]);
    cut(&ray, &canvas.fill(&needle, WHITE));
    let mut parts: Vec<Retained<CALayer>> = vec![ground.into_super(), glass, edge.into_super(), ray.into_super()];
    if look.is_strong {
        let line = canvas.stroke(&dart, look.ink(), 1.5);
        parts.insert(3, line.into_super());
    }
    parts
}

/// The same light in the small one before words, which lies there. It is
/// calmer there, and half of the frames are enough.
pub(crate) fn light(canvas: Canvas, area: Rect) -> Retained<CALayer> {
    let by = area.w / SIDE;
    let calm = Loop {
        frames: 30.0,
        ..runs(2 * RUNS)
    };
    let beam = beam(canvas, calm);
    beam.setPosition(point(Point::new(area.w / 2.0, area.h / 2.0)));
    beam.setAffineTransform(posed(45.0, by));
    let light = canvas.group();
    light.setFrame(rect(area));
    light.addSublayer(&beam);
    let shape = laid(&mark(), Point::default(), Point::default(), 0.0, by);
    cut(&light, &canvas.fill(&shape, WHITE));
    light
}

fn runs(lasts: Duration) -> Loop {
    Loop::new("transform.translation.x", 24.0, -24.0, lasts)
}

/// A light that runs through it, from its tail to its tip, while it is busy.
fn beam(canvas: Canvas, runs: Loop) -> Retained<CALayer> {
    let light = [0.0, 0.9, 0.0].map(|share| WHITE.faded(share));
    let long = Size::new(SIDE * 0.6, SIDE * 2.0).around(MIDDLE);
    let beam = canvas.gradient(long, &light, (0.0, 0.5), (1.0, 0.5));
    runs.run(&beam, canvas);
    // Its own left is where the tip is.
    let along = canvas.group();
    along.setFrame(rect(SQUARE));
    along.addSublayer(&beam);
    along.setAffineTransform(turned(45.0));
    // Without motion it is not there at all.
    along.setHidden(canvas.look.is_still);
    along
}

/// It lives, also when nothing happens.
fn breathe(canvas: Canvas, figure: &CALayer, mood: Mood) {
    let half = Duration::from_millis(1800);
    let breath = Loop {
        waits: Duration::from_secs(2),
        times: breaths(mood),
        ..Loop::returning("transform.scale", 1.0, 1.04, half)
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

/// Without end while it has something to do. Else it falls asleep, also when
/// it listens: that can go on all day, and every movement on the screen is work
/// for the window server and for whoever watches it.
fn breaths(mood: Mood) -> Option<u32> {
    let is_busy = matches!(mood, Mood::Thinking | Mood::Working | Mood::Asking);
    (!is_busy).then_some(10)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Look;

    /// So one sees at once that the keys do something, and when to talk.
    #[test]
    fn it_wakes_before_its_light_comes_on() {
        let canvas = Canvas {
            look: Look::default(),
            scale: 2.0,
            still_at: None,
        };
        let large = |mood| Figure::new(canvas, mood).layer.affineTransform().a;
        assert!(large(Mood::Idle) < large(Mood::Waking));
        assert_eq!(large(Mood::Waking), large(Mood::Listening));
        let bright = |mood| canvas.look.halo(mood).map(|ink| ink.a);
        assert!(bright(Mood::Waking) < bright(Mood::Listening));
    }

    #[test]
    fn it_falls_asleep_when_it_has_nothing_to_do() {
        for mood in [
            Mood::Idle,
            Mood::Waking,
            Mood::Listening,
            Mood::Offline,
            Mood::StillOffline,
            Mood::Paused,
            Mood::Error,
            Mood::Done,
        ] {
            assert_eq!(breaths(mood), Some(10), "{mood:?}");
        }
        for mood in [Mood::Thinking, Mood::Working, Mood::Asking] {
            assert_eq!(breaths(mood), None, "{mood:?}");
        }
    }
}
