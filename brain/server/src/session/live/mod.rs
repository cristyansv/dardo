//! Live in this session: turning it on and off.

#[cfg(test)]
pub mod testing;

use std::cell::RefCell;
use std::rc::Rc;

use freefall_kernel::config::split_spec;
use freefall_kernel::egress::{self, ON_DEVICE_SPEECH};
use freefall_kernel::redact::redact;
use freefall_kernel::speech::Samples;
use freefall_kernel::{Config, Job};
use freefall_live::Finder;
use freefall_protocol::brain::LiveState;
use freefall_protocol::{Label, ev};
use freefall_text::text::{prefix, squash};

use super::desk::LiveDesk;
use super::planning::Planning;
use super::spoken::Spoken;
use super::trace::Trace;
use super::workplace::Workplace;
use crate::services::{Call, LiveParts};

const MAX_PROBLEM: usize = 300;

pub struct LiveMode {
    place: Rc<Workplace>,
    planning: Rc<Planning>,
    state: RefCell<State>,
}

#[derive(Default)]
enum State {
    #[default]
    Off,
    /// The user talks already. The conversation begins with what they said.
    Starting { heard: Vec<Samples>, _start: Job<()> },
    On {
        call: Box<dyn Call>,
        /// Notices when the other side hangs up.
        _end: Job<()>,
    },
}

impl LiveMode {
    pub fn new(place: Rc<Workplace>, planning: Rc<Planning>) -> LiveMode {
        LiveMode {
            place,
            planning,
            state: RefCell::default(),
        }
    }

    /// Turn it on, with the model the user picked in the app. `speak`: the app
    /// plays the model's voice.
    pub fn start(self: &Rc<Self>, picked: Option<String>, speak: bool) {
        if !matches!(*self.state.borrow(), State::Off) {
            return;
        }
        let config = &self.place.config;
        // The app cannot offer the user's own Claude Code, so whoever wants it
        // says so in the settings, and that counts.
        let wants_claude = config.named.contains("live_provider") && egress::gets_words(&config.live_provider);
        let picked = picked.filter(|_| !wants_claude);
        let allowed = self.check(picked.as_deref());
        let spec = picked.unwrap_or_else(|| config.live_provider.clone());
        if let Err(why) = allowed {
            return self.failed(&spec, &why);
        }
        let this = self.clone();
        let start = Job::spawn(async move {
            let place = &this.place;
            let parts = LiveParts {
                finder: this.finder(&spec),
                platform: place.terms.platform,
                speak,
                ultra_fast: place.terms.ultra_fast,
                ours: place.terms.ours,
            };
            match place.services.live(&spec, parts).await {
                Ok(call) => this.started(&spec, call),
                Err(why) => this.failed(&spec, &why),
            }
        });
        self.state.replace(State::Starting {
            heard: vec![],
            _start: start,
        });
    }

    /// Whether the voice and the screen may go to that model.
    fn check(&self, picked: Option<&str>) -> Result<(), String> {
        let config = &self.place.config;
        let spec = picked.unwrap_or(&config.live_provider);
        if egress::is_off(spec) {
            return Err("no model runs Live: set live_provider in ~/.config/freefall/config.toml".into());
        }
        // The app of this program knows what the user picked. Any other one
        // gets what the settings allow.
        if !self.place.terms.ours {
            egress::check(egress::Job::Live, spec, config)?;
        }
        if egress::voice_stays_local(config) && !egress::gets_words(spec) {
            let why = kept_here_by(config);
            return Err(format!("{why}: Live mode would stream your voice to its model"));
        }
        Ok(())
    }

    fn finder(self: &Rc<Self>, spec: &str) -> Finder {
        let place = &self.place;
        // Claude Code points by itself, in the screenshot that it gets when
        // something was not found.
        let pointer = (!egress::gets_words(spec)).then_some(&place.config.grounder);
        let desk = LiveDesk {
            place: place.clone(),
            planning: self.planning.clone(),
            turn: None,
            asked: Rc::default(),
            spoken: Spoken::new(place.clone(), Trace::default()).into(),
            live: Rc::downgrade(self),
        };
        desk.finder(pointer.and_then(|spec| place.services.model(spec).ok()))
    }

    fn started(self: &Rc<Self>, spec: &str, call: Box<dyn Call>) {
        if let State::Starting { heard, .. } = self.state.take() {
            heard.into_iter().for_each(|samples| call.hear(samples));
        }
        let provider = redact(call.provider().unwrap_or(spec));
        let fps = call.fps();
        let (this, ended, with) = (self.clone(), call.ended(), provider.clone());
        let end = Job::spawn(async move { this.failed(&with, &ended.await) });
        self.state.replace(State::On { call, _end: end });
        self.tell(LiveState {
            on: true,
            provider: Some(provider),
            fps,
            ..LiveState::default()
        });
        // The app drops the line that runs when it hears that nothing does.
        if !self.place.floor.is_busy() {
            self.place.client.rest(Label::Listening);
        }
    }

