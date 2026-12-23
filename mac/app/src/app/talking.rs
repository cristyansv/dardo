//! The user talks: with the keys held, or all the time with Live.

use std::time::Duration;

use freefall_data::Lack;
use freefall_protocol::Label;
use freefall_protocol::media::RATE;
use freefall_stage::Touch;
use freefall_voice::{Access, Permission};
use tokio::time::Instant;

use super::live::{Live, lid_is_closed};
use super::{App, missing};
use crate::microphone::{Microphone, News};
use crate::notice::Notice;
use crate::show::now;

/// Keys that go up so soon were not held.
const TAP: Duration = Duration::from_millis(300);
/// As much sound as a microphone gives at once, in samples.
const CHUNK: usize = RATE as usize / 50;
/// So many of them without a voice, and whatever somebody was saying is over: three seconds.
const SILENCE: usize = 150;

impl App {
    pub(super) fn talk(&mut self, on: bool) {
        if !on {
            let pressed = self.wants.pressed.take();
            return match pressed.is_some_and(|pressed| pressed.elapsed() < TAP) {
                true => self.tapped(),
                false => self.wants.talks = false,
            };
        }
        // Not another word of Freefall while they speak.
        self.ports.sound.hush();
        self.show.stage.user_begins();
        if self.works_unheard() {
            // The keys can open the microphone only for something new, and that
            // would end what it does.
            return self.listens_all_the_same();
        }
        // Live hears them anyway.
        self.wants.talks = self.live == Live::Off && self.can_begin(false) && self.may_hear();
        // Before they agree there is nothing to turn off.
        self.wants.pressed = (!self.asks(false)).then(Instant::now);
    }

    /// They went on to press something else with it.
    pub(super) fn meant_another_key(&mut self) {
        self.wants.pressed = None;
        self.talk(false);
    }

    /// The talk keys are the switch of Live too.
    fn tapped(&mut self) {
        if std::mem::take(&mut self.wants.talks) {
            self.microphone.iter_mut().for_each(Microphone::goes_live);
            if let Some(open) = &self.open {
                // It forgets what it heard: nobody says anything in a tap.
                open.session.stop_live();
            }
        }
        self.switch_live(!self.view.settings.live);
    }

    /// Whether the user can be heard, or soon. If not, they know what to do.
    pub(super) fn can_begin(&mut self, live: bool) -> bool {
        self.try_again();
        let asks = self.asks(live);
        if asks {
            self.notify(&Notice::line("First see what is sent"));
        } else if self.open.is_none() {
            self.notify(&Notice::line("Still starting"));
        }
        !asks
    }

    fn may_hear(&mut self) -> bool {
        let access = self.ports.mac.access(Permission::Microphone);
        self.deaf = matches!(access, Access::Denied | Access::Restricted);
        if self.deaf {
            self.notify(&missing(Lack::Microphone).notice);
        }
        !self.deaf
    }

    /// Opens and closes the microphone as the user wants it.
    pub(super) fn follow_voice(&mut self) {
        if self.yields().is_some() {
            self.yield_microphone();
        }
        // The last of what they said with the keys comes first.
        let is_free = self.microphone.as_ref().is_none_or(Microphone::is_live);
        let wanted = match self.open {
            None => None,
            Some(_) if self.wants.talks => Some(false),
            Some(_) => (is_free && self.goes_live()).then_some(true),
        };
        let hears = self.microphone.as_ref().filter(|microphone| microphone.is_open());
        let hears = hears.map(Microphone::is_live);
        if wanted != hears {
            if hears == Some(true) {
                self.end_live();
            }
            if let Some(microphone) = &mut self.microphone {
                microphone.release();
            }
            if let Some(is_live) = wanted {
                self.listen(is_live);
            }
        }
        let is_heard = wanted.is_some_and(|is_live| !is_live || self.live != Live::Off) && !self.is_shut();
        let hears = self.hears();
        let stage = &mut self.show.stage;
        stage.hears(hears, now());
        stage.microphone(is_heard, now());
        if !is_heard {
            stage.level(0.0);
        }
    }

