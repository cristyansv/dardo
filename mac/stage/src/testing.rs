//! For tests: what is shown, as somebody who looks at the screen can tell it.

use std::rc::Rc;
use std::time::{Duration, Instant};

use freefall_protocol::brain::PlanUpdated;
use freefall_system::{Display, Point, Rect};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_core_foundation::CGRect;
use objc2_quartz_core::CALayer;

use crate::answer::plain;
use crate::board::Mark;
use crate::choices::TextSize;
use crate::colour::{self, Colour};
use crate::keys::Keys;
use crate::layout::places;
use crate::list::{List, Part};
use crate::motion::Motion;
use crate::overlay::{Card, Checklist};
use crate::paint::{self, Canvas, Companion, Drawings, ICON, Rings, at_once, cover, picture, point, rect};
use crate::scene::Scene;
use crate::shape::Shape;
use crate::taken::Taken;
use crate::theme::Look;
use crate::underline::grown;

/// A list as the brain sends it. `+`: the user asked for that part while the
/// agent was at something else.
pub fn to_do(steps: &[&str], done: usize) -> PlanUpdated {
    let added = steps.iter().enumerate().filter(|(_, step)| step.starts_with('+'));
    PlanUpdated {
        added: added.map(|(place, _)| place).collect(),
        steps: steps.iter().map(|step| step.trim_start_matches('+').into()).collect(),
        done,
    }
}

/// How well two colours can be told apart, from 1 to 21, as WCAG counts it.
pub fn contrast(this: u32, that: u32) -> f64 {
    colour::contrast(Colour::hex(this), Colour::hex(that))
}

/// What somebody who looks at the screen can tell, for tests.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Read {
    /// What it is doing, in a word, or what the question is about. Empty:
    /// nothing.
    pub pill: String,
    /// All of it, also while its letters still come.
    pub bubble: Option<String>,
    /// The keys that are seen in it, in place of what they are called.
    pub keys: Option<Keys>,
    /// What the user can do next, also while something else is said.
    pub hint: Option<String>,
    /// What the question is about.
    pub asks: Option<String>,
    /// What it does by itself after a while, and how to stop that.
    pub notice: Option<(String, String)>,
    /// How long the question or the notice waits still.
    pub left: Option<Duration>,
    /// There is a sign that there is no internet.
    pub is_offline: bool,
    /// The parts of what the agent does, and how many are done.
    pub plan: Option<(Vec<String>, usize)>,
    /// What the user can say to try what is new, below its title, and whether
    /// they have.
    pub whats_new: Option<Vec<(String, bool)>>,
    /// How many drawings there are.
    pub drawings: usize,
    /// What did not work, and what was tried for it, a line for each.
    pub failed: Option<String>,
    /// Where the companion was sent.
    pub goes_to: Option<Point>,
    /// How loud the user speaks.
    pub voice: f64,
    /// How large the letters are.
    pub text_size: TextSize,
}

impl Scene {
    pub fn read(&self, now: Instant) -> Read {
        Read {
            pill: match &self.question {
                Some(question) => question.about.clone(),
                None if self.shows_companion() => self.moods.at(now).words,
                None => String::new(),
            },
            bubble: self.speech(now).map(|bubble| bubble.text.clone()),
            keys: (self.speech(now))
                .and_then(|bubble| bubble.named.as_ref())
                .map(|named| named.keys.clone()),
            hint: self.hint.as_ref().map(|hint| hint.bubble.text.clone()),
            asks: self.question.as_ref().map(|question| question.about.clone()),
            notice: (self.notice.as_ref()).map(|notice| (notice.about.clone(), notice.stops.clone())),
            left: self.wait().map(|wait| wait.left(now)),
            is_offline: self.offline().is_some(),
            plan: self.plan.as_ref().and_then(|plan| plan.list(now)).map(|list| {
                let lines = lines(&list);
                let done = lines.iter().filter(|(_, is_done)| *is_done).count();
                (lines.into_iter().map(|(says, _)| says).collect(), done)
            }),
            whats_new: self
                .to_try
                .as_ref()
                .and_then(|new| new.list(now))
                .map(|list| lines(&list)),
            drawings: self.marks.iter().filter(|mark| !mark.life.is_gone(now)).count(),
            failed: (self.card(now).filter(|mark| mark.drawing.shape == Shape::Failure))
                .map(|mark| plain(&mark.drawing.words)),
            goes_to: self.place(now).or_else(|| self.trip.as_ref().and_then(|trip| trip.to)),
            voice: self.voice,
            text_size: self.choices.text_size,
        }
    }
}

/// Each line of it, and whether that is done.
fn lines(list: &List) -> Vec<(String, bool)> {
    let lines = list.steps.iter().filter(|step| step.part != Part::Title);
    lines
        .map(|step| (step.says.to_owned(), step.part == Part::Done))
        .collect()
}

