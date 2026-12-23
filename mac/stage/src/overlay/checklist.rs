//! The card of a list: a line for each part of it. What waits for the end of
//! something short is only as wide as its words.

use std::iter::{once, repeat};
use std::rc::Rc;
use std::time::Instant;

use freefall_system::Rect;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSAccessibility, NSAccessibilityStaticTextRole};
use objc2_foundation::NSString;
#[cfg(any(test, feature = "testing"))]
use objc2_quartz_core::CALayer;

use super::button::{Button, HEIGHT};
use super::buttons::Buttons;
use super::card::{SIDE, TOP};
#[cfg(any(test, feature = "testing"))]
use super::pictured::{pictured, windowed};
use super::plate::Plate;
use crate::announcer::said;
use crate::brand::NAME;
use crate::geometry::{Size, moved, side};
use crate::layout::{CARD, WIDE, room};
use crate::lettering::BODY;
use crate::life::Presence;
use crate::list::{List, Step};
use crate::paint::{Canvas, Entry, SIGN, is_from_right, rect};
use crate::sheet::Sheet;
use crate::theme::Look;
use crate::touch::Touch;

/// How the parts of a list are laid out.
struct Form {
    /// The first one is so far from the top, and as much is under the last one.
    above: f64,
    /// From one part to the next.
    between: f64,
    /// Before the signs, and after the words.
    before: f64,
    after: f64,
    round: f64,
}

/// The first line is beside the button that closes it.
const LIST: Form = Form {
    above: CARD - BODY.pitch / 2.0,
    between: 7.0,
    before: SIDE,
    after: SIDE,
    round: CARD,
};
/// Of what waits for the end of something short. One part of it is as high as
/// its two round ends.
const SHORT: Form = Form {
    above: SHORT_ROUND - BODY.pitch / 2.0,
    between: 5.0,
    before: 13.0,
    after: 17.0,
    round: SHORT_ROUND,
};
const SHORT_ROUND: f64 = 18.0;
/// There the button that closes it takes the place of the first sign.
const SHORT_CROSS: f64 = 18.0;
/// Of a part. It has one where they would not all fit on the display.
const LINES: usize = 2;

pub(crate) struct Checklist {
    pub plate: Plate,
    /// The one that closes it.
    buttons: Buttons,
    /// That is in the place of the first sign.
    is_short: bool,
    /// Each on a view of its own, which VoiceOver finds.
    entries: Vec<(Entry, Retained<Sheet>)>,
}

impl Checklist {
    /// For that display. `tell` hears what the user does with it.
    pub fn new(
        main: MainThreadMarker,
        canvas: Canvas,
        list: &List,
        display: Rect,
        tell: Rc<dyn Fn(Touch)>,
    ) -> Checklist {
        let large = canvas.zoomed();
        let form = if list.is_short { SHORT } else { LIST };
        let right = list.says().filter(|says| is_from_right(says)).count();
        let is_from_right = 2 * right > list.steps.len();
        let cross = large.sharp(match list.is_short {
            true => {
                let sign = moved(SIGN, form.before, form.above).center();
                Size::new(SHORT_CROSS, SHORT_CROSS).around(sign)
            }
            false => Rect::new(WIDE - TOP - HEIGHT, TOP, HEIGHT, HEIGHT),
        });
        let widest = WIDE - form.before - form.after;
        // The first one is beside the button.
        let first = if list.is_short {
            widest
        } else {
            cross.x - 7.0 - form.before
        };
        let set = |lines: usize| -> Vec<Entry> {
            let set = list.says().zip(once(first).chain(repeat(widest)));
            set.map(|(says, wide)| Entry::new(large, says, wide, lines, is_from_right))
                .collect()
        };
        let mut entries = set(LINES);
        if form.high(&entries) * canvas.zoom() > room(display).h {
            entries = set(1);
        }
        let mut wide = WIDE;
        if list.is_short {
            let widest = entries.iter().map(Entry::narrowest).fold(0.0, f64::max).ceil();
            entries.iter_mut().for_each(|entry| entry.narrow(widest));
            wide = form.before + widest + form.after;
        }

        let on = Sheet::new(main, Size::new(wide, form.high(&entries)));
        let mut y = form.above;
        let entries = entries.into_iter().map(|entry| {
            let line = Sheet::new(main, entry.size);
            let area = side(entry.size.at(form.before, y), wide, is_from_right);
            line.setFrame(rect(large.sharp(area)));
            y += entry.size.h + form.between;
            line.show(&entry.layer);
            line.setAccessibilityElement(true);
            // SAFETY: a constant of AppKit.
            line.setAccessibilityRole(Some(unsafe { NSAccessibilityStaticTextRole }));
            on.addSubview(&line);
            (entry, line)
        });
        let entries = entries.collect();
        let closes = list.closes.clone();
        // Nobody is to think that it is not done then.
        let says = match list.is_short {
            true => format!("Hide it ({NAME} still does it)"),
            false => "Dismiss the list".to_owned(),
        };
        let close = Button::new(main, large, cross.w, &says, move |_| tell(closes.clone()));
        close.show("xmark");
        close.setFrame(rect(side(cross, wide, is_from_right)));
        on.addSubview(&close);
        let plate = Plate::new(main, canvas, &on, form.round);
        plate.say(&format!("{NAME}'s list"));
        Checklist {
            plate,
            buttons: Buttons::new(vec![close]),
            is_short: list.is_short,
            entries,
        }
    }

    /// How far each part is. Returns when it looks different the next time by
    /// itself.
    pub fn show(&mut self, list: &List, now: Instant) -> Option<Instant> {
        let mut turns = false;
        for ((entry, line), step) in self.entries.iter_mut().zip(&list.steps) {
            let Step { says, part, was } = *step;
            if entry.part() != Some(part) {
                line.setAccessibilityLabel(Some(&NSString::from_str(&said(part, says))));
            }
            turns |= entry.show(part, was, now);
            entry.run(list.is_going_on);
        }
        turns.then_some(now)
    }

    /// `is_on`: the user has the pointer on it. `there`: how its button was, also
    /// on the list before this one. Returns when it looks different the next time
    /// by itself.
    pub fn follow(&mut self, is_on: bool, there: &mut Presence, look: Look, now: Instant) -> Option<Instant> {
        let changes = self.buttons.follow(is_on, there, look, now);
        self.cover(there.opacity(now));
        changes
    }

    fn cover(&mut self, share: f64) {
        if let Some((first, _)) = self.entries.first_mut().filter(|_| self.is_short) {
            first.cover(share);
        }
    }

    /// For a picture: as when the pointer is on it.
    #[cfg(any(test, feature = "testing"))]
    pub fn point(&mut self) {
        self.buttons.show(1.0);
        self.cover(1.0);
    }

    /// For a picture: a layer that shows it.
    #[cfg(any(test, feature = "testing"))]
    pub fn picture(&self, main: MainThreadMarker, canvas: Canvas) -> Retained<CALayer> {
        let _window = windowed(main, &self.plate.view, self.plate.size);
        pictured(&self.plate.view, canvas)
    }
}

impl Form {
    fn high(&self, entries: &[Entry]) -> f64 {
        let lines: f64 = entries.iter().map(|entry| entry.size.h + self.between).sum();
        lines - self.between + 2.0 * self.above
    }
}
