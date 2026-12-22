//! The companion on a display, with all that is around it.

use std::time::Instant;

use freefall_system::{Point, Rect};
use objc2::rc::Retained;
use objc2_quartz_core::{CAGradientLayer, CALayer};

use super::canvas::{Canvas, cover};
use super::figure::Figure;
use super::pill::{Button, Pill};
use super::place::{grown, point, posed, rect};
use super::ribbon::Ribbon;
use super::speech::Speech;
use super::swap::Leaving;
use crate::bubble::Bubble;
use crate::dart::{MIDDLE, TIP};
use crate::geometry::{Size, moved};
use crate::layout;
use crate::life::earliest;
use crate::mood::{Mood, State};
use crate::motion::Body;
use crate::scene::{Says, Scene};

/// How wide the light gets where it clicked, and when it is done.
const RIPPLE: f64 = 56.0;
const BURST: f64 = 96.0;

pub(crate) struct Companion {
    pub layer: Retained<CALayer>,
    canvas: Canvas,
    display: Rect,
    ribbon: Ribbon,
    ripple: Retained<CAGradientLayer>,
    burst: Retained<CAGradientLayer>,
    /// Holds the figure, and for a moment the one before.
    body: Retained<CALayer>,
    figure: Option<(Mood, Figure)>,
    speech: Option<(Said, Speech)>,
    pill: Option<(Shown, Pill, Rect)>,
    leaving: Leaving,
}

/// What of a bubble shows: since when it is there, and how many letters.
type Said = (Instant, usize);

/// What the pill shows. It is made again when that is something else.
#[derive(Debug, Clone, PartialEq)]
enum Shown {
    Mood(State),
    /// Since when it asks, the seconds left, and whether they stand still.
    Question(Instant, u64, bool),
}

impl Shown {
    /// Only its seconds are others.
    fn is_same_question(&self, other: &Shown) -> bool {
        matches!((self, other), (Shown::Question(this, ..), Shown::Question(that, ..)) if this == that)
    }

    fn of(says: &Says, now: Instant) -> Shown {
        match says {
            Says::Mood(state) => Shown::Mood(state.clone()),
            Says::Question(question) => Shown::Question(question.since, question.seconds(now), question.is_held()),
        }
    }
}

impl Companion {
    pub fn new(canvas: Canvas, display: Rect) -> Companion {
        let layer = canvas.group();
        cover(&layer, display);
        layer.setGeometryFlipped(true);
        let ribbon = Ribbon::new(canvas);
        let [ripple, burst] = [RIPPLE, BURST].map(|wide| pulse(canvas, wide));
        let body = canvas.group();
        layer.addSublayer(&ribbon.layer);
        layer.addSublayer(&ripple);
        layer.addSublayer(&burst);
        layer.addSublayer(&body);
        Companion {
            layer,
            canvas,
            display,
            ribbon,
            ripple,
            burst,
            body,
            figure: None,
            speech: None,
            pill: None,
            leaving: Leaving::default(),
        }
    }

    /// Returns when it looks different the next time by itself.
    pub fn show(&mut self, scene: &Scene, body: &Body, now: Instant) -> Option<Instant> {
        let is_shown = scene.shows_companion();
        let middle = body.pose.tip.moved(MIDDLE.x - TIP.x, MIDDLE.y - TIP.y);
        self.ribbon.show(&body.trail);
        show_pulse(&self.ripple, body.ripple);
        show_pulse(&self.burst, body.burst.map(|share| (middle, share)));
        self.show_figure(is_shown.then(|| scene.moods.at(now).mood), body, middle, now);
        let bubble = self.show_bubble(scene.speech(now), middle, now);
        let pill = self.show_pill(scene.says(now), middle, now);
        earliest([bubble, pill, scene.moods.changes(now), self.leaving.sweep(now)])
    }

    fn show_figure(&mut self, mood: Option<Mood>, body: &Body, middle: Point, now: Instant) {
        if self.figure.as_ref().map(|(mood, _)| *mood) != mood {
            let new = mood.map(|mood| (mood, Figure::new(self.canvas, mood)));
            let old = std::mem::replace(&mut self.figure, new);
            let [old, new] = [&old, &self.figure].map(|one| one.as_ref().map(|(_, figure)| &*figure.layer));
            self.leaving.swap(self.canvas, &self.body, old, new, now);
        }
        self.body.setPosition(point(middle.moved(body.shake, 0.0)));
        self.body.setAffineTransform(posed(body.pose.tilt, body.pose.scale));
        if let Some((_, figure)) = &self.figure {
            figure.hear(self.canvas, body.voice);
        }
    }

