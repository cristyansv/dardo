//! Live goes on whenever it can. What is missing is looked for without the
//! user, and what failed is tried again.

use std::time::Duration;

use freefall_kernel::Config;
use freefall_kernel::egress::{gets_words, is_off, voice_stays_local};
use freefall_protocol::brain::LiveState;
use freefall_stage::keys::{Cap, Keys};
use freefall_voice::{Access, Permission};
use futures_util::stream::{once, unfold};
use tokio::time::{Instant, sleep};

use super::{App, Errand, then};
use crate::microphone::Microphone;
use crate::notice::Notice;
use crate::show::now;

/// How often to look whether macOS allows it now, which does not say so.
const PERMISSIONS: Duration = Duration::from_secs(2);
/// Whether whoever answers is ready now. A program is started for that.
const PROVIDERS: Duration = Duration::from_secs(10);

/// The longest pause before a microphone is tried again, which costs little.
const MICROPHONE: Duration = Duration::from_secs(10);
/// Before a brain is, or Live in it.
const BRAIN: Duration = Duration::from_secs(60);

/// On a phone call they are silent for so long while the other one talks.
const RECENT: Duration = Duration::from_secs(10);
/// The longest wait for an answer. Some services do not say that they have none.
const ANSWERS: Duration = Duration::from_secs(60);

/// How far the brain is with it.
#[derive(Debug, PartialEq, Default)]
pub(super) enum Live {
    #[default]
    Off,
    Starts,
    On {
        with: String,
        /// How many pictures a second they get.
        fps: Option<f64>,
        voice: Voice,
    },
}

/// What it hears of anybody.
#[derive(Debug, PartialEq)]
pub(super) enum Voice {
    Nobody,
    Talks,
    Talked {
        until: Instant,
        /// The brain is through with it, whether it was for it or not.
        is_answered: bool,
    },
}

impl Live {
    /// It hears them.
    pub fn is_on(&self) -> bool {
        matches!(self, Live::On { .. })
    }

    /// Somebody talks, and nobody knows yet what it is.
    pub fn hears_somebody(&self) -> bool {
        matches!(
            self,
            Live::On {
                voice: Voice::Talks,
                ..
            }
        )
    }

    /// Somebody talks, or did a moment ago.
    pub fn is_talked_to(&self) -> bool {
        match self {
            Live::On { voice, .. } => match voice {
                Voice::Nobody => false,
                Voice::Talks => true,
                Voice::Talked { until, .. } => until.elapsed() <= RECENT,
            },
            Live::Off | Live::Starts => false,
        }
    }

    /// Somebody talks, or what they said may still be for it.
    pub fn is_in_talk(&self) -> bool {
        match self {
            Live::On { voice, .. } => match voice {
                Voice::Nobody => false,
                Voice::Talks => true,
                Voice::Talked { until, is_answered } => !is_answered && until.elapsed() < ANSWERS,
            },
            Live::Off | Live::Starts => false,
        }
    }

    pub fn hears(&mut self, talks: bool) {
        if let Live::On { voice, .. } = self {
            *voice = match talks {
                true => Voice::Talks,
                false => Voice::Talked {
                    until: Instant::now(),
                    is_answered: false,
                },
            };
        }
    }

    /// What they said without internet is answered from now on.
    pub fn can_answer(&mut self) {
        if let Live::On {
            voice: Voice::Talked {
                until,
                is_answered: false,
            },
            ..
        } = self
        {
            *until = Instant::now();
        }
    }

    /// The brain is through with all that they said until now.
    pub fn answers(&mut self) {
        if let Live::On {
            voice: Voice::Talked { is_answered, .. },
            ..
        } = self
        {
            *is_answered = true;
        }
    }
}

/// What it cannot begin without.
enum Need {
    /// The app hears when it is there: the yes of the user, a session, the end
    /// of a pause.
    News,
    /// Nobody tells the app when macOS allows it.
    Permission,
    /// Nor when they have signed in.
    Provider,
    /// It comes by itself.
    SpeechModel,
    /// Only Live needs it.
    Own(Notice),
}

/// At a screen on the desk, for example.
pub(super) fn lid_is_closed() -> Notice {
    Notice::new(
        "I can't hear you: the lid is closed",
        "With the lid closed, this Mac turns its own microphone off. Connect a headset, pick another microphone in Settings, or open the lid.",
    )
}

