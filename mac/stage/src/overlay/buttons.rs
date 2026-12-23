//! The buttons of a card. One sees them only while the pointer is on it. They
//! are there all the time: VoiceOver finds them, and a click may be quicker
//! than they are.

use std::time::Instant;

use objc2::rc::Retained;

use super::button::Button;
use crate::life::Presence;
use crate::theme::Look;

pub(crate) struct Buttons(Vec<Retained<Button>>);

impl Buttons {
    /// Nobody sees them yet.
    pub(super) fn new(buttons: Vec<Retained<Button>>) -> Buttons {
        let buttons = Buttons(buttons);
        buttons.show(0.0);
        buttons
    }

    /// So much of them.
    pub fn show(&self, share: f64) {
        self.0.iter().for_each(|button| button.setAlphaValue(share));
    }

    /// `is_on`: the user has the pointer on their card. `there`: how they were,
    /// also on the card before this one. Returns when they look different the
    /// next time by themselves.
    pub fn follow(&self, is_on: bool, there: &mut Presence, look: Look, now: Instant) -> Option<Instant> {
        there.be_for(look, is_on, now);
        self.show(there.opacity(now));
        there.changes(now)
    }
}
