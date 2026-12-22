//! A newer version takes the place of this one when nobody would notice.

use std::process;
use std::time::Duration;

use freefall_protocol::Label;
use freefall_stage::COMPANION;
use freefall_system::Window;
use freefall_update::Update;
use futures_util::stream::once;
use futures_util::{FutureExt, StreamExt};

use super::{App, Errand, Event, then};
use crate::open;
use crate::session::Told;
use crate::show::{self, now};

/// So long nobody did or said anything.
const QUIET: Duration = Duration::from_secs(60);
/// No menu bar is higher, in points. The box that opens from the icon has the
/// same level as that, and is much higher.
const MENU_BAR: f64 = 50.0;

impl Event {
    /// Somebody did or said something. The rest comes by itself.
    pub(super) fn is_life(&self) -> bool {
        match self {
            Event::Wish(_) | Event::Session(open::News::Takeover(_)) | Event::Show(show::News::Touch(_)) => true,
            Event::Session(open::News::Told(news)) => !matches!(news, Told::Sees(_) | Told::Live(_) | Told::Ended),
            Event::Microphone(_) | Event::Show(_) | Event::Mind(_) | Event::Errand(_) => false,
        }
    }
}

impl App {
    /// An older version was here a moment ago.
    pub(super) fn say_if_updated(&mut self) {
        if let Some(version) = self.ports.updates.arrived() {
            self.show.stage.say(&format!("Updated to {version}"), now());
        }
    }

    /// Looks for newer versions for as long as the user wants that.
    pub(super) fn look_for_updates(&mut self) {
        // Without their settings file nobody knows.
        let Some(thinker) = &self.thinker else { return };
        if !thinker.config.updates || self.view.settings.agreed.is_none() {
            self.errands.cancel(&Errand::Updates);
            self.view.update = None;
        } else if !self.errands.is_under_way(&Errand::Updates) {
            let news = self.ports.updates.news();
            let news = news.map(|update| then(move |app| app.follow_update(update)));
            self.errands.start(Errand::Updates, news);
        }
    }

    fn follow_update(&mut self, update: Update) {
        if matches!(update, Update::Coming(_)) && self.is_quiet() {
            let install = self.ports.updates.install();
            let install = install.map(|is_done| then(move |app| app.is_replaced = is_done));
            self.errands.start(Errand::Install, once(install));
        }
        self.view.update = Some(update);
    }

    /// Nobody would notice that the app is gone for a moment.
    fn is_quiet(&self) -> bool {
        let is_busy = matches!(self.view.doing, Some(Label::Thinking | Label::Working | Label::Asking))
            || self.tasks.active().is_some()
            || self.wants_anything()
            || self.errands.is_under_way(&Errand::Download);
        !is_busy && self.stirred.elapsed() >= QUIET && !self.has_open_windows()
    }

    /// Also what the agent drew is in one. The icon and the companion are
    /// always there.
    fn has_open_windows(&self) -> bool {
        let is_icon = |window: &Window| window.is_icon() && window.area.h <= MENU_BAR;
        let is_open = |window: &Window| {
            i64::from(window.pid) == i64::from(process::id()) && window.layer != COMPANION && !is_icon(window)
        };
        self.ports.mac.desk().windows().iter().any(is_open)
    }
}
