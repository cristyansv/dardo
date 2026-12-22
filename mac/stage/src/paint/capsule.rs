//! The sheet of glass by the companion. What is on it changes, and the glass
//! goes from the size of the one to that of the other. All of it is as large
//! as the user wants to read it.

use std::time::{Duration, Instant};

use freefall_system::{Point, Rect};
use objc2::rc::Retained;
use objc2_quartz_core::CALayer;

use super::asking::{Asking, Button};
use super::canvas::Canvas;
use super::glass::{Glass, Pane};
use super::place::{grown, rect};
use super::speech::Speech;
use super::swap::{Layered, Leaving};
use super::telling::Telling;
use crate::bubble::Bubble;
use crate::geometry::{Size, between, larger, moved};
use crate::layout::{self, ROUND};
use crate::life::{Presence, earliest, ease_out, share};
use crate::scene::Says;

/// From one size to another.
const GLIDES: Duration = Duration::from_millis(220);

pub(crate) struct Capsule {
    pub layer: Retained<CALayer>,
    canvas: Canvas,
    glass: Glass,
    /// Makes what is on the glass larger. Its sizes are those from before that.
    zoomed: Retained<CALayer>,
    shown: Option<Shown>,
    leaving: Leaving<On>,
    presence: Presence,
    size: Size,
    /// How large it was when what is on it came, and when that was.
    before: Option<(Size, Instant)>,
    area: Rect,
}

struct Shown {
    /// When it came up, and since when it is as it is.
    up: Instant,
    since: Instant,
    on: On,
}

enum On {
    Speech(Speech),
    Question(Asking),
    Notice(Telling),
}

impl Layered for On {
    fn layer(&self) -> &CALayer {
        match self {
            On::Speech(speech) => &speech.layer,
            On::Question(asking) => &asking.layer,
            On::Notice(telling) => &telling.layer,
        }
    }
}

impl On {
    fn fit(&self, size: Size, round: f64) {
        match self {
            On::Speech(speech) => speech.fit(size, round),
            On::Question(asking) => asking.fit(size, round),
            On::Notice(telling) => telling.fit(size, round),
        }
    }
}

impl Capsule {
    pub fn new(canvas: Canvas) -> Capsule {
        let layer = canvas.group();
        let glass = Glass::new(canvas, canvas.look.glass());
        let zoomed = canvas.group();
        zoomed.setAffineTransform(grown(canvas.zoom()));
        layer.addSublayer(&glass.layer);
        layer.addSublayer(&zoomed);
        Capsule {
            layer,
            canvas,
            glass,
            zoomed,
            shown: None,
            leaving: Leaving::default(),
            presence: Presence::default(),
            size: Size::new(0.0, 0.0),
            before: None,
            area: Rect::default(),
        }
    }

    /// By the companion, whose middle is there. Returns when it looks
    /// different the next time by itself.
    pub fn show(&mut self, says: Option<&Says>, middle: Point, display: Rect, now: Instant) -> Option<Instant> {
        if self.canvas.still_at.is_some() {
            self.presence = Presence::at_once(says.is_some());
        }
        self.presence.be(says.is_some(), now);
        let zoom = self.canvas.zoom();
        let opacity = self.presence.opacity(now);
        self.layer.setHidden(opacity == 0.0);
        self.layer.setOpacity(opacity as f32);
        if let Some(says) = says {
            self.put(says, layout::is_left(middle, display, zoom), now);
        } else if opacity == 0.0
            && let Some(old) = self.shown.take()
        {
            old.on.layer().removeFromSuperlayer();
            self.before = None;
        }
        let next = says.and_then(|says| self.fill(says, now));
        let size = self.size.times(zoom);
        self.area = self.canvas.sharp(layout::capsule(size, middle, display, zoom));
        self.layer.setFrame(rect(self.area));
        earliest([next, self.presence.changes(now), self.leaving.sweep(now)])
    }

