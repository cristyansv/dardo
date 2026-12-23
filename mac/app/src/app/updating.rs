//! A newer version takes the place of this one when nobody would notice.

use std::process;
use std::time::Duration;

use freefall_protocol::brain::Speaker;
use freefall_stage::{COMPANION, LIST};
use freefall_system::Window;
use freefall_update::Update;
use futures_util::stream::once;
use futures_util::{FutureExt, StreamExt};

use super::{App, Errand, Event, then};
use crate::open;
use crate::session::Told;
use crate::show::{self, now};

/// So long nobody did anything, and it did nothing for them. It is short: who
/// talks to it all day never leaves a long one.
const QUIET: Duration = Duration::from_secs(5);
/// A window that nobody touched for so long was left open.
const LEFT_OPEN: Duration = Duration::from_secs(60);
const LOOKS: Duration = Duration::from_secs(1);

impl Event {
    /// Somebody did something, or it did something for them. That there is talk
    /// in the room is none: only what comes of it tells for whom it was.
    pub(super) fn is_life(&self) -> bool {
        match self {
            Event::Wish(_) | Event::Session(open::News::Takeover(_)) | Event::Show(show::News::Touch(_)) => true,
            Event::Session(open::News::Told(news)) => match news {
                Told::Sees(_) | Told::Live(_) | Told::Talks(_) | Told::Ended => false,
                // What was done for it has told so already.
                Told::Order(_) => false,
                Told::Heard(words) => words.role == Speaker::Agent && !words.text.is_empty(),
                _ => true,
            },
            Event::Microphone(_) | Event::Show(_) | Event::Mind(_) | Event::Errand(_) => false,
        }
    }
}

impl App {
    /// An older version was here a moment ago.
    pub(super) fn say_if_updated(&mut self) {
        let Some(version) = self.ports.updates.arrived() else {
            return;
        };
        let settings = &self.view.settings;
        let updated = format!("🎉 Updated to {version}");
        if settings.live {
            return self.show.stage.say(&updated, now());
        }
        // It comes back as they left it, and they may have forgotten how.
        let keys = settings.talk_key();
        let before = format!("{updated}. Still muted: press ");
        let text = [&*before, &keys.to_string(), " to unmute"];
        self.show.stage.say_keys(text, keys.keys(), now());
    }

    /// Looks for newer versions for as long as the user wants that.
    pub(super) fn look_for_updates(&mut self) {
        // Without their settings file nobody knows.
        let Some(thinker) = &self.thinker else { return };
        if !thinker.config.updates || self.view.settings.agreed.is_none() {
            self.errands.cancel(&Errand::Updates);
            self.view.update = None;
            self.is_due = false;
        } else if !self.errands.is_under_way(&Errand::Updates) {
            let news = self.ports.updates.news();
            let news = news.map(|update| then(move |app| app.follow_update(update)));
            self.errands.start(Errand::Updates, news);
        }
    }

    /// It is told every few seconds, and what fails is tried once each time.
    fn follow_update(&mut self, update: Update) {
        self.is_due = matches!(update, Update::Coming(_));
        self.view.update = Some(update);
    }

    pub(super) fn look_for_a_gap(&mut self) {
        if self.is_due && self.is_quiet() {
            self.is_due = false;
            let install = self.ports.updates.install();
            let install = install.map(|is_done| then(move |app| app.is_replaced = is_done));
            self.errands.start(Errand::Install, once(install));
        }
        // Often only time has to go by.
        self.look_while(self.is_due, Errand::Gap, LOOKS, |_| {});
    }

    /// Nobody would notice that the app is gone for a moment. That Live is on
    /// is no reason to wait: it goes on by itself.
    fn is_quiet(&self) -> bool {
        // They wait for these, and would have to begin once more.
        let mut errands = [Errand::Download, Errand::Words, Errand::Claude, Errand::Permissions].iter();
        let is_busy = self.is_at_work()
            || self.wants_anything()
            || self.live.is_in_talk()
            // What they said may wait for it.
            || !self.mind.online.is()
            || self.show.stage.is_read(now())
            || errands.any(|errand| self.errands.is_under_way(errand));
        let quiet = if self.has_open_windows() { LEFT_OPEN } else { QUIET };
        !is_busy && self.stirred.elapsed() >= quiet
    }

    /// Also what the agent drew is in one. The icon and the companion are
    /// always there, and whoever opens the box of the icon reads in it that a
    /// newer version comes. The list of what is new can stay for days.
    fn has_open_windows(&self) -> bool {
        let is_open = |window: &Window| {
            i64::from(window.pid) == i64::from(process::id())
                && ![COMPANION, LIST].contains(&window.layer)
                && !window.is_icon()
        };
        self.ports.mac.desk().windows().iter().any(is_open)
    }
}