impl App {
    /// The switch, which stays as they leave it.
    pub(super) fn go_live(&mut self, on: bool) {
        let opens = (self.talk_keys.as_ref().ok()).map(|keys| (keys.to_string(), keys.keys()));
        self.switched_by_esc = None;
        self.switch(on, opens);
    }

    /// In a terminal Esc twice is an everyday gesture. So it mutes only who
    /// talks, as on a phone call, and unmutes only what it muted.
    pub(super) fn does_esc_switch(&self) -> bool {
        match (self.view.settings.live, self.switched_by_esc) {
            (true, at) => self.live.is_talked_to() || at.is_some_and(|at| at.elapsed() <= RECENT),
            (false, at) => at.is_some(),
        }
    }

    pub(super) fn switch_with_esc(&mut self) {
        self.switched_by_esc = Some(Instant::now());
        let esc = Cap {
            sign: None,
            name: "esc".into(),
        };
        self.switch(!self.view.settings.live, Some(("Esc twice".into(), Keys::Twice(esc))));
    }

    /// `opens`: what they press to be heard again, and what that is called.
    fn switch(&mut self, on: bool, opens: Option<(String, Keys)>) {
        self.change(move |settings| settings.live = on);
        self.greets = on;
        if !on {
            let stage = &mut self.show.stage;
            return match opens {
                Some((called, keys)) => stage.say_keys(["Muted. Press ", &called, " to unmute."], keys, now()),
                None => stage.say("Muted. The menu of Freefall turns Live on again.", now()),
            };
        }
        if !self.can_begin(true) {
            return;
        }
        if self.ports.mac.access(Permission::Microphone) == Access::NotAsked {
            self.allow();
        } else if let Some(why) = self.problem().map(|problem| problem.notice).or(self.live_waits()) {
            self.notify(&why);
        }
    }

    pub(super) fn goes_live(&self) -> bool {
        self.can_go_live() && self.others.first().is_none()
    }

    /// Unless another app has the microphone. Once it has begun, only what
    /// breaks it ends it.
    pub(super) fn can_go_live(&self) -> bool {
        self.view.settings.live && !self.rehearses() && (self.live != Live::Off || self.need().is_none())
    }

    /// Why nobody hears them, when that is no problem of the whole app.
    pub(super) fn live_waits(&self) -> Option<Notice> {
        if self.is_shut() {
            return Some(lid_is_closed());
        }
        if !self.view.settings.live || self.live != Live::Off || self.yields().is_some() {
            return None;
        }
        match self.need() {
            Some(Need::Own(why)) => Some(why),
            Some(Need::SpeechModel) => Some(self.no_speech_model()),
            Some(Need::News) | None => self.setback.clone(),
            Some(Need::Permission | Need::Provider) => None,
        }
    }

    /// The first thing that is missing.
    fn need(&self) -> Option<Need> {
        let Some(thinker) = self.thinker.as_ref().filter(|_| self.agreed(true)) else {
            return Some(Need::News);
        };
        let (config, view) = (&thinker.config, &self.view);
        if !view.lacks.is_empty() {
            Some(Need::Permission)
        } else if thinker.brain.is_err() || self.is_not_ready(&config.live_provider).is_some() {
            Some(Need::Provider)
        } else if self.open.is_none() || view.providers.is_empty() || self.errands.is_under_way(&Errand::Again) {
            Some(Need::News)
        } else {
            let own = nobody_talks(config).or(keeps_voice(config)).map(Need::Own);
            own.or_else(|| self.is_deaf_in_live(config).then_some(Need::SpeechModel))
        }
    }

    /// Looks for what nobody would tell.
    pub(super) fn look_for_needs(&mut self) {
        let need = self
            .need()
            .filter(|_| self.view.settings.live && self.live == Live::Off);
        let permission = matches!(need, Some(Need::Permission));
        self.look_while(permission, Errand::Lacks, PERMISSIONS, App::look_at_permissions);
        // They may bring Claude Code by themselves, before anything else.
        let provider = matches!(need, Some(Need::Provider)) || self.missing_of_claude().is_some();
        self.look_while(provider, Errand::SignIn, PROVIDERS, App::look_for_provider);
    }

    fn no_speech_model(&self) -> Notice {
        let comes = "The speech model is on its way. With it this Mac writes down what you say.";
        let how = self.why_it_did_not_come().map_or(comes, String::as_str);
        Notice::new("Live waits for its speech model", how)
    }