    fn listen(&mut self, is_live: bool) {
        let Some(open) = &self.open else { return };
        if self.microphone.is_some() {
            // They speak again before the last of it was heard.
            open.session.end_of_speech();
        }
        if !is_live {
            self.looks();
        }
        let device = self.ports.sound.listen(self.view.settings.microphone.as_deref());
        self.microphone = Some(Microphone::new(device, is_live));
    }

    pub(super) fn pass_on(&mut self, samples: &[i16], level: f64) {
        if let Some(open) = &self.open {
            open.session.hear(samples);
        }
        self.show.stage.level(level);
    }

    pub(super) fn heard(&mut self, news: News) {
        let is_live = self.microphone.as_ref().is_some_and(Microphone::is_live);
        match news {
            News::Opened(name) => self.mind.phrases.hear_with(name),
            News::Hears => self.greet(),
            News::Sound {
                samples,
                level,
                is_back,
            } => {
                if is_back {
                    // It does not say any more that there is none.
                    self.show.stage.user_begins();
                }
                if self.begins_live() {
                    self.begin_live();
                }
                self.greet();
                self.pass_on(&samples, level);
            }
            News::Silent if self.begins_live() => {
                // One that Live tries only is lost in a moment.
            }
            News::Silent => {
                self.falls_silent();
                self.is_not_heard("No microphone audio");
            }
            News::Shut => {
                self.greets = is_live;
                self.falls_silent();
                self.is_not_heard(&lid_is_closed().short);
            }
            News::Said(said) => {
                self.microphone = None;
                self.spoken(said);
            }
            News::Lost { why, .. } if is_live => self.lost_live_microphone(&why),
            News::Lost { why, said } => {
                self.wants.talks = false;
                self.microphone = None;
                // The reason is the last thing on the pill.
                self.follow_voice();
                match said.is_empty() {
                    true => self.misheard(),
                    false => self.spoken(said),
                }
                self.notify(&Notice::new(
                    "Microphone stopped",
                    format!("The microphone stopped: {why}."),
                ));
            }
        }
    }

    /// No sound comes any more. The brain would wait for the end of what they were saying: it knows only by the sound
    /// that time goes by.
    fn falls_silent(&self) {
        if let Some(open) = self.open.as_ref().filter(|_| self.live.is_on()) {
            (0..SILENCE).for_each(|_| open.session.hear(&[0; CHUNK]));
        }
    }

    /// They turned Live on, and can speak from now on.
    fn greet(&mut self) {
        let can_speak = self.live != Live::Off && self.hears();
        if can_speak && std::mem::take(&mut self.greets) {
            self.show.stage.say("Listening", now());
        }
    }

    /// While the agent is at work, they wait for something else.
    fn is_not_heard(&mut self, why: &str) {
        if !matches!(self.view.doing, Some(Label::Thinking | Label::Working | Label::Asking)) {
            self.notify(&Notice::line(why));
        }
    }

    pub(super) fn is_shut(&self) -> bool {
        self.microphone.as_ref().is_some_and(Microphone::is_shut)
    }

    fn hears(&self) -> bool {
        self.microphone.as_ref().is_some_and(Microphone::hears)
    }

    fn spoken(&mut self, said: Vec<i16>) {
        self.said = said;
        if let Some(open) = &self.open {
            open.session.end_of_speech();
            self.is_unheard = true;
        }
    }

    /// Nobody will ever know what they said, and that is no yes to what is
    /// about to happen.
    pub(super) fn misheard(&mut self) {
        self.is_unheard = false;
        let stage = &mut self.show.stage;
        if stage.in_silence() == Touch::Yes {
            stage.answered(false, now());
            self.answers(false);
        }
    }
}