    fn failed(&self, spec: &str, why: &str) {
        self.state.take();
        let (spec, why) = (redact(spec), squash(&redact(why)));
        crate::log(&format!("Live is off ({spec}): {why}"));
        self.tell(LiveState {
            provider: Some(spec),
            error: Some(prefix(&why, MAX_PROBLEM).into()),
            ..LiveState::default()
        });
    }

    /// Turn it off, and with it what the conversation is doing.
    pub fn stop(&self) {
        if !matches!(self.state.take(), State::Off) {
            self.tell(LiveState::default());
        }
    }

    /// The user said that nobody is to listen any more. The app hears of it, so
    /// that it does not begin again by itself.
    pub fn mute(&self) {
        self.state.take();
        self.tell(LiveState {
            muted: Some(true),
            ..LiveState::default()
        });
    }

    /// The user stopped everything. The conversation goes on after that, with
    /// nothing of what they said before.
    pub fn halt(&self) {
        match &mut *self.state.borrow_mut() {
            State::Off => {}
            State::Starting { heard, .. } => heard.clear(),
            State::On { call, .. } => call.stop(),
        }
    }

    /// Whether somebody who types "cancel" may mean what it does or asks.
    pub fn is_at_work(&self) -> bool {
        matches!(&*self.state.borrow(), State::On { call, .. } if call.is_at_work())
    }

    /// False: it is off, and what the microphone hears is not for it.
    pub fn hear(&self, samples: &Samples) -> bool {
        match &mut *self.state.borrow_mut() {
            State::Off => return false,
            State::Starting { heard, .. } => heard.push(samples.clone()),
            State::On { call, .. } => call.hear(samples.clone()),
        }
        true
    }

    fn tell(&self, state: LiveState) {
        self.place.client.wire.tell(ev::LIVE_STATE, &state);
    }
}

