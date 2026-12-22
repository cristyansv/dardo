//! The user talks: with the keys held, or all the time with Live.

use freefall_data::Lack;
use freefall_protocol::Label;
use freefall_voice::{Access, Permission};

use super::live::Live;
use super::{App, missing};
use crate::microphone::{Microphone, News};
use crate::notice::Notice;
use crate::show::now;

impl App {
    pub(super) fn talk(&mut self, on: bool) {
        if on {
            // Not another word of Freefall while they speak.
            self.ports.sound.hush();
            self.show.stage.user_begins();
        }
        // Live hears them anyway.
        let begins = on && self.live == Live::Off;
        self.wants.talks = begins && self.can_begin(false) && self.may_hear();
    }

    /// Whether the user can be heard, or soon. If not, they know what to do.
    pub(super) fn can_begin(&mut self, live: bool) -> bool {
        self.try_again();
        let asks = self.asks(live);
        if asks {
            self.mention(&Notice::line("First see what is sent"));
        } else if self.open.is_none() {
            self.mention(&Notice::line("Still starting"));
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
        let is_heard = wanted == Some(false) || self.live != Live::Off;
        let stage = &mut self.show.stage;
        stage.microphone(is_heard, now());
        if !is_heard {
            stage.level(0.0);
        }
    }

    fn listen(&mut self, is_live: bool) {
        let Some(open) = &mut self.open else { return };
        if self.microphone.is_some() {
            // They speak again before the last of it was heard.
            open.session.end_of_speech();
        }
        if !is_live && self.tasks.active().is_none() {
            open.look();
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
            News::Sound {
                samples,
                level,
                is_back,
            } => {
                if self.begins_live() {
                    self.begin_live();
                }
                self.pass_on(&samples, level);
                if is_back {
                    // It does not say any more that there is none.
                    self.show.stage.user_begins();
                }
            }
            News::Silent => {
                let is_busy = matches!(self.view.doing, Some(Label::Thinking | Label::Working | Label::Asking));
                // One that Live tries only is lost in a moment.
                if !is_busy && !self.begins_live() {
                    self.mention(&Notice::line("No microphone audio"));
                }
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
                if !said.is_empty() {
                    self.spoken(said);
                }
                self.notify(&Notice::new(
                    "Microphone stopped",
                    format!("The microphone stopped: {why}."),
                ));
            }
        }
    }

    fn spoken(&mut self, said: Vec<i16>) {
        self.said = said;
        if let Some(open) = &self.open {
            open.session.end_of_speech();
        }
    }
}