/// The app's icon, so many pixels wide: the bytes of a PNG.
pub fn icon(pixels: u32) -> Vec<u8> {
    let scale = f64::from(pixels) / ICON.w;
    let canvas = Canvas {
        look: Look::default(),
        scale,
        still_at: Some(Duration::ZERO),
    };
    at_once(|| picture(&paint::icon(canvas, pixels <= 32), scale))
}

/// The logo, so many pixels to each of its points: the bytes of a PNG.
pub fn logo(is_dark: bool, scale: f64) -> Vec<u8> {
    let canvas = Canvas {
        look: Look {
            is_dark,
            ..Look::default()
        },
        scale,
        still_at: Some(Duration::ZERO),
    };
    at_once(|| picture(&paint::logo(canvas), scale))
}

/// A picture of what is over a wallpaper, made without a window.
#[derive(Debug, Clone, Copy)]
pub struct Shot {
    /// The part of the screens in it, as if that was a display.
    pub area: Rect,
    pub pointer: Point,
    pub is_dark: bool,
    /// Increase Contrast.
    pub is_strong: bool,
    /// Pixels to a point.
    pub scale: f64,
    /// So many points of a long answer are above what shows of it.
    pub scrolled: f64,
    /// Else it is clear, to lay it on another one.
    pub has_desk: bool,
}

impl Shot {
    /// The bytes of a PNG.
    pub fn paint(&self, scene: &Scene, now: Instant) -> Vec<u8> {
        let canvas = Canvas {
            look: Look {
                is_dark: self.is_dark,
                is_strong: self.is_strong,
                text_size: scene.choices.text_size,
                ..Look::default()
            },
            scale: self.scale,
            still_at: Some(Duration::from_millis(400)),
        };
        at_once(|| {
            let desk = canvas.desk(self.area, self.has_desk);
            let body = Motion::default().step(scene, self.pointer, false, now);
            let display = Display {
                id: 1,
                area: self.area,
                scale: canvas.scale,
            };
            let mut rings = Rings::new(canvas, display);
            rings.show(scene, now);
            desk.addSublayer(&rings.layer);
            let mut drawings = Drawings::new(canvas, display);
            drawings.arrange(scene, None, now);
            let mut taken = drawings.taken();
            let list = self.list(canvas, scene, &taken, now);
            taken.list = list.as_ref().map(|(area, _)| *area);
            let card = self.card(canvas, scene, &taken, now);
            drawings.show(scene, card.as_ref().map(|(number, area, _)| (*number, *area)), now);
            let hovered = drawings.at(self.pointer, now);
            drawings.hover(hovered.map(|(number, _)| number));
            desk.addSublayer(&drawings.layer);
            let list = list.into_iter().flat_map(|(_, list)| list);
            for card in list.chain(card.map(|(_, _, card)| card)) {
                desk.addSublayer(&card);
            }
            let mut companion = Companion::new(canvas, self.area);
            companion.show(scene, &body, now);
            desk.addSublayer(&companion.layer);
            picture(&desk, canvas.scale)
        })
    }

    /// The answer, whose window is never shown: its number, and where it is.
    fn card(
        &self,
        canvas: Canvas,
        scene: &Scene,
        taken: &Taken,
        now: Instant,
    ) -> Option<(u64, Rect, Retained<CALayer>)> {
        let mark = scene.card(now)?;
        let Mark { number, drawing, .. } = &**mark;
        let main = MainThreadMarker::new().expect("AppKit makes a card only on the main thread");
        let card = Card::new(main, canvas, *number, drawing, self.area, Rc::new(|_| {}));
        let area = card.place(drawing.shape.bounds(), self.area, taken);
        // One sees the buttons of a card that the pointer is on.
        if area.contains(self.pointer) {
            card.buttons.show(1.0);
        }
        card.underline(grown(mark.life.seen_with(canvas.look).arrived(), now));
        let layer = card.picture(main, canvas, self.scrolled);
        layer.setFrame(self.on_desk(area));
        Some((*number, area, layer))
    }

    /// The list, whose window is never shown: where it is, what is around it, and
    /// itself.
    fn list(
        &self,
        canvas: Canvas,
        scene: &Scene,
        taken: &Taken,
        now: Instant,
    ) -> Option<(Rect, [Retained<CALayer>; 2])> {
        let list = scene.list(now)?;
        let life = list.life;
        let main = MainThreadMarker::new().expect("AppKit makes a card only on the main thread");
        let mut card = Checklist::new(main, canvas, &list, self.area, Rc::new(|_| {}));
        card.show(&list, now);
        let area = taken.best(places(card.plate.size, self.area, None))?;
        if area.contains(self.pointer) {
            card.point();
        }
        let layer = card.picture(main, canvas);
        layer.setFrame(self.on_desk(area));
        let around = card.plate.around(canvas);
        around.layer.setPosition(point(Point::new(area.x, area.y)));
        let on = canvas.group();
        cover(&on, self.area);
        on.setGeometryFlipped(true);
        on.addSublayer(&around.layer);
        for layer in [&on, &layer] {
            layer.setOpacity(life.opacity(now) as f32);
        }
        Some((area, [on, layer]))
    }