/// The setting that keeps the voice on this computer.
fn kept_here_by(config: &Config) -> String {
    match ON_DEVICE_SPEECH.contains(&split_spec(&config.stt).0.as_str()) {
        true => format!("{} is in use on this Mac", config.stt),
        false => "Voice stays on this Mac is on".into(),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use freefall_live::News;
    use freefall_text::text::len;
    use serde_json::json;
    use tokio::time::sleep;

    use super::testing::{CLAUDE, config, desk, world};
    use super::*;
    use crate::session::testing::{FakeCall, World};

    fn sound(samples: usize) -> Samples {
        vec![0; samples].into()
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn hears_the_user_from_the_moment_they_turn_it_on() {
        let (world, live) = world(json!({}), config());
        world.services.call.starts_in.set(Duration::from_secs(1));
        assert!(!live.hear(&sound(1)));
        live.start(Some("gemini-live:x".into()), false);
        live.start(None, false);
        assert!(live.hear(&sound(2)) && live.hear(&sound(3)));
        sleep(Duration::from_secs(2)).await;
        assert!(live.hear(&sound(4)));
        live.halt();
        live.stop();
        live.stop();
        assert!(!live.hear(&sound(5)));
        let FakeCall {
            heard, stops, ended, ..
        } = &*world.services.call;
        assert_eq!((&*heard.borrow(), stops.get(), ended.get()), (&vec![2, 3, 4], 1, 1));
        sleep(Duration::from_millis(1)).await;
        let on = json!({"on": true, "provider": CLAUDE});
        assert_eq!(world.app.heard("live.state"), [on, json!({"on": false})]);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn it_is_at_work_only_while_it_is_on() {
        let (world, live) = world(json!({}), config());
        let at_work = &world.services.call.at_work;
        at_work.set(true);
        assert!(!live.is_at_work());
        live.start(None, false);
        sleep(Duration::from_secs(1)).await;
        assert!(live.is_at_work());
        at_work.set(false);
        assert!(!live.is_at_work());
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn what_they_said_before_a_stop_is_for_nobody_though_it_only_starts() {
        let (world, live) = world(json!({}), config());
        world.services.call.starts_in.set(Duration::from_secs(1));
        live.start(None, false);
        live.hear(&sound(1));
        live.halt();
        live.hear(&sound(2));
        sleep(Duration::from_secs(2)).await;
        assert_eq!(*world.services.call.heard.borrow(), [2]);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn the_other_side_can_hang_up() {
        let (world, live) = world(json!({}), config());
        let (hang_up, why) = tokio::sync::oneshot::channel();
        world.services.call.hangs_up.replace(Some(why));
        live.start(None, true);
        sleep(Duration::from_secs(1)).await;
        assert!(live.hear(&sound(1)));
        hang_up.send("the quota is used up".into()).unwrap();
        sleep(Duration::from_millis(1)).await;
        assert!(!live.hear(&sound(1)));
        assert_eq!(world.services.call.ended.get(), 1);
        let other = "gemini-live:other";
        assert_eq!(
            world.app.heard("live.state"),
            [
                json!({"on": true, "provider": other, "fps": 1.0}),
                json!({"on": false, "provider": other, "error": "the quota is used up"}),
            ]
        );
        live.start(None, false);
        sleep(Duration::from_secs(1)).await;
        assert!(live.hear(&sound(1)));
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn the_user_can_tell_it_to_listen_no_longer() {
        let (world, live) = world(json!({}), config());
        let desk = desk(&world, &live).await;
        desk.tell(News::Muted);
        assert!(!live.hear(&sound(1)));
        assert_eq!(world.services.call.ended.get(), 1);
        live.stop();
        sleep(Duration::from_millis(1)).await;
        let on = json!({"on": true, "provider": CLAUDE});
        let muted = json!({"on": false, "muted": true});
        assert_eq!(world.app.heard("live.state"), [on, muted]);
        live.start(None, false);
        sleep(Duration::from_secs(1)).await;
        assert!(live.hear(&sound(1)));
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn turned_off_before_it_was_on() {
        let (world, live) = world(json!({}), config());
        world.services.call.starts_in.set(Duration::from_secs(1));
        live.start(None, false);
        sleep(Duration::from_millis(1)).await;
        live.stop();
        sleep(Duration::from_secs(2)).await;
        assert_eq!(world.app.heard("live.state"), [json!({"on": false})]);
        assert!(!live.hear(&sound(1)));
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn says_why_nobody_answers_and_may_be_tried_again() {
        let (world, live) = world(json!({}), config());
        let error = format!("no\n key=sk-{} {}", "a".repeat(40), "x".repeat(400));
        world.services.call.fails.replace(Some(error));
        live.start(None, false);
        sleep(Duration::from_secs(1)).await;
        let told = &world.app.heard("live.state")[0];
        let why = told["error"].as_str().unwrap();
        assert!(
            why.starts_with("no key=") && !why.contains("aaa") && len(why) == MAX_PROBLEM,
            "{why}"
        );
        assert_eq!((&told["on"], &told["provider"]), (&json!(false), &json!(CLAUDE)));
        live.start(None, false);
        sleep(Duration::from_secs(1)).await;
        assert!(live.hear(&sound(1)));
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn the_voice_goes_where_the_user_wants() {
        let gemini = "gemini-live:gemini-live-1";
        let services = |stt: &str| Config {
            live_provider: gemini.into(),
            stt: stt.into(),
            ..config()
        };
        let mut hears_here_by_default = services("parakeet:v3");
        hears_here_by_default.named.remove("stt");
        let nobody = Config {
            live_provider: "off".into(),
            ..config()
        };
        let off = "no model runs Live: set live_provider in ~/.config/freefall/config.toml";
        let on_this_mac = "parakeet:v3 is in use on this Mac: Live mode would stream your voice to its model";
        let whisper = "Voice stays on this Mac is on: Live mode would stream your voice to its model";
        for (config, picked, error) in [
            (services("openai:whisper-1"), None, ""),
            (services("openai:whisper-1"), Some("openai-realtime:x"), ""),
            (services("parakeet:v3"), None, on_this_mac),
            (services("whisper-local"), Some("openai-realtime:x"), whisper),
            (services("parakeet:v3"), Some(CLAUDE), ""),
            (hears_here_by_default, None, ""),
            (config(), Some(gemini), ""),
            (nobody, None, off),
        ] {
            let (world, live) = world(json!({}), config);
            live.start(picked.map(Into::into), false);
            sleep(Duration::from_secs(1)).await;
            let state = &world.app.heard("live.state")[0];
            assert_eq!(state["error"].as_str().unwrap_or_default(), error, "{picked:?}");
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn an_app_the_user_did_not_start_cannot_pick_who_listens() {
        let mut settings = config();
        settings.live_provider = "gemini-live:gemini-live-1".into();
        settings.stt = "openai:whisper-1".into();
        let world = World::from_outside(json!({}), settings);
        let live = world.session.live.clone();
        for picked in [Some("openai-realtime:x".into()), None] {
            live.start(picked, false);
            sleep(Duration::from_secs(1)).await;
        }
        let states = world.app.heard("live.state");
        let why = states[0]["error"].as_str().unwrap();
        assert!(
            why.starts_with("live provider 'openai-realtime:x' is not allowed"),
            "{why}"
        );
        assert_eq!(states[1]["on"], true);
    }

    /// Their screen goes to nobody but the one they asked for.
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn who_picks_another_model_does_not_get_the_usual_one() {
        let (world, live) = world(json!({}), Config::default());
        let picked = "openai-realtime:x";
        live.start(Some(picked.into()), false);
        sleep(Duration::from_secs(1)).await;
        assert_eq!(world.app.heard("live.state")[0]["provider"], picked);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn no_other_model_sees_the_screen_with_claude_code() {
        let grounder = "gemini-computer-use:x".to_owned();
        let gemini = Config {
            live_provider: "gemini-live:gemini-live-1".into(),
            ..Config::default()
        };
        for (config, asks) in [(config(), false), (gemini, true)] {
            let config = Config {
                grounder: grounder.clone(),
                ..config
            };
            let (world, live) = world(json!({}), config);
            desk(&world, &live).await;
            assert_eq!(world.services.asked.borrow().contains(&grounder), asks);
        }
    }
}
