//! The companion on a display, with all that is around it.

use std::time::Instant;

use freefall_system::{Point, Rect};
use objc2::rc::Retained;
use objc2_quartz_core::{CALayer, CAShapeLayer};

use super::canvas::{Canvas, cover};
use super::figure::{Figure, ring};
use super::outline::Outline;
use super::pill::{Button, Pill};
use super::place::{grown, point, posed, rect};
use super::speech::Speech;
use super::swap::Leaving;
use crate::brand::{MIDDLE, TIP};
use crate::bubble::Bubble;
use crate::flight::Dot;
use crate::geometry::{Size, moved};
use crate::layout;
use crate::life::earliest;
use crate::mood::{Mood, State};
use crate::motion::Body;
use crate::scene::{Says, Scene};

pub(crate) struct Companion {
    pub layer: Retained<CALayer>,
    canvas: Canvas,
    display: Rect,
    trail: Vec<Retained<CAShapeLayer>>,
    ripple: Retained<CAShapeLayer>,
    burst: Retained<CAShapeLayer>,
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
        let ripple = ring(canvas, canvas.look.orange(), 13.0, 2.0);
        let burst = ring(canvas, canvas.look.green(), 11.0, 2.0);
        let body = canvas.group();
        layer.addSublayer(&ripple);
        layer.addSublayer(&burst);
        layer.addSublayer(&body);
        Companion {
            layer,
            canvas,
            display,
            trail: Vec::new(),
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
        self.show_trail(&body.trail);
        let ripple = body
            .ripple
            .map(|(at, share)| (at, 0.4 + 1.2 * share, 0.7 * (1.0 - share)));
        show_ring(&self.ripple, ripple);
        let burst = body.burst.map(|share| (middle, 0.6 + 1.6 * share, 0.5 * (1.0 - share)));
        show_ring(&self.burst, burst);
        self.show_figure(is_shown.then(|| scene.moods.at(now).mood), body, middle, now);
        let bubble = self.show_bubble(scene.speech(now), middle, now);
        let pill = self.show_pill(scene.says(now), middle, now);
        earliest([bubble, pill, scene.moods.changes(now), self.leaving.sweep(now)])
    }

    fn show_trail(&mut self, dots: &[Dot]) {
        while self.trail.len() < dots.len() {
            let dot = Outline::new().oval(Size::new(1.0, 1.0).around(Point::new(0.0, 0.0)));
            let dot = self.canvas.fill(dot.path(), self.canvas.look.orange());
            self.layer.insertSublayer_atIndex(&dot, 0);
            self.trail.push(dot);
        }
        for (n, layer) in self.trail.iter().enumerate() {
            let dot = dots.get(n);
            layer.setHidden(dot.is_none());
            if let Some(dot) = dot {
                layer.setPosition(point(dot.at));
                layer.setAffineTransform(grown(dot.size));
                layer.setOpacity(dot.opacity as f32);
            }
        }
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

fn show_ring(ring: &CAShapeLayer, state: Option<(Point, f64, f64)>) {
    ring.setHidden(state.is_none());
    if let Some((at, scale, opacity)) = state {
        ring.setPosition(point(at));
        ring.setAffineTransform(grown(scale));
        ring.setOpacity(opacity as f32);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use freefall_protocol::Label;

    use super::*;
    use crate::choices::Choices;
    use crate::motion::Motion;
    use crate::stage::Stage;
    use crate::theme::Look;

    #[test]
    fn a_new_word_fades_in_while_the_old_one_goes() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let canvas = Canvas {
            look: Look::default(),
            scale: 2.0,
            still_at: None,
        };
        let mut companion = Companion::new(canvas, Rect::new(0.0, 0.0, 800.0, 600.0));
        let mut motion = Motion::default();
        let (mut stage, scene) = Stage::new(Choices::default(), start);
        // How many layers there are, and when they change next.
        let mut show = |ms: u64| {
            let scene = scene.borrow();
            let body = motion.step(&scene, Point::new(300.0, 300.0), false, at(ms));
            let next = companion.show(&scene, &body, at(ms));
            // SAFETY: nobody else changes them.
            let count = |layer: &CALayer| unsafe { layer.sublayers() }.unwrap().count();
            let layers = count(&companion.layer) + count(&companion.body);
            (layers, next.map(|next| (next - start).as_millis()))
        };
        stage.label(Label::Thinking, at(0));
        show(0);
        let (alone, next) = show(1000);
        assert_eq!(next, None, "its movements go on by themselves");

        stage.label(Label::Working, at(1000));
        assert_eq!(show(1000), (alone + 2, Some(1180)), "the old figure and the old pill");
        assert_eq!(show(1100), (alone + 2, Some(1180)));
        assert_eq!(show(1180), (alone, None));

        stage.ask("Press Send", Duration::from_secs(5), at(2000));
        show(2000);
        assert_eq!(show(2500), (alone, Some(3001)));
        assert_eq!(show(3001), (alone, Some(4001)), "its seconds do not fade");
    }
}
