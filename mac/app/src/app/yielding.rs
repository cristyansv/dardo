//! While another app uses the microphone, as on a call, what they say is for
//! that: Live hears nothing, and goes on by itself afterwards.

use futures_util::StreamExt;
use futures_util::stream::{iter, once, poll_fn};
use tokio::time::{Instant, sleep_until};

use super::live::Live;
use super::{App, Errand, then};
use crate::show::now;

impl App {
    /// For as long as the app runs.
    pub(super) fn watch_others(&mut self) {
        let (running, mut news) = self.ports.sound.others();
        let news = poll_fn(move |cx| {
            let _for_as_long = &running;
            news.poll_recv(cx)
        });
        let they_are = |names| then(move |app| app.others.are(names, Instant::now()));
        // Nobody would tell of the end of a call then.
        let end = iter([vec![]]).map(they_are);
        self.errands.start(Errand::Others, news.map(they_are).chain(end));
    }

    /// Why nobody hears them, if that is all that Live waits for.
    pub(super) fn yields(&self) -> Option<String> {
        let who = self.others.first().filter(|_| self.can_go_live())?;
        Some(format!("{who} uses the microphone"))
    }

    /// Who uses it changes with time too. They are told once why nobody hears
    /// them.
    pub(super) fn follow_others(&mut self) {
        self.others.look(Instant::now());
        match self.others.next() {
            Some(at) => {
                let looks = async move {
                    sleep_until(at).await;
                    then(|_| {})
                };
                self.errands.start(Errand::OthersCount, once(looks));
            }
            None => self.errands.cancel(&Errand::OthersCount),
        }
        if self.others.first().is_none() || !self.view.settings.live {
            self.knows_who = false;
        } else if let Some(why) = self.yields().filter(|_| !self.knows_who) {
            self.knows_who = true;
            // They know when they can speak.
            self.greets = false;
            let says = format!("{why}. I'll listen again after that.");
            self.show.stage.say(&says, now());
        }
    }

    /// The menu and the talk keys. Who uses them on a call wants to be heard
    /// all the same: it is muted already.
    pub(super) fn switch_live(&mut self, on: bool) {
        match self.yields() {
            Some(_) => self.listens_all_the_same(),
            None => self.go_live(on),
        }
    }

    pub(super) fn listens_all_the_same(&mut self) {
        self.others.let_be();
        self.greets = true;
        self.note_all_the_same();
    }

    /// What was half heard is for nobody. But what they asked for before goes
    /// on without a microphone: it may be the call itself.
    pub(super) fn yield_microphone(&mut self) {
        let goes_on = self.is_at_work() || self.live.is_in_talk();
        match goes_on && !self.live.hears_somebody() {
            true => drop(self.microphone.take_if(|microphone| microphone.is_live())),
            false => self.end_live(),
        }
    }

    /// It does something for them, and hears nothing meanwhile.
    pub(super) fn works_unheard(&self) -> bool {
        self.live != Live::Off && self.yields().is_some()
    }
}
