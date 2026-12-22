//! The companion's window, over the display where the companion is.

use std::time::Instant;

use freefall_system::{Display, Point, Rect};

use super::cover::Cover;
use super::panel::{Level, Setting};
use super::voice_over::{Pill, Press};
use crate::announcer;
use crate::motion::Body;
use crate::paint::Companion;
use crate::press::Target;
use crate::scene::Scene;

pub(super) struct OnCompanion {
    pub cover: Cover,
    painter: Companion,
    pill: Option<Pill>,
}

impl OnCompanion {
    pub fn new(setting: &Setting, display: Display) -> OnCompanion {
        let painter = Companion::new(setting.canvas(display), display.area);
        OnCompanion {
            cover: Cover::new(setting, Level::Companion, display, &painter.layer),
            painter,
            pill: None,
        }
    }

    /// Returns when it looks different the next time by itself.
    pub fn show(
        &mut self,
        scene: &Scene,
        body: &Body,
        setting: &Setting,
        press: &Press,
        now: Instant,
    ) -> Option<Instant> {
        let next = self.painter.show(scene, body, now);
        self.cover.lay(self.painter.panes());
        self.tell(scene, setting, press, now);
        self.cover.window.let_see(scene.choices.companion_seen);
        self.cover.window.show();
        next
    }

    /// VoiceOver finds its buttons.
    fn tell(&mut self, scene: &Scene, setting: &Setting, press: &Press, now: Instant) {
        let which = || self.painter.buttons().map(|(button, _)| button);
        let Some(area) = self.painter.pressed() else {
            if self.pill.take().is_some() {
                self.cover.tell_of([]);
            }
            return;
        };
        let pill = self.pill.take().filter(|pill| pill.has(which()));
        let pill = pill.unwrap_or_else(|| {
            let pill = Pill::new(setting.marker, which(), press);
            self.cover.tell_of([pill.part()]);
            pill
        });
        let pill = self.pill.insert(pill);
        pill.tell(
            announcer::buttons(scene, now),
            area,
            self.painter.buttons(),
            setting.main(),
        );
    }

    pub fn has_pill(&self) -> bool {
        self.painter.pressed().is_some()
    }

    /// Whether its words are at a place.
    pub fn says_at(&self, place: Point) -> bool {
        self.painter.says().is_some_and(|area| area.contains(place))
    }

    /// The part of the pill at a place, and all of the pill.
    pub fn at(&self, place: Point) -> Option<(Target, Rect)> {
        let pill = self.painter.pressed()?.grown(2.0);
        let button = self.painter.buttons().find(|(_, area)| area.contains(place));
        let on = Target::Pill(button.map(|(button, _)| button));
        pill.contains(place).then_some((on, pill))
    }
}