    /// Something else on the glass, if that is not there already.
    fn put(&mut self, says: &Says, is_left: bool, now: Instant) {
        let (up, since) = match says {
            Says::Bubble(bubble) => (bubble.up, bubble.since),
            Says::Question(question) => (question.wait.since, question.wait.since),
            Says::Notice(notice) => (notice.wait.since, notice.wait.since),
        };
        let same = self.shown.as_ref().filter(|shown| shown.up == up);
        if same.is_some_and(|shown| shown.since == since) {
            return;
        }
        let goes_on = same.is_some();
        let before = same.and_then(|shown| match &shown.on {
            On::Speech(speech) => Some(speech),
            _ => None,
        });
        let canvas = self.canvas.zoomed();
        let on = match says {
            Says::Bubble(bubble) => On::Speech(Speech::new(canvas, bubble, before)),
            Says::Question(question) => On::Question(Asking::new(canvas, question, is_left)),
            Says::Notice(notice) => On::Notice(Telling::new(canvas, notice, is_left)),
        };
        self.zoomed.addSublayer(on.layer());
        // It has not been there before.
        on.fit(self.size, ROUND.min(self.size.h / 2.0));
        if let Some(old) = self.shown.replace(Shown { up, since, on }) {
            self.before = Some((self.size, now));
            if goes_on {
                old.on.layer().removeFromSuperlayer();
            } else {
                self.leaving.leave(self.canvas, old.on, now);
            }
        }
    }

    fn fill(&mut self, says: &Says, now: Instant) -> Option<Instant> {
        let is_still = self.canvas.look.is_still;
        let glides = |before: &Option<(Size, Instant)>| match before {
            Some((_, since)) if !is_still => share(*since, GLIDES, now),
            _ => 1.0,
        };
        let way = glides(&self.before);
        let come = |bubble: &Bubble| if is_still { 1.0 } else { bubble.come(now) };
        let shown = self.shown.as_mut()?;
        let (goal, next) = match (&shown.on, says) {
            (On::Speech(speech), Says::Bubble(bubble)) => {
                // Where something else was, the glass does not close first.
                let goes_on = self.before.is_none() || bubble.known > 0;
                let come = if goes_on { come(bubble) } else { 1.0 };
                (speech.size(come), bubble.changes(now))
            }
            (On::Question(asking), _) => (asking.size, None),
            (On::Notice(telling), _) => (telling.size, None),
            _ => return None,
        };
        let size = match self.before {
            Some((from, _)) => between(from, goal, ease_out(way)),
            None => goal,
        };
        let canvas = self.canvas.zoomed();
        let size = Size::new(canvas.pixel(size.w), canvas.pixel(size.h));
        if self.size != size {
            self.size = size;
            let round = ROUND.min(size.h / 2.0);
            self.glass.fit(size.times(canvas.zoom()), round * canvas.zoom());
            shown.on.fit(size, round);
            // No word of the one before hangs in the air beside it.
            self.leaving.all().for_each(|old| old.fit(size, round));
        }
        let mut counts = None;
        match (&mut shown.on, says) {
            (On::Speech(speech), Says::Bubble(bubble)) => speech.show(bubble, come(bubble), now),
            (On::Question(asking), Says::Question(question)) => asking.show(question, now),
            (On::Notice(telling), Says::Notice(notice)) => counts = telling.show(notice, now),
            _ => return None,
        }
        earliest([next, counts, (way < 1.0).then_some(now)])
    }

    /// Where the screen is seen through it.
    pub fn pane(&self) -> Option<Pane> {
        self.shown.as_ref().map(|_| Pane {
            area: self.area,
            round: (ROUND * self.canvas.zoom()).min(self.area.h / 2.0),
            opacity: f64::from(self.layer.opacity()),
        })
    }

