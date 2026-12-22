//! The user talks: with the keys held, or all the time with Live.

use freefall_kernel::egress::{gets_words, voice_stays_local};
use freefall_protocol::Label;
use freefall_protocol::brain::LiveState;
use freefall_voice::{Access, Permission};

use super::{App, missing};
use crate::microphone::{Microphone, News};
use crate::notice::Notice;
use crate::show::now;

impl App {
    pub(super) fn talk(&mut self, on: bool) {
        if on {
            // Not another word of Freefall while they speak.
            self.ports.sound.hush();
        }
        if !on || self.wants.live {
            self.wants.talks = false;
            return;
        }
        self.try_again();
        if self.asks() {
            return self.mention(&Notice::line("First see what is sent"));
        }
        if self.open.is_none() {
            self.mention(&Notice::line("Still starting"));
        }
        self.wants.talks = self.may_hear();
    }

    pub(super) fn go_live(&mut self, on: bool) {
        if !on {
            self.wants.live = false;
            return;
        }
        self.try_again();
        if let Some(why) = self.keeps_voice() {
            return self.notify(&why);
        }
        self.wants.live = self.may_hear();
    }

    /// The user chose that their voice does not leave, and Live would send it.
    fn keeps_voice(&self) -> Option<Notice> {
        let config = &self.thinker.as_ref()?.config;
        let keeps = voice_stays_local(config) && !gets_words(&config.live_provider);
        keeps.then(|| {
            let (stt, live) = (&config.stt, &config.live_provider);
            Notice::new(
                "Your voice stays here: Live is off",
                format!(
                    "Live with {live} hears your voice, and you chose {stt} so that it stays on this Mac. \
                     Pick another speech recognition in Settings > Voice, or another model for Live."
                ),
            )
        })
    }

    fn may_hear(&mut self) -> bool {
        let access = self.ports.mac.access(Permission::Microphone);
        self.deaf = matches!(access, Access::Denied | Access::Restricted);
        if self.deaf {
            self.notify(&missing(freefall_data::Lack::Microphone).notice);
        }
        !self.deaf
    }

    /// Opens and closes the microphone as the user wants it.
    pub(super) fn follow_voice(&mut self) {
        let goes_live = self.wants.live && self.agreed(true) && !self.rehearses();
        let wanted = match self.open {
            None => None,
            Some(_) if self.wants.talks => Some(false),
            Some(_) => goes_live.then_some(true),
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
        let stage = &mut self.show.stage;
        stage.microphone(wanted.is_some(), now());
        if wanted.is_none() {
            stage.level(0.0);
        }
    }

    fn listen(&mut self, is_live: bool) {
        let Some(open) = &mut self.open else { return };
        if self.microphone.is_some() {
            // They speak again before the last of it was heard.
            open.session.end_of_speech();
        }
        if self.tasks.active().is_none() {
            open.look();
        }
        let settings = &self.view.settings;
        if is_live {
            open.session.start_live(settings.speaks);
        }
        let device = self.ports.sound.listen(settings.microphone.as_deref());
        self.microphone = Some(Microphone::new(device, is_live));
    }

    /// It begins again by itself if the user still wants it.
    pub(super) fn end_live(&mut self) {
        if self.microphone.take_if(|microphone| microphone.is_live()).is_some() {
            self.live = None;
            self.ports.sound.hush();
            if let Some(open) = &self.open {
                open.session.stop_live();
            }
        }
    }

    pub(super) fn pass_on(&mut self, samples: &[i16], level: f64) {
        if let Some(open) = &self.open {
            open.session.hear(samples);
        }
        self.show.stage.level(level);
    }

    pub(super) fn heard(&mut self, news: News) {
        match news {
            News::Sound { samples, level, .. } => {
                self.pass_on(&samples, level);
                // It does not say any more that there is none.
                self.show
                    .stage
                    .label(self.view.doing.unwrap_or(Label::Listening), now());
            }
            News::Silent => {
                let is_busy = matches!(self.view.doing, Some(Label::Thinking | Label::Working | Label::Asking));
                if !is_busy {
                    self.mention(&Notice::line("No microphone audio"));
                }
            }
            News::Said(said) => {
                self.microphone = None;
                self.spoken(said);
            }
            News::Lost { why, said } => {
                let short = match self.wants.live {
                    true => "Microphone stopped: Live is off",
                    false => "Microphone stopped",
                };
                (self.wants.live, self.wants.talks) = (false, false);
                self.end_live();
                self.microphone = None;
                // The reason is the last thing on the pill.
                self.follow_voice();
                if !said.is_empty() {
                    self.spoken(said);
                }
                self.notify(&Notice::new(short, format!("The microphone stopped: {why}.")));
            }
        }
    }

    fn spoken(&mut self, said: Vec<i16>) {
        self.said = said;
        if let Some(open) = &self.open {
            open.session.end_of_speech();
        }
    }

    pub(super) fn follow_live(&mut self, state: LiveState) {
        let hears = self.microphone.as_ref().is_some_and(Microphone::is_live);
        if let Some(why) = state.error {
            self.wants.live = false;
            self.follow_voice();
            self.notify(&Notice::new("Live is off", why));
        } else if state.on && hears {
            let with = state.provider.unwrap_or_default();
            let model = with.split_once(':').map_or(&*with, |(_, model)| model);
            self.live = Some((model.into(), state.fps));
        } else if state.on
            && let Some(open) = &self.open
        {
            // The user changed their mind meanwhile.
            open.session.stop_live();
        }
    }
}
