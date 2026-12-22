//! What the user presses, in every app and in ours.

use std::rc::Rc;

use freefall_app::Wish;
use objc2_app_kit::NSEvent;

use super::App;
use crate::host::Told;
use crate::own::ESC;
use crate::shortcuts::{self, Key};

impl App {
    /// Has the shortcuts that the settings say, and no others.
    pub(super) fn grab(&self) {
        let settings = self.view.borrow().settings.clone();
        let mut own = self.own.borrow_mut();
        let wanted = shortcuts::wanted(&settings, &own.keyboard, own.recording);
        if *self.ours.borrow() != wanted {
            let taken = self.host.grab(&wanted, self.told());
            // While they choose another one, nothing is known to be better.
            if own.recording.is_none() {
                own.keyboard.taken = taken;
            }
            self.ours.replace(wanted);
            // Nobody hears an old one go up.
            if self.talks.take() {
                self.wish(Wish::Talk(false));
            }
        }
        own.look_at_the_talk_keys(&settings);
    }

    fn told(&self) -> Told {
        let me = self.me.clone();
        Rc::new(move |key, is_down| {
            let Some(app) = me.upgrade() else { return };
            match key {
                Key::Talk => {
                    app.talks.set(is_down);
                    app.wish(Wish::Talk(is_down));
                }
                Key::Open if is_down => app.toggle(),
                Key::Stop if is_down => app.wish(Wish::Stop),
                Key::Open | Key::Stop => {}
            }
        })
    }

    /// In one of our windows. `true`: nobody else gets it.
    pub fn key_down(&self, event: &NSEvent) -> bool {
        let keys = shortcuts::from_flags(event.keyCode(), event.modifierFlags().0 as u64);
        if self.own.borrow().recording.is_some() {
            let settings = self.view.borrow().settings.clone();
            self.act(Box::new(move |own| own.pressed(keys, &settings)));
            return true;
        }
        let command_box = &self.windows.command_box;
        let closes = keys.code == ESC && command_box.is_open() && !command_box.is_composing();
        if closes {
            command_box.close();
        }
        closes
    }
}