    /// The answers to a question, and where they are.
    pub fn buttons(&self) -> impl Iterator<Item = (Button, Rect)> {
        let buttons = match &self.shown {
            Some(Shown {
                on: On::Question(asking),
                ..
            }) => asking.buttons.as_slice(),
            _ => &[],
        };
        let there = |(button, place): &(Button, Rect)| {
            let place = larger(*place, self.canvas.zoom());
            (*button, moved(place, self.area.x, self.area.y))
        };
        buttons.iter().map(there)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::choices::{Choices, TextSize};
    use crate::layout::LINE;
    use crate::scene::Scene;
    use crate::stage::Stage;
    use crate::theme::Look;

    struct World {
        stage: Stage,
        scene: tokio::sync::watch::Receiver<Scene>,
        capsule: Capsule,
        start: Instant,
    }

    impl World {
        fn new(look: Look) -> World {
            let start = Instant::now();
            let (stage, scene) = Stage::new(Choices::default(), start);
            let canvas = Canvas {
                look,
                scale: 2.0,
                still_at: None,
            };
            World {
                stage,
                scene,
                capsule: Capsule::new(canvas),
                start,
            }
        }

        fn at(&self, ms: u64) -> Instant {
            self.start + Duration::from_millis(ms)
        }

        /// How large it is then, and when it is different the next time.
        fn show(&mut self, ms: u64) -> (Size, Option<u128>) {
            let now = self.at(ms);
            let scene = self.scene.borrow();
            let display = Rect::new(0.0, 0.0, 1200.0, 800.0);
            let says = scene.says(now);
            let next = self.capsule.show(says.as_ref(), Point::new(300.0, 300.0), display, now);
            (self.capsule.size, next.map(|next| (next - self.start).as_millis()))
        }
    }

    #[test]
    fn it_grows_with_its_letters() {
        let mut world = World::new(Look::default());
        world.stage.say("Opening the budget", world.at(0));
        assert_eq!(world.show(0), (Size::new(LINE, LINE), Some(0)), "a drop of glass");
        let (half, _) = world.show(126);
        let (all, _) = world.show(252);
        assert!(half.w > LINE && half.w < all.w && half.h == LINE, "{half:?} {all:?}");
        assert_eq!(world.show(752), (all, Some(4332)), "it waits to be read");
        assert_eq!(world.show(4332), (all, Some(4332)), "and fades");
        assert_eq!(world.show(4600), (all, None));
        assert_eq!(world.capsule.pane(), None);
    }

    #[test]
    fn words_that_go_on_make_no_jump() {
        let mut world = World::new(Look::default());
        world.stage.transcript("open the", world.at(0));
        let (before, _) = world.show(400);
        world.stage.transcript("open the budget and send it", world.at(400));
        assert_eq!(world.show(400).0, before);
        assert!(world.show(460).0.w > before.w);
    }

    #[test]
    fn it_goes_from_the_size_of_one_to_that_of_the_other() {
        let mut world = World::new(Look::default());
        world
            .stage
            .transcript("open the budget and send it to Ana", world.at(0));
        let (heard, _) = world.show(1000);
        world.stage.ask("Press Send", Duration::from_secs(5), world.at(1000));
        assert_eq!(world.show(1000).0, heard);
        let (way, next) = world.show(1100);
        let (question, _) = world.show(1220);
        assert!(way.w < heard.w && way.w > question.w, "{heard:?} {way:?} {question:?}");
        assert_eq!(next, Some(1100));
        assert_eq!(world.show(2000), (question, None));
    }

    #[test]
    fn what_goes_by_itself_has_nothing_to_press() {
        let mut world = World::new(Look::default());
        world.stage.ask("Press Send", Duration::from_secs(5), world.at(0));
        world.show(0);
        world.stage.notice(
            "Send “Hi” to Ana",
            "Say “cancel” to stop",
            Duration::from_secs(3),
            world.at(1000),
        );
        world.show(1000);
        let (size, next) = world.show(1300);
        assert!(size.h > LINE + 24.0, "two lines: {size:?}");
        assert_eq!(next, Some(2000), "its light runs out by itself, and its seconds do not");
        assert_eq!(world.capsule.buttons().count(), 0);
        assert!(world.capsule.pane().is_some());
    }

    #[test]
    fn nothing_is_left_of_what_was_there_before() {
        let mut world = World::new(Look::default());
        // SAFETY: nobody else changes them.
        let layers = |world: &World| unsafe { world.capsule.zoomed.sublayers() }.map_or(0, |all| all.count());
        world.stage.say("Opening the budget", world.at(0));
        world.show(0);
        world.show(1000);
        assert_eq!(layers(&world), 1, "the words");
        world.show(4400);
        world.show(4600);
        assert_eq!(layers(&world), 0, "they have faded");
        world.stage.transcript("send it", world.at(5000));
        world.show(5000);
        world.show(5400);
        world.stage.ask("Press Send", Duration::from_secs(5), world.at(6000));
        world.show(6000);
        assert_eq!(layers(&world), 2, "one goes while the other comes");
        world.show(6300);
        assert_eq!(layers(&world), 1, "it is gone");
    }

    #[test]
    fn what_goes_is_cut_off_where_the_glass_ends() {
        let mut world = World::new(Look::default());
        let heard = "what time does the next train to Valencia leave";
        world.stage.transcript(heard, world.at(0));
        let (long, _) = world.show(1000);
        world.stage.say("At 18:42", world.at(1000));
        world.show(1000);
        let (glass, _) = world.show(1060);
        assert!(glass.w < long.w);
        let seen: Vec<_> = world
            .capsule
            .leaving
            .all()
            .map(|old| old.layer().frame().size)
            .collect();
        let seen: Vec<_> = seen.iter().map(|size| Size::new(size.width, size.height)).collect();
        assert_eq!(seen, [glass]);
        world.show(1100);
        assert_eq!(world.capsule.leaving.all().count(), 0, "the new words need the room");
    }

    #[test]
    fn a_long_text_is_no_higher_than_what_is_read_of_it() {
        let mut world = World::new(Look::default());
        let text = "and then one more thing about the budget ".repeat(20);
        world.stage.typing(&text, world.at(0));
        assert!(world.show(100).0.h > LINE);
        assert_eq!(world.show(2000).0.h, LINE + 2.0 * 24.0, "three lines");
        world.stage.say(&text, world.at(2000));
        world.show(2000);
        assert_eq!(world.show(3000).0.h, 24.0 + 7.0 * 21.0, "seven smaller ones");
    }

    #[test]
    fn what_is_larger_has_the_same_words_on_each_line() {
        let text = "and then one more thing about the budget ".repeat(4);
        let area = |text_size: TextSize, tell: &dyn Fn(&mut World)| {
            let mut world = World::new(Look {
                text_size,
                ..Look::default()
            });
            tell(&mut world);
            world.show(0);
            world.show(1000);
            let buttons: Vec<_> = world.capsule.buttons().map(|(_, area)| area).collect();
            (world.capsule.pane().unwrap().area, buttons)
        };
        let says = |world: &mut World| world.stage.say(&text, world.at(0));
        let asks = |world: &mut World| world.stage.ask("Press Send", Duration::from_secs(5), world.at(0));
        let tells = |world: &mut World| {
            let stops = "Say “cancel” to stop";
            world
                .stage
                .notice("Send “Hi” to Ana", stops, Duration::from_secs(3), world.at(0));
        };
        for tell in [&says as &dyn Fn(&mut World), &asks, &tells] {
            let (usual, buttons) = area(TextSize::Standard, tell);
            for size in [TextSize::Large, TextSize::ExtraLarge] {
                let (larger, pressed) = area(size, tell);
                let by = size.factor();
                // Each line may move by half a pixel, to be sharp.
                let is_as = |this: f64, that: f64| (this - that * by).abs() <= 2.0;
                assert!(
                    is_as(larger.w, usual.w) && is_as(larger.h, usual.h),
                    "{usual:?} {larger:?}"
                );
                assert_eq!(pressed.len(), buttons.len());
                for (this, that) in pressed.iter().zip(&buttons) {
                    assert!(is_as(this.w, that.w) && is_as(this.h, that.h), "{that:?} {this:?}");
                    assert_eq!(larger.with(*this), larger, "it is on the glass");
                }
            }
        }
    }

    #[test]
    fn without_motion_all_of_it_is_there_at_once() {
        let mut world = World::new(Look {
            is_still: true,
            ..Look::default()
        });
        world.stage.say("Opening the budget", world.at(0));
        let (first, _) = world.show(0);
        assert_eq!(first, world.show(1000).0);
        world.stage.ask("Press Send", Duration::from_secs(5), world.at(1000));
        let (question, _) = world.show(1000);
        assert_eq!(question, world.show(2000).0);
    }
}
