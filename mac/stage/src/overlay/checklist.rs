//! The card of a list: a line for each part of it.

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
use super::card::{SIDE, TOP, side};
#[cfg(any(test, feature = "testing"))]
use super::pictured::{pictured, windowed};
use super::plate::Plate;
use crate::announcer::said;
use crate::brand::NAME;
use crate::geometry::Size;
use crate::layout::{CARD, WIDE, room};
use crate::lettering::BODY;
use crate::list::{List, Step};
use crate::paint::{Canvas, Entry, is_from_right, rect};
use crate::sheet::Sheet;
use crate::touch::Touch;

/// The first line is beside the button that closes it. As much is under the
/// last one.
const ABOVE: f64 = CARD - BODY.pitch / 2.0;
/// From one part to the next.
const BETWEEN: f64 = 7.0;
/// Of a part. It has one where they would not all fit on the display.
const LINES: usize = 2;

pub(crate) struct Checklist {
    pub plate: Plate,
    /// The one that closes it.
    pub buttons: Buttons,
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
        let right = list.says().filter(|says| is_from_right(says)).count();
        let is_from_right = 2 * right > list.steps.len();
        let cross = large.sharp(Rect::new(WIDE - TOP - HEIGHT, TOP, HEIGHT, HEIGHT));
        let set = |lines: usize| -> Vec<Entry> {
            // The first one is beside the button.
            let rights = once(cross.x - 7.0).chain(repeat(WIDE - SIDE));
            let set = list.says().zip(rights);
            set.map(|(says, right)| Entry::new(large, says, right - SIDE, lines, is_from_right))
                .collect()
        };
        let mut entries = set(LINES);
        if high(&entries) * canvas.zoom() > room(display).h {
            entries = set(1);
        }

        let on = Sheet::new(main, Size::new(WIDE, high(&entries)));
        let mut y = ABOVE;
        let entries = entries.into_iter().map(|entry| {
            let line = Sheet::new(main, entry.size);
            line.setFrame(rect(large.sharp(side(entry.size.at(SIDE, y), is_from_right))));
            y += entry.size.h + BETWEEN;
            line.show(&entry.layer);
            line.setAccessibilityElement(true);
            // SAFETY: a constant of AppKit.
            line.setAccessibilityRole(Some(unsafe { NSAccessibilityStaticTextRole }));
            on.addSubview(&line);
            (entry, line)
        });
        let entries = entries.collect();
        let closes = list.closes.clone();
        let close = Button::new(main, large, "Dismiss the list", move |_| tell(closes.clone()));
        close.show("xmark");
        close.setFrame(rect(side(cross, is_from_right)));
        on.addSubview(&close);
        let plate = Plate::new(main, canvas, &on);
        plate.say(&format!("{NAME}'s list"));
        Checklist {
            plate,
            buttons: Buttons::new(vec![close]),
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

    /// For a picture: a layer that shows it.
    #[cfg(any(test, feature = "testing"))]
    pub fn picture(&self, main: MainThreadMarker, canvas: Canvas) -> Retained<CALayer> {
        let _window = windowed(main, &self.plate.view, self.plate.size);
        pictured(&self.plate.view, canvas)
    }
}

fn high(entries: &[Entry]) -> f64 {
    let lines: f64 = entries.iter().map(|entry| entry.size.h + BETWEEN).sum();
    lines - BETWEEN + 2.0 * ABOVE
}
