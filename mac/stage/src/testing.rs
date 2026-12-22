//! For tests: what is shown, as somebody who looks at the screen can tell it.

use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use freefall_system::{Display, Point, Rect};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_quartz_core::CALayer;

use crate::board::Mark;
use crate::motion::Motion;
use crate::overlay::Card;
use crate::paint::{Canvas, Companion, Drawings, Rings, at_once, picture, rect};
use crate::scene::{Says, Scene};
use crate::shape::Shape;
use crate::theme::Look;

/// What somebody who looks at the screen can tell, for tests.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Read {
    /// The words on the pill: those of the question while there is one.
    /// Empty: none.
    pub pill: String,
    /// All of it, also while its letters still come.
    pub bubble: Option<String>,
    /// What the question is about.
    pub asks: Option<String>,
    /// How many drawings there are.
    pub drawings: usize,
    /// Where the companion was sent.
    pub goes_to: Option<Point>,
    /// How loud the user speaks.
    pub voice: f64,
}

impl Scene {
    pub fn read(&self, now: Instant) -> Read {
        Read {
            pill: match self.says(now) {
                Some(Says::Mood(state)) => state.words,
                Some(Says::Question(question)) => question.about.clone(),
                None => String::new(),
            },
            bubble: self.speech(now).map(|bubble| bubble.text.clone()),
            asks: self.question.as_ref().map(|question| question.about.clone()),
            drawings: self.marks.iter().filter(|mark| !mark.life.is_gone(now)).count(),
            goes_to: self.trip.as_ref().and_then(|trip| trip.to),
            voice: self.voice,
        }
    }
}

/// A picture of what is over a gray desktop, made without a window.
#[derive(Debug, Clone, Copy)]
pub struct Shot {
    /// The part of the screens in it, as if that was a display.
    pub area: Rect,
    pub pointer: Point,
    pub is_dark: bool,
    /// Increase Contrast.
    pub is_strong: bool,
}

impl Shot {
    /// The bytes of a PNG, two pixels to a point.
    pub fn paint(&self, scene: &Scene, now: Instant) -> Vec<u8> {
        let canvas = Canvas {
            look: Look {
                is_dark: self.is_dark,
                is_strong: self.is_strong,
                is_still: false,
            },
            scale: 2.0,
            still_at: Some(Duration::from_millis(400)),
        };
        at_once(|| {
            let desk = canvas.desk(self.area);
            let body = Motion::default().step(scene, self.pointer, false, now);
            let display = Display {
                id: 1,
                area: self.area,
                scale: canvas.scale,
            };
            let cards = self.cards(canvas, scene);
            let places = cards.iter().map(|(number, area, _)| (*number, *area)).collect();
            let mut rings = Rings::new(canvas, display);
            rings.show(scene, now);
            desk.addSublayer(&rings.layer);
            let mut drawings = Drawings::new(canvas, display);
            drawings.show(scene, &places, now);
            let hovered = drawings.at(self.pointer, now);
            drawings.hover(hovered.map(|(number, _)| number));
            desk.addSublayer(&drawings.layer);
            for (_, _, card) in cards {
                desk.addSublayer(&card);
            }
            let mut companion = Companion::new(canvas, self.area);
            companion.show(scene, &body, now);
            desk.addSublayer(&companion.layer);
            picture(&desk, canvas.scale)
        })
    }

    /// The answers, whose windows are never shown.
    fn cards(&self, canvas: Canvas, scene: &Scene) -> Vec<(u64, Rect, Retained<CALayer>)> {
        let answer = |mark: &Arc<Mark>| match mark.drawing.shape {
            Shape::Answer(about) => {
                let main = MainThreadMarker::new().expect("AppKit makes a card only on the main thread");
                let card = Card::new(main, canvas, mark.number, &mark.drawing, Rc::new(|_| {}));
                let area = card.place(about, self.area);
                let layer = card.picture(main);
                // The desk counts from its bottom.
                let (x, y) = (area.x - self.area.x, self.area.bottom() - area.bottom());
                layer.setFrame(rect(Rect::new(x, y, area.w, area.h)));
                Some((mark.number, area, layer))
            }
            _ => None,
        };
        scene.marks.iter().filter_map(answer).collect()
    }
}

#[cfg(test)]
pub(crate) use lines::{drawn, line, line_on};

/// Lines of the agent, as the brain sends them.
#[cfg(test)]
mod lines {
    use std::collections::BTreeMap;
    use std::time::Instant;

    use freefall_lines::{Command, Elements, Parsed, parse_line};
    use freefall_system::testing::FakeDesk;
    use freefall_system::{Desk, Display, Mapping};
    use serde_json::json;

    use crate::choices::Choices;
    use crate::landing::Landing;
    use crate::scene::Scene;
    use crate::stage::Stage;

    fn read(text: &str, elements: Option<&Elements>) -> Command {
        match parse_line(text, Some(100_000), Some(100_000), 0, elements, false) {
            Some(Parsed::Command(line)) => line,
            other => panic!("{text}: {other:?}"),
        }
    }

    /// A line in the numbers of a picture.
    pub fn line(text: &str) -> Command {
        read(text, None)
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

    /// A line about an element, written without its name: `box "Save"`.
    pub fn line_on(text: &str) -> Command {
        let (verb, rest) = text.split_once(' ').unwrap_or((text, ""));
        let (verb, rest) = match (verb, rest.split_once(' ')) {
            ("step", Some((number, rest))) => (format!("step {number}"), rest),
            ("step", None) => (format!("step {rest}"), ""),
            _ => (verb.to_string(), rest),
        };
        let words = match verb.as_str() {
            "label" | "card" | "answer" if rest.is_empty() => "\"x\"",
            _ => rest,
        };
        let elements = Elements {
            table: json!("t1"),
            items: BTreeMap::from([(1, json!({"role": "AXButton", "label": "Save"}))]),
        };
        read(format!("{verb} #1 {words}").trim(), Some(&elements))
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
        stage.answered(true, at(2));
        let answered = read(2);
        assert_eq!((answered.pill.as_str(), answered.asks), ("Working", None));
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
        assert_eq!(scene.borrow().read(start), Read::default());
        stage.ask("Press Send", Duration::from_secs(5), start);
        assert_eq!(scene.borrow().read(start).pill, "Press Send");
    }
}