    fn show_bubble(&mut self, bubble: Option<&Bubble>, middle: Point, now: Instant) -> Option<Instant> {
        let said = bubble
            .map(|bubble| (bubble.since, bubble.typed(now)))
            .filter(|(_, letters)| *letters > 0);
        if self.speech.as_ref().map(|(said, _)| *said) != said {
            let new = said
                .zip(bubble)
                .map(|(said, bubble)| (said, Speech::new(self.canvas, bubble, said.1)));
            if let Some((_, new)) = &new {
                self.layer.addSublayer(&new.layer);
            }
            if let Some((_, old)) = std::mem::replace(&mut self.speech, new) {
                old.layer.removeFromSuperlayer();
            }
        }
        let bubble = bubble?;
        if let Some((_, speech)) = &mut self.speech {
            speech.place(self.canvas, middle, self.display, bubble.opacity(now));
        }
        bubble.changes(now)
    }

    fn show_pill(&mut self, says: Option<Says>, middle: Point, now: Instant) -> Option<Instant> {
        let shown = says.as_ref().map(|says| Shown::of(says, now));
        if self.pill.as_ref().map(|(shown, ..)| shown) != shown.as_ref() {
            let pill = says.as_ref().map(|says| match says {
                Says::Mood(state) => Pill::of_mood(self.canvas, state),
                Says::Question(question) => Pill::of_question(self.canvas, question, now),
            });
            let new = shown.zip(pill).map(|(shown, pill)| (shown, pill, Rect::default()));
            let old = std::mem::replace(&mut self.pill, new);
            match (&old, &self.pill) {
                (Some((this, old, _)), Some((that, new, _))) if this.is_same_question(that) => {
                    // SAFETY: a layer takes the place of another of its own.
                    unsafe { self.layer.replaceSublayer_with(&old.layer, &new.layer) };
                }
                (old, new) => {
                    let [old, new] = [old, new].map(|one| one.as_ref().map(|(_, pill, _)| &*pill.layer));
                    self.leaving.swap(self.canvas, &self.layer, old, new, now);
                }
            }
        }
        if let Some((_, pill, area)) = &mut self.pill {
            *area = layout::pill(pill.size, middle, self.display);
            pill.layer.setFrame(rect(*area));
        }
        match says {
            Some(Says::Question(question)) => question.changes(now),
            _ => None,
        }
    }

    /// Where the pill is.
    pub fn pill(&self) -> Option<Rect> {
        self.pill.as_ref().map(|(.., area)| *area)
    }

    /// What can be pressed on it, and where.
    pub fn buttons(&self) -> impl Iterator<Item = (Button, Rect)> {
        self.pill.iter().flat_map(|(_, pill, area)| {
            let there = move |(button, place): &(Button, Rect)| (*button, moved(*place, area.x, area.y));
            pill.buttons.iter().map(there)
        })
    }
}

/// A ring of light, as wide as it gets, around where it is placed.
fn pulse(canvas: Canvas, wide: f64) -> Retained<CAGradientLayer> {
    let [_, near, middle, far, _] = canvas.look.light(Mood::Done);
    let ring = [
        far.faded(0.0),
        far.faded(0.05),
        far.faded(0.20),
        middle.faded(0.55),
        near,
        near.faded(0.0),
    ];
    canvas.radial(Size::new(wide, wide).around(Point::default()), &ring)
}

/// How far it is, from 0 to 1: fast at first, and fainter all the time.
fn show_pulse(ring: &CAGradientLayer, state: Option<(Point, f64)>) {
    ring.setHidden(state.is_none());
    if let Some((at, share)) = state {
        ring.setPosition(point(at));
        ring.setAffineTransform(grown(1.0 - 0.85 * (1.0 - share).powi(3)));
        ring.setOpacity((1.0 - share * share) as f32);
    }
}
