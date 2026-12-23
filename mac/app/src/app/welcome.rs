//! Whoever has never used it learns what to say and where it lives, and there
//! what it waits for until it hears them. Nobody else is told any of it.

use std::time::Duration;

use freefall_stage::brand::NAME;
use freefall_system::Point;

use super::live::{Live, Voice};
use super::whats_new::ALL_OF_IT;
use super::{App, Errand};
use crate::show::now;

/// Every Mac has it, and it happens at once.
const FIRST: &str = "Say “open Notes”";

/// First they look at what it did for them.
const LOOKS: Duration = Duration::from_secs(2);

/// Its icon in the menu bar. Only the windows know where that is.
#[derive(Default)]
pub(super) struct Home {
    /// It wants to show it to them.
    is_sought: bool,
    /// Once the windows have said it. The inner `None`: there is none to see.
    place: Option<Option<Point>>,
    /// They have its menu open.
    pub is_open: bool,
}

impl App {
    /// What they can do next is beside the pointer until they do it. What it
    /// waits for itself is where it lives: they look there first.
    pub(super) fn hint(&mut self) {
        // Its menu says it too, and opens just there.
        let waits = self.waits_for().filter(|_| !self.home.is_open);
        // It may be elsewhere the next time.
        self.home.place.take_if(|_| waits.is_none());
        let place = self.home.place;
        self.view.seeks_icon = self.home.is_sought || waits.is_some() && place.is_none();
        let (hint, at) = match waits {
            Some(waits) => (place.map(|_| waits), place.flatten()),
            None => (self.next_step(), None),
        };
        self.show.stage.hint(hint.as_deref(), at, now());
    }

    fn next_step(&self) -> Option<String> {
        if self.is_at_the_switch() {
            return Some(format!("Turn on {NAME}"));
        }
        self.waits_for_the_first_words().then(|| FIRST.to_owned())
    }

    /// Why it does not hear them yet, when only its speech model is missing.
    fn waits_for(&self) -> Option<String> {
        self.live_waits().filter(|_| !self.view.settings.welcomed)?;
        let words = self.view.download.as_ref()?.words();
        Some(words.unwrap_or_else(str::to_owned))
    }

    fn waits_for_the_first_words(&self) -> bool {
        let is_new = !self.view.settings.welcomed && !self.has_served();
        is_new && matches!(self.live, Live::On { .. }) && !self.is_talking() && !self.is_at_work()
    }

    /// It has done something for them, or answered.
    pub(super) fn serves(&mut self) {
        if !self.view.settings.welcomed && !self.has_served() {
            self.look_while(true, Errand::Home, LOOKS, App::goes_home);
        }
    }

    /// And has not shown them yet where it lives.
    fn has_served(&self) -> bool {
        self.home.is_sought || self.errands.is_under_way(&Errand::Home)
    }

    fn goes_home(&mut self) {
        if !self.is_talking() && !self.is_at_work() && !self.show.stage.is_read(now()) {
            self.errands.cancel(&Errand::Home);
            self.home.is_sought = true;
        }
    }

    pub(super) fn found_home(&mut self, place: Option<Point>) {
        self.home.place = Some(place);
        if std::mem::take(&mut self.home.is_sought) {
            self.show_home(place);
        }
    }

    fn show_home(&mut self, place: Option<Point>) {
        let home = match place {
            Some(place) => {
                self.show.stage.point(place, now());
                "I live up here."
            }
            None => "I live in the menu bar.",
        };
        match &self.talk_keys {
            Ok(keys) if self.live != Live::Off => {
                let text = [&*format!("{home} "), &keys.to_string(), " mutes me."];
                self.show.stage.say_keys(text, keys.keys(), now());
            }
            _ => self.show.stage.say(home, now()),
        }
        self.change(|settings| {
            settings.welcomed = true;
            settings.known_news = ALL_OF_IT;
        });
    }

    fn is_talking(&self) -> bool {
        matches!(
            self.live,
            Live::On {
                voice: Voice::Talks,
                ..
            }
        )
    }
}
