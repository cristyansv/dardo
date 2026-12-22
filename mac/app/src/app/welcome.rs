//! Whoever has never used it learns two things: what to say, and where it
//! lives. Nobody else hears of them.

use std::time::Duration;

use freefall_stage::brand::NAME;
use freefall_system::Point;

use super::live::{Live, Voice};
use super::{App, Errand};
use crate::show::now;

/// Every Mac has it, and it happens at once.
const FIRST: &str = "Say “open Notes”";

/// First they look at what it did for them.
const LOOKS: Duration = Duration::from_secs(2);

impl App {
    /// What they can do next is beside the pointer until they do it.
    pub(super) fn hint(&mut self) {
        let hint = if self.is_at_the_switch() {
            Some(format!("Turn on {NAME}"))
        } else {
            self.waits_for_the_first_words().then(|| FIRST.to_owned())
        };
        self.show.stage.hint(hint.as_deref(), now());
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
        self.view.seeks_icon || self.errands.is_under_way(&Errand::Home)
    }

    fn goes_home(&mut self) {
        if !self.is_talking() && !self.is_at_work() && !self.show.stage.is_read(now()) {
            self.errands.cancel(&Errand::Home);
            self.view.seeks_icon = true;
        }
    }

    pub(super) fn show_home(&mut self, icon: Option<Point>) {
        self.view.seeks_icon = false;
        let home = match icon {
            Some(icon) => {
                self.show.stage.point(icon, now());
                "I live up here."
            }
            None => "I live in the menu bar.",
        };
        let mutes = match &self.talk_keys {
            Ok(keys) if self.live != Live::Off => format!(" {keys} mutes me."),
            _ => String::new(),
        };
        self.show.stage.say(&format!("{home}{mutes}"), now());
        self.change(|settings| settings.welcomed = true);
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
