//! What the user presses, in every app and in ours.

use std::rc::Rc;

use freefall_app::Wish;
use objc2_app_kit::NSEvent;

use super::App;
use crate::host::Told;
use crate::own::ESC;
use crate::shortcuts::{self, Key};

/// The places of the keys that move through a menu, as macOS numbers them.
const RETURN: u16 = 36;
const DOWN: u16 = 125;
const UP: u16 = 126;

impl App {
    /// Has the shortcuts that the settings say, and no others.
    pub(super) fn grab(&self) {
        let settings = self.view.borrow().settings.clone();
        let mut own = self.own.borrow_mut();
        let wanted = shortcuts::wanted(&settings, &own.keyboard, own.is_recording);
        if *self.ours.borrow() != wanted {
            let taken = self.host.grab(&wanted, self.told());
            // While they choose others, nothing is known to be better.
            if !own.is_recording {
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
        if self.own.borrow().is_recording {
            let settings = self.view.borrow().settings.clone();
            self.act(Box::new(move |own| own.pressed(keys, &settings)));
            return true;
        }
        let menu_box = &self.windows.menu_box;
        let is_alone = keys.modifiers.is_empty();
        match keys.code {
            _ if !menu_box.is_open() || !is_alone => return false,
            ESC => menu_box.close(),
            DOWN => menu_box.step(1),
            UP => menu_box.step(-1),
            RETURN => return menu_box.press(),
            _ => return false,
        }
        true
    }
}
