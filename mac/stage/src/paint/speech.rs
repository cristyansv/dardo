//! What the companion says, or what it hears, in a bubble beside it.

use freefall_system::{Point, Rect};
use objc2::rc::Retained;
use objc2_quartz_core::CALayer;

use super::canvas::Canvas;
use super::outline::Outline;
use super::place::rect;
use super::words::{Style, Words, font};
use crate::bubble::Bubble;
use crate::fitting::{Keep, fitted};
use crate::geometry::{Size, moved};
use crate::layout::{Balloon, balloon};

const WIDEST: f64 = 216.0;
const MOST_LINES: f64 = 4.0;
/// Around the words.
const ROOM: Size = Size::new(12.0, 9.0);

pub(crate) struct Speech {
    pub layer: Retained<CALayer>,
    size: Size,
    /// Its outline from its own corner, and that as a layer.
    back: Option<(Balloon, Retained<CALayer>)>,
}

impl Speech {
    /// With only so many of its letters.
    pub fn new(canvas: Canvas, bubble: &Bubble, letters: usize) -> Speech {
        let look = canvas.look;
        let (ink, keep) = match bubble.is_heard {
            true => (look.pale_ink(), Keep::End),
            false => (look.ink(), Keep::Start),
        };
        let words = |text: &str| {
            let mut words = Words::new(text, Style::Body, ink);
            if bubble.is_heard {
                // More can come.
                words.add("|", &font(Style::Body, false, false), look.accent());
            }
            words
        };
        let highest = MOST_LINES * words("|").line(WIDEST).h;
        let text: String = bubble.text.chars().take(letters).collect();
        let words = words(&fitted(&text, keep, |text| words(text).size(WIDEST).h <= highest));
        let size = words.size(WIDEST);
        let layer = canvas.group();
        layer.addSublayer(&canvas.words(&words, size.at(ROOM.w, ROOM.h)));
        Speech {
            layer,
            size: Size::new(size.w + 2.0 * ROOM.w, size.h + 2.0 * ROOM.h),
            back: None,
        }
    }

    pub fn place(&mut self, canvas: Canvas, companion: Point, display: Rect, opacity: f64) {
        let Balloon { area, tail } = balloon(self.size, companion, display);
        let shape = Balloon {
            area: self.size.at(0.0, 0.0),
            tail: tail.moved(-area.x, -area.y),
        };
        if self.back.as_ref().is_none_or(|(old, _)| *old != shape) {
            let back = canvas.surface(&Outline::new().balloon(shape));
            self.layer.insertSublayer_atIndex(&back, 0);
            if let Some((_, old)) = self.back.replace((shape, back)) {
                old.removeFromSuperlayer();
            }
        }
        self.layer.setFrame(rect(moved(area, 0.0, -4.0 * (1.0 - opacity))));
        self.layer.setOpacity(opacity as f32);
    }
}
