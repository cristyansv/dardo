//! The small round glass beside the dart, with a sign in it: the button that
//! stops the agent, and that there is no internet. It comes when there is a
//! reason for it.

use std::time::Instant;

use freefall_system::Rect;
use objc2::rc::Retained;
use objc2_quartz_core::CALayer;

use super::canvas::Canvas;
use super::glass::{Glass, Pane};
use super::outline::Outline;
use super::place::rect;
use crate::geometry::Size;
use crate::layout::{OFFLINE, STOP};
use crate::life::{Presence, earliest};

const SQUARE: f64 = 8.0;
/// As macOS shows it in its own menu bar, and how large.
const NO_INTERNET: (&str, f64) = ("wifi.slash", 10.0);

pub(crate) struct Round {
    pub layer: Retained<CALayer>,
    canvas: Canvas,
    presence: Presence,
    /// `None`: it is not there.
    pub area: Option<Rect>,
}

impl Round {
    pub fn stop(canvas: Canvas) -> Round {
        let size = Size::new(STOP, STOP).times(canvas.zoom());
        let square = Size::new(SQUARE, SQUARE).times(canvas.zoom());
        let square = Outline::new().rounded(square.around(size.at(0.0, 0.0).center()), square.h / 4.0);
        let square = canvas.fill(square.path(), canvas.look.ink());
        Round::new(canvas, size, Some(&square))
    }

    pub fn offline(canvas: Canvas) -> Round {
        let size = Size::new(OFFLINE, OFFLINE);
        let (name, points) = NO_INTERNET;
        let sign = canvas.symbol(name, canvas.look.wrong(), points, size.at(0.0, 0.0));
        Round::new(canvas, size, sign.as_deref())
    }

    fn new(canvas: Canvas, size: Size, sign: Option<&CALayer>) -> Round {
        let layer = canvas.group();
        let glass = Glass::new(canvas, canvas.look.glass());
        glass.fit(size, size.h / 2.0);
        layer.addSublayer(&glass.layer);
        if let Some(sign) = sign {
            layer.addSublayer(sign);
        }
        Round {
            layer,
            canvas,
            presence: Presence::default(),
            area: None,
        }
    }

    /// `from`: from when on. Returns when it looks different the next time by
    /// itself.
    pub fn show(&mut self, from: Option<Instant>, area: Rect, now: Instant) -> Option<Instant> {
        let is_there = from.is_some_and(|from| now >= from);
        if self.canvas.still_at.is_some() {
            self.presence = Presence::at_once(is_there);
        }
        self.presence.be(is_there, now);
        let opacity = self.presence.opacity(now);
        self.layer.setHidden(opacity == 0.0);
        self.layer.setOpacity(opacity as f32);
        self.layer.setFrame(rect(area));
        self.area = is_there.then_some(area);
        earliest([from.filter(|_| !is_there), self.presence.changes(now)])
    }

    pub fn pane(&self) -> Option<Pane> {
        self.area.map(|area| Pane {
            area,
            round: area.h / 2.0,
            opacity: f64::from(self.layer.opacity()),
        })
    }
}