    /// The desk counts from its bottom.
    fn on_desk(&self, area: Rect) -> CGRect {
        let (x, y) = (area.x - self.area.x, self.area.bottom() - area.bottom());
        rect(Rect::new(x, y, area.w, area.h))
    }
}

#[cfg(test)]
pub(crate) use lines::{drawing, drawn, line};

/// Lines of the agent, as the brain sends them.
#[cfg(test)]
mod lines {
    use std::time::Instant;

    use freefall_lines::testing::{element, line_on};
    use freefall_lines::{Command, Verb, drawing};
    use freefall_system::testing::FakeDesk;
    use freefall_system::{Desk, Display, Mapping};

    use crate::choices::Choices;
    use crate::landing::Landing;
    use crate::scene::Scene;
    use crate::stage::Stage;

    /// A line in the numbers of a picture, or about `#1`, which is a button.
    pub fn line(text: &str) -> Command {
        line_on(text, &element("AXButton", "Save"))
    }

    pub fn drawing(text: &str) -> drawing::Drawing {
        match line(text).verb {
            Verb::Draw(drawing) => drawing,
            other => panic!("{text} draws nothing: {other:?}"),
        }
    }

    /// All of them drawn at once on the first display, in its points.
    pub fn drawn(lines: &[&str], now: Instant) -> (Scene, Display) {
        let desk = FakeDesk::new();
        let display = desk.displays()[0];
        let picture = Mapping {
            width: display.area.w as u32,
            height: display.area.h as u32,
            display: display.id,
            area: display.area,
        };
        let (mut stage, scene) = Stage::new(Choices::default(), now);
        for text in lines {
            let landing = Landing::find(&desk, &line(text), Some(picture), None, None, |_| Vec::new());
            stage.draw(landing, now).unwrap();
        }
        let scene = scene.borrow().clone();
        (scene, display)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use freefall_protocol::Label;

    use super::*;
    use crate::choices::Choices;
    use crate::stage::Stage;

    #[test]
    fn it_tells_what_is_on_the_screen() {
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let (mut stage, scene) = Stage::new(Choices::default(), start);
        let read = |seconds: u64| scene.borrow().read(at(seconds));
        assert_eq!(read(0), Read::default());

        stage.label(Label::Working, at(0));
        stage.say("Opening it.", at(0));
        stage.fly(Point::new(3.0, 4.0), at(0));
        stage.level(0.5);
        let working = Read {
            pill: "Working".into(),
            bubble: Some("Opening it.".into()),
            goes_to: Some(Point::new(3.0, 4.0)),
            voice: 0.5,
            ..Read::default()
        };
        assert_eq!(read(0), working);
        assert_eq!(read(60).bubble, None, "it is gone by then");

        stage.ask("Press Send", Duration::from_secs(5), at(1));
        let asked = read(1);
        assert_eq!(
            (asked.pill.as_str(), asked.asks.as_deref()),
            ("Press Send", Some("Press Send"))
        );
        stage.notice(
            "Send “Hi” to Ana",
            "Say “cancel” to stop",
            Duration::from_secs(3),
            at(2),
        );
        let told = Some(("Send “Hi” to Ana".to_owned(), "Say “cancel” to stop".to_owned()));
        assert_eq!((read(2).asks, read(2).notice), (None, told));
        assert_eq!(read(4).left, Some(Duration::from_secs(1)));
        stage.answered(true, at(2));
        let answered = read(2);
        assert_eq!((answered.pill.as_str(), answered.notice), ("Working", None));
    }

    #[test]
    fn a_hidden_companion_says_nothing_but_its_question() {
        let start = Instant::now();
        let hidden = Choices {
            companion: false,
            ..Choices::default()
        };
        let (mut stage, scene) = Stage::new(hidden, start);
        stage.label(Label::Working, start);
        stage.say("Opening it.", start);
        stage.offline(Some("No internet"), start);
        assert_eq!(scene.borrow().read(start), Read::default());
        stage.ask("Press Send", Duration::from_secs(5), start);
        let asked = scene.borrow().read(start);
        assert_eq!((asked.pill.as_str(), asked.is_offline), ("Press Send", true));
    }
}
