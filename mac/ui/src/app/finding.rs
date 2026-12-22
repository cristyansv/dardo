//! What a page shows that somebody has to find out first.

use block2::RcBlock;
use freefall_app::Wish;
use freefall_system::spawn_on_main;
use objc2::rc::Retained;
use objc2_foundation::NSTimer;

use super::App;
use crate::host::Soon;
use crate::own::Own;
use crate::shown::{Need, Shown};

impl App {
    /// Finds out what a page needs that the user did not see before.
    pub(super) fn look(&self) {
        let now = self.shown();
        let before = self.seen.replace(now.clone());
        if now == before {
            return;
        }
        // The next keys are for what they see now, and what it asked them
        // before is no question any more.
        self.own.borrow_mut().turn_away();
        let is_open = now.contains(&Shown::Box);
        if is_open != before.contains(&Shown::Box) {
            self.own.borrow_mut().wish(Wish::Menu(is_open));
        }
        let new = now.iter().filter(|shown| !before.contains(shown));
        new.flat_map(|shown| shown.needs())
            .for_each(|need| self.find_out(*need));
        let asks = self.sees_permissions().then(|| self.ask_each_second());
        if let Some(over) = self.each_second.replace(asks) {
            over.invalidate();
        }
    }

    fn find_out(&self, need: Need) {
        let mut own = self.own.borrow_mut();
        match need {
            Need::Permissions => own.wish(Wish::SeePermissions),
            Need::Keyboard => own.keyboard.dictates = self.host.dictates(),
            Need::Microphones => own.microphones = self.host.microphones(),
            Need::Login => self.later(self.host.login(), |own, login| own.login = login),
            Need::Version => own.wish(Wish::SeeVersion),
        }
    }

    pub(super) fn later<T: 'static>(&self, coming: Soon<T>, tell: fn(&mut Own, T)) {
        let me = self.me.clone();
        spawn_on_main(self.mtm, async move {
            if let (Ok(found), Some(app)) = (coming.await, me.upgrade()) {
                app.act(Box::new(move |own| tell(own, found)));
            }
        });
    }

    fn sees_permissions(&self) -> bool {
        self.shown()
            .iter()
            .any(|shown| shown.needs().contains(&Need::Permissions))
    }

    /// macOS tells nobody when the user allows something.
    fn ask_each_second(&self) -> Retained<NSTimer> {
        let me = self.me.clone();
        let ask = RcBlock::new(move |_| {
            if let Some(app) = me.upgrade() {
                app.wish(Wish::SeePermissions);
            }
        });
        // SAFETY: the timer runs on this thread, the main one.
        unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(1.0, true, &ask) }
    }

    /// The user may come from the settings of macOS.
    pub fn came_to_the_front(&self) {
        if self.sees_permissions() {
            self.wish(Wish::SeePermissions);
        }
    }
}