    pub(super) fn look_while(&mut self, is_missing: bool, kind: Errand, every: Duration, look: fn(&mut App)) {
        if !is_missing {
            self.errands.cancel(&kind);
        } else if !self.errands.is_under_way(&kind) {
            let looks = unfold((), move |()| async move {
                sleep(every).await;
                Some((then(look), ()))
            });
            self.errands.start(kind, looks);
        }
    }

    fn look_for_provider(&mut self) {
        match self.thinker.as_ref().is_some_and(|thinker| thinker.brain.is_err()) {
            // This one stays, with what it says, until there is another.
            true => self.mind.again(),
            false => self.look_at_models(),
        }
    }

    /// What failed is tried again after a pause. The answer is how many times
    /// it failed in a row: nobody has to hear of each.
    pub(super) fn try_later(&mut self, longest: Duration) -> u32 {
        let pause = self.patience.failed(Instant::now(), longest);
        let again = async move {
            sleep(pause).await;
            then(App::once_more)
        };
        self.errands.start(Errand::Again, once(again));
        self.patience.failures()
    }

    fn once_more(&mut self) {
        self.errands.cancel(&Errand::Again);
        self.look_at_permissions();
        // Without a thinker it is their settings file, which they put right.
        self.broken.take_if(|_| self.thinker.is_some());
    }

    pub(super) fn brain_failed(&mut self) -> u32 {
        self.try_later(BRAIN)
    }

    /// With the first sound: no brain waits at a microphone that gives none.
    pub(super) fn begins_live(&self) -> bool {
        self.live == Live::Off && self.microphone.as_ref().is_some_and(Microphone::is_live)
    }

    pub(super) fn begin_live(&mut self) {
        self.looks();
        let Some(open) = &self.open else { return };
        open.session.start_live(self.view.settings.speaks);
        self.live = Live::Starts;
        self.setback = None;
    }

    /// It begins again by itself if the user still wants it.
    pub(super) fn end_live(&mut self) {
        self.microphone.take_if(|microphone| microphone.is_live());
        if std::mem::take(&mut self.live) != Live::Off {
            self.ports.sound.hush();
            if let Some(open) = &self.open {
                open.session.stop_live();
            }
            if self.is_unheard {
                self.misheard();
            }
        }
    }

    pub(super) fn lost_live_microphone(&mut self, why: &str) {
        self.end_live();
        let notice = Notice::new(
            "Live waits for the microphone",
            format!("The microphone stopped: {why}. Live goes on when it is back."),
        );
        // While devices change it is gone for a moment, which is no news.
        if self.try_later(MICROPHONE) == 2 {
            self.notify(&Notice::line(&notice.short));
        }
        self.setback = Some(notice);
    }

    pub(super) fn follow_live(&mut self, state: LiveState) {
        if self.live == Live::Off {
            if let Some(open) = self.open.as_ref().filter(|_| state.on) {
                // The user changed their mind meanwhile.
                open.session.stop_live();
            }
        } else if let Some(why) = state.error {
            self.live_failed(why);
        } else if state.on {
            let with = state.provider.unwrap_or_default();
            let model = with.split_once(':').map_or(&*with, |(_, model)| model);
            self.live = Live::On {
                with: model.into(),
                fps: state.fps,
                voice: Voice::Nobody,
            };
        } else if state.muted == Some(true) {
            self.go_live(false);
        }
    }

    fn live_failed(&mut self, why: String) {
        let had_begun = matches!(self.live, Live::On { .. });
        self.end_live();
        let notice = Notice::new("Live stopped", why);
        if self.try_later(BRAIN) == 1 || had_begun {
            self.notify(&notice);
        }
        self.setback = Some(notice);
        // They may have to sign in again.
        self.look_at_models();
    }
}

/// The model that thinks runs on this Mac, or the user wants none for Live.
fn nobody_talks(config: &Config) -> Option<Notice> {
    is_off(&config.live_provider).then(|| {
        Notice::new(
            "No model runs Live",
            "Name one as live_provider in ~/.config/freefall/config.toml, or hold the talk keys while you speak.",
        )
    })
}

/// The user chose that their voice does not leave, and Live would send it.
fn keeps_voice(config: &Config) -> Option<Notice> {
    let (stt, live) = (&config.stt, &config.live_provider);
    let keeps = voice_stays_local(config) && !gets_words(live);
    keeps.then(|| {
        Notice::new(
            "Your voice stays here: Live is off",
            format!(
                "Live with {live} hears your voice, and you chose {stt} so that it stays on this Mac. Name another \
                 live_provider or stt in ~/.config/freefall/config.toml."
            ),
        )
    })
}
