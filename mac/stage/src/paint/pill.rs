//! The pill of the companion: what the agent does and a button that stops it,
//! or what it asks.

use std::time::{Duration, Instant};

use freefall_system::Rect;
use objc2::rc::Retained;
use objc2_foundation::{NSNumber, ns_string};
use objc2_quartz_core::{CABasicAnimation, CALayer, CAMediaTiming};

use super::canvas::Canvas;
use super::looping::{Loop, RUNS};
use super::outline::Outline;
use super::place::rect;
use super::words::{Style, Words};
use crate::geometry::Size;
use crate::layout::Row;
use crate::mood::{Mood, State};
use crate::question::Question;
use crate::theme::WHITE;

/// What the user can press on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Button {
    Stop,
    Yes,
    No,
}

/// Its places are from its own top left corner.
pub(crate) struct Pill {
    pub layer: Retained<CALayer>,
    pub size: Size,
    pub buttons: Vec<(Button, Rect)>,
}

/// The longest line on it.
const LONGEST: f64 = 360.0;

impl Pill {
    pub fn of_mood(canvas: Canvas, state: &State) -> Pill {
        let look = canvas.look;
        let words = Words::new(&state.words, Style::Label, look.ink());
        let mut row = Row::new(10.0, 26.0);
        let dot = row.put(Size::new(6.0, 6.0));
        row.skip(7.0);
        let text = row.put(words.line(LONGEST));
        row.skip(7.0);
        // Nothing is left to stop once it is done.
        let stop = (state.mood != Mood::Done).then(|| row.put(Size::new(18.0, 18.0)));
        row.skip(4.0);

        let layer = on_a_capsule(canvas, row.size());
        let dot = canvas.fill(Outline::new().oval(dot).path(), look.light(state.mood)[2]);
        if state.mood == Mood::Listening {
            Loop::returning("opacity", 1.0, 0.1, Duration::from_millis(600)).run(&dot, canvas);
        }
        layer.addSublayer(&dot);
        layer.addSublayer(&canvas.line(&words, text));
        if state.mood == Mood::Thinking {
            layer.addSublayer(&light(canvas, &state.words, text));
        }
        if let Some(stop) = stop {
            layer.addSublayer(&canvas.fill(Outline::new().oval(stop).path(), look.ink().faded(0.10)));
            let square = Outline::new().rounded(Size::new(7.0, 7.0).around(stop.center()), 1.5);
            layer.addSublayer(&canvas.fill(square.path(), look.ink()));
        }
        Pill {
            layer,
            size: row.size(),
            buttons: stop.map(|stop| (Button::Stop, stop)).into_iter().collect(),
        }
    }

    pub fn of_question(canvas: Canvas, question: &Question, now: Instant) -> Pill {
        let look = canvas.look;
        let label = |text: &str, ink| Words::new(text, Style::Label, ink);
        let words = label(&question.about, look.ink());
        let (no, yes) = (label("Cancel", look.ink()), label("Now", look.accent()));
        let button = |words: &Words| Size::new(words.line(LONGEST).w + 18.0, 22.0);
        let mut row = Row::new(6.0, 34.0);
        let ring = row.put(Size::new(22.0, 22.0));
        row.skip(8.0);
        let text = row.put(words.line(LONGEST));
        row.skip(8.0);
        let divider = row.put(Size::new(0.5, 18.0));
        row.skip(8.0);
        let on_no = row.put(button(&no));
        row.skip(8.0);
        let on_yes = row.put(button(&yes));
        row.skip(6.0);

        let layer = on_a_capsule(canvas, row.size());
        countdown(canvas, &layer, question, ring, now);
        layer.addSublayer(&canvas.line(&words, text));
        layer.addSublayer(&canvas.fill(Outline::new().rounded(divider, 0.0).path(), look.divider()));
        layer.addSublayer(&canvas.fill(Outline::new().rounded(on_no, 11.0).path(), look.ink().faded(0.07)));
        for (words, area) in [(no, on_no), (yes, on_yes)] {
            layer.addSublayer(&canvas.line(&words, words.line(LONGEST).around(area.center())));
        }
        Pill {
            layer,
            size: row.size(),
            buttons: vec![(Button::No, on_no), (Button::Yes, on_yes)],
        }
    }
}

fn on_a_capsule(canvas: Canvas, size: Size) -> Retained<CALayer> {
    let area = size.at(0.0, 0.0);
    let layer = canvas.group();
    layer.setFrame(rect(area));
    layer.addSublayer(&canvas.surface(&Outline::new().rounded(area, size.h / 2.0)));
    layer
}

/// A ring that empties, around the seconds that are left.
fn countdown(canvas: Canvas, layer: &CALayer, question: &Question, area: Rect, now: Instant) {
    let look = canvas.look;
    let ring = Outline::new().circle(area.center(), area.w / 2.0);
    let track = if question.is_held() {
        look.amber().faded(0.2)
    } else {
        look.ink().faded(0.12)
    };
    layer.addSublayer(&canvas.stroke(ring.path(), track, 2.2));
    let left = canvas.stroke(ring.path(), look.amber(), 2.2);
    let time = question.left(now).as_secs_f64();
    let share = time / question.lasts.as_secs_f64();
    left.setStrokeEnd(share);
    if !question.is_held() && canvas.still_at.is_none() {
        let empties = CABasicAnimation::animationWithKeyPath(Some(ns_string!("strokeEnd")));
        // SAFETY: the end of a stroke is a number.
        unsafe {
            empties.setFromValue(Some(&NSNumber::new_f64(share)));
            empties.setToValue(Some(&NSNumber::new_f64(0.0)));
        }
        empties.setDuration(time);
        left.addAnimation_forKey(&empties, None);
    }
    layer.addSublayer(&left);
    let seconds = Words::new(&question.seconds(now).to_string(), Style::Label, look.ink());
    layer.addSublayer(&canvas.line(&seconds, seconds.line(area.w).around(area.center())));
}

/// It passes over the word while the agent thinks.
fn light(canvas: Canvas, words: &str, area: Rect) -> Retained<CALayer> {
    let bright = canvas.line(&Words::new(words, Style::Label, canvas.look.accent()), area);
    let beam = [WHITE.faded(0.0), WHITE, WHITE.faded(0.0)];
    let beam = canvas.gradient(
        Rect::new(-area.w / 4.0, 0.0, area.w / 2.0, area.h),
        &beam,
        (0.0, 0.5),
        (1.0, 0.5),
    );
    Loop::new("transform.translation.x", 0.0, area.w, RUNS).run(&beam, canvas);
    // SAFETY: the mask belongs to nobody else.
    unsafe { bright.setMask(Some(&beam)) };
    // Without motion it is not there at all.
    bright.setHidden(canvas.look.is_still);
    bright.into_super()
}
