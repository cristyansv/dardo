//! The button that stops the agent. It comes when there is something to stop.

use std::time::Instant;

use freefall_system::{Point, Rect};
use objc2::rc::Retained;
use objc2_quartz_core::CALayer;

use super::canvas::Canvas;
use super::glass::{Glass, Pane};
use super::outline::Outline;
use super::place::rect;
use crate::geometry::Size;
use crate::layout::{self, STOP};
use crate::life::{Presence, earliest};

const SQUARE: f64 = 8.0;

pub(crate) struct Stop {
    pub layer: Retained<CALayer>,
    canvas: Canvas,
    presence: Presence,
    /// `None`: it is not there.
    pub area: Option<Rect>,
}

impl Stop {
    pub fn new(canvas: Canvas) -> Stop {
        let size = Size::new(STOP, STOP).times(canvas.zoom());
        let layer = canvas.group();
        let glass = Glass::new(canvas, canvas.look.glass());
        glass.fit(size, size.h / 2.0);
        layer.addSublayer(&glass.layer);
        let square = Size::new(SQUARE, SQUARE).times(canvas.zoom());
        let square = Outline::new().rounded(square.around(size.at(0.0, 0.0).center()), square.h / 4.0);
        layer.addSublayer(&canvas.fill(square.path(), canvas.look.ink()));
        Stop {
            layer,
            canvas,
            presence: Presence::default(),
            area: None,
        }
    }

    /// `from`: from when on. Returns when it looks different the next time by
    /// itself.
    pub fn show(&mut self, from: Option<Instant>, middle: Point, display: Rect, now: Instant) -> Option<Instant> {
        let is_there = from.is_some_and(|from| now >= from);
        if self.canvas.still_at.is_some() {
            self.presence = Presence::at_once(is_there);
        }
        self.presence.be(is_there, now);
        let opacity = self.presence.opacity(now);
        self.layer.setHidden(opacity == 0.0);
        self.layer.setOpacity(opacity as f32);
        let area = layout::stop(middle, display, self.canvas.zoom());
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
