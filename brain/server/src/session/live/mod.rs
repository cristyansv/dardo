//! Live in this session: turning it on and off.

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
        let picked = picked.filter(|_| !egress::gets_words(&config.live_provider));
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
                clock: place.clock,
                platform: place.terms.platform,
                speak,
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

    fn finder(&self, spec: &str) -> Finder {
        let place = &self.place;
        // Claude Code points by itself, in the screenshot that it gets when
        // something was not found.
        let pointer = (!egress::gets_words(spec)).then_some(&place.config.grounder);
        let desk = LiveDesk {
            place: place.clone(),
            planning: self.planning.clone(),
            turn: None,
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

    /// The user stopped everything. The conversation goes on after that.
    pub fn halt(&self) {
        if let State::On { call, .. } = &*self.state.borrow() {
            call.stop();
        }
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
    use std::mem::take;
    use std::time::Duration;

    use freefall_kernel::testing::{Reply, ScriptedModel};
    use freefall_live::{Desk, News, Ordered};
    use freefall_protocol::Origin;
    use freefall_text::text::len;
    use serde_json::{Value, json};
    use tokio::time::{sleep, timeout};

    use super::*;
    use crate::session::calls::Call as Asked;
    use crate::session::desk::MAX_WORDS;
    use crate::session::insert::insert;
    use crate::session::planning::Wanted;
    use crate::session::refusal::BUSY;
    use crate::session::reported::name;
    use crate::session::testing::{FakeCall, World};

    const CLAUDE: &str = "claude-code:opus";

    fn config() -> Config {
        Config {
            live_provider: CLAUDE.into(),
            stt: "parakeet:v3".into(),
            risk_threshold: 1.1,
            ..Config::default()
        }
    }

    fn world(asked: Value, config: Config) -> (World, Rc<LiveMode>) {
        let world = World::with(asked, ScriptedModel::new(["press tab\ndone \"did it\"\n"]), config);
        let live = world.session.live.clone();
        (world, live)
    }

    /// Turned on, and what the model may use.
    async fn desk(world: &World, live: &Rc<LiveMode>) -> Rc<dyn Desk> {
        live.start(None, false);
        sleep(Duration::from_secs(1)).await;
        let finder = world.services.finder.borrow();
        finder.as_ref().unwrap().desk.clone()
    }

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
            stt: stt.into(),
            ..Config::default()
        };
        let on_this_mac = "parakeet:v3 is in use on this Mac: Live mode would stream your voice to its model";
        let whisper = "Voice stays on this Mac is on: Live mode would stream your voice to its model";
        for (config, picked, error) in [
            (services("openai:whisper-1"), None, ""),
            (services("openai:whisper-1"), Some("openai-realtime:x"), ""),
            (services("parakeet:v3"), None, on_this_mac),
            (services("whisper-local"), Some("openai-realtime:x"), whisper),
            (services("parakeet:v3"), Some(CLAUDE), ""),
            (config(), Some(gemini), ""),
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

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn no_other_model_sees_the_screen_with_claude_code() {
        let grounder = Config::default().grounder;
        for (config, asks) in [(config(), false), (Config::default(), true)] {
            let (world, live) = world(json!({}), config);
            desk(&world, &live).await;
            assert_eq!(world.services.asked.borrow().contains(&grounder), asks);
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn the_app_shows_the_conversation() {
        let (world, live) = world(json!({}), config());
        let desk = desk(&world, &live).await;
        desk.begins();
        desk.tell(News::Talking(true));
        desk.tell(News::Heard {
            words: format!("{}the end", "x".repeat(MAX_WORDS)),
            complete: false,
        });
        desk.tell(News::Says("Done.".into()));
        desk.tell(News::Found((100, 50)));
        sleep(Duration::from_millis(1)).await;
        let app = &world.app;
        let activity = [("agent", false), ("user", true)].map(|(who, active)| json!({"who": who, "active": active}));
        assert_eq!(app.heard("live.activity"), activity);
        let said = &app.heard("live.transcript")[0];
        assert_eq!((&said["role"], &said["final"]), (&json!("user"), &json!(false)));
        let words = said["text"].as_str().unwrap();
        assert!(len(words) == MAX_WORDS && words.ends_with("the end"));
        assert_eq!(app.heard("say"), [json!({"text": "Done."})]);
        let circle = json!({"shape": "circle", "x": 86, "y": 36, "w": 28, "h": 28, "ttl_ms": 900});
        assert_eq!(app.heard("ink.draw"), [circle]);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn the_app_plays_the_models_voice() {
        let (world, live) = world(json!({}), config());
        let desk = desk(&world, &live).await;
        for sound in [b"ab", b"cd"] {
            desk.tell(News::Voice(sound.into()));
        }
        for complete in [false, true] {
            let words = "On it.".into();
            desk.tell(News::Answers { words, complete });
        }
        desk.tell(News::Hush);
        desk.tell(News::Problem("no quota".into()));
        sleep(Duration::from_millis(1)).await;
        let app = &world.app;
        assert_eq!(app.heard("VoiceOut"), [json!([1, [97, 98]]), json!([2, [99, 100]])]);
        assert_eq!(
            app.heard("live.transcript"),
            [false, true].map(|last| json!({"role": "agent", "text": "On it.", "final": last}))
        );
        let hush = json!({"who": "agent", "active": false, "interrupted": true});
        assert_eq!(app.heard("live.activity"), [hush]);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn its_lines_run_in_one_turn() {
        let (world, live) = world(json!({}), config());
        let desk = desk(&world, &live).await;
        let turn = desk.take_turn().unwrap();
        assert!(desk.take_turn().is_none() && desk.delegate("x").is_err());
        assert_eq!(turn.act("press tab").await.unwrap().to_string(), "press tab (ok)");
        world.app.fails.borrow_mut().push_back("stale_target");
        assert!(!turn.act("press enter").await.unwrap().ran());
        assert!(turn.act("nonsense 12").await.is_err());
        assert_eq!(world.app.labels(), ["Working"]);
        drop(turn);
        sleep(Duration::from_millis(1)).await;
        assert_eq!(world.app.labels(), ["Working", "Listening"]);
        assert_eq!(world.app.lines(), ["press tab", "press return"]);
        world.place.screen.held(Some("a password".into())).unwrap();
        let why = desk.take_turn().unwrap().act("press tab").await.unwrap_err();
        assert!(why.contains("a password"), "{why}");
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn an_order_that_says_it_all_runs_by_itself() {
        let (world, live) = world(json!({"mode": "drive"}), config());
        let desk = desk(&world, &live).await;
        let next = desk.order("next song").unwrap();
        assert!(world.app.lines().is_empty(), "the user may go on");
        assert!(next.is_harmless && !desk.order("close the tab").is_some_and(|order| order.is_harmless));
        assert_eq!(next.run.await, Ordered::Done("press nexttrack (ok)".into()));
        assert_eq!(world.app.lines(), ["press nexttrack"]);
        world.app.fails.borrow_mut().push_back("open_not_found");
        assert_eq!(desk.order("open Cosmonaut").unwrap().run.await, Ordered::Unknown);
        assert!(desk.order("open the letter from Ana and answer it").is_none());
        let _turn = desk.take_turn().unwrap();
        let busy = desk.order("next song").unwrap().run.await;
        assert_eq!(busy, Ordered::Failed(BUSY.into()));
    }

    /// Both work line by line, and people talk beside them.
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn live_and_a_program_go_on_from_their_own_lines_only() {
        let (world, live) = world(json!({"capabilities": ["draw"]}), config());
        let desk = desk(&world, &live).await;
        let live = async |line: &str| {
            assert!(desk.take_turn().unwrap().act(line).await.unwrap().ran(), "{line}");
        };
        let order = async |words: &str| {
            let ended = desk.order(words).unwrap().run.await;
            assert!(matches!(ended, Ordered::Done(_)), "{words}");
        };
        let program = async |line: &str| {
            let lines = vec![line.into()];
            world.session.call(Asked::Act { lines }).await.unwrap();
        };
        // The lines for which the app was told to start afresh.
        let afresh = || {
            let (mut told, mut lines) = (false, vec![]);
            for (kind, data) in world.app.events() {
                match &*kind {
                    "live.activity" => told = true,
                    "computer.commands" if take(&mut told) => lines.push(data["cmds"][0]["line"].clone()),
                    _ => {}
                }
            }
            lines
        };
        program("press cmd+t").await;
        desk.begins();
        for line in ["answer \"It is 42.\"", "press volumeup", "copy 0 0 64 64"] {
            live(line).await;
        }
        order("next song").await;
        program("press cmd+l").await;
        assert!(afresh().is_empty(), "they say something, and the program goes on");
        live("move 10 10").await;
        program("answer \"Done.\"").await;
        live("press cmd+v").await;
        program("press cmd+w").await;
        order("undo").await;
        program("press cmd+r").await;
        order("open Notes").await;
        live("type \"hello\"").await;
        let first = [
            "move 10 10",
            "press cmd+w",
            "press cmd+z",
            "press cmd+r",
            "open \"Notes\"",
        ];
        assert_eq!(afresh(), first);
        desk.begins();
        program("press cmd+t").await;
        assert_eq!(afresh()[5..], ["press cmd+t"]);
        assert_eq!(world.app.heard("live.activity").len(), 6, "it hears each once");
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn nothing_else_is_judged_by_the_app_a_program_works_in() {
        for (asked, stays) in [
            (json!({"mode": "background"}), false),
            // The keys go to the same place, whoever clicked.
            (json!({"mode": "background", "target_app": "Mail"}), true),
            (json!({"mode": "drive"}), true),
        ] {
            let mut can = json!({"capabilities": ["ax.at"]});
            can.as_object_mut().unwrap().extend(asked.as_object().unwrap().clone());
            let (world, live) = world(can, judged_by_words());
            let desk = desk(&world, &live).await;
            world.app.says_yes.set(true);
            let field = |role: &str| json!({"role": role, "title": "Message", "x": 0, "y": 0, "w": 128, "h": 96});
            let the_app_says = async |role: &str| {
                sleep(Duration::from_secs(2)).await;
                let mut keys = field(role);
                keys["after_cmd"] = json!(name(world.place.client.last_line()));
                let state = json!({"held": [], "pointer": {"x": 0, "y": 0}, "drive_consent": true, "ax_focus": keys});
                world.say("client.state", state).await;
            };
            let program = async |role: &str| {
                world.app.there.replace(Some(field(role)));
                let lines = vec!["click 10 10".into()];
                world.session.call(Asked::Act { lines }).await.unwrap();
                the_app_says(role).await;
            };
            let task = async || {
                let reply = "press return\ndone \"did it\"\n";
                world.services.model.replace(ScriptedModel::new([reply]));
                let wanted = Wanted::new("look it up", Origin::User);
                world.session.planning.start(wanted).unwrap().work.await.unwrap();
            };
            program("AXTextArea").await;
            assert!(desk.take_turn().unwrap().act("press return").await.unwrap().ran());
            program("AXTextArea").await;
            task().await;
            program("AXSecureTextField").await;
            insert(&world.place, "hello").unwrap();
            the_app_says("AXTextArea").await;
            // Nobody acted since.
            task().await;
            let questions = world.app.values("confirm.request", "summary");
            let about: Vec<_> = questions.iter().filter_map(|asked| asked.split(' ').next()).collect();
            let all = ["Press", "Press", "Type", "Press"];
            assert_eq!(about, if stays { &all[..] } else { &all[3..] }, "{asked}");
        }
    }

    /// Only the words of a line and of its task say how risky it is.
    fn judged_by_words() -> Config {
        Config {
            decider: "local".into(),
            risk_threshold: Config::default().risk_threshold,
            ..config()
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn the_systems_search_opens_an_app_without_a_question() {
        let (world, live) = world(json!({"mode": "drive"}), judged_by_words());
        let desk = desk(&world, &live).await;
        let turn = desk.take_turn().unwrap();
        let run = async |lines: &[&str]| {
            for line in lines {
                assert!(turn.act(line).await.unwrap().ran(), "{line}");
            }
        };
        // Before anybody says what has the keys.
        run(&["press cmd+space", "type \"audio midi\"", "press return"]).await;
        run(&["press cmd+space"]).await;
        sleep(Duration::from_secs(2)).await;
        let search = json!({"role": "AXSearchField", "title": "Spotlight Search", "after_cmd": "c_000000000004"});
        let state = json!({
            "held": [], "pointer": {"x": 0, "y": 0}, "drive_consent": true,
            "frontmost_app": "Chat", "frontmost_bundle": "com.apple.campo", "ax_focus": search,
        });
        world.say("client.state", state).await;
        run(&["type \"mail\"", "press return"]).await;
        assert_eq!(world.app.lines().len(), 6);
        assert_eq!(world.app.values("confirm.request", "summary"), [""; 0]);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_message_is_written_without_asking_and_sent_after_one_question() {
        let (world, live) = world(json!({"mode": "drive", "capabilities": ["ax.at"]}), judged_by_words());
        let field = json!({"role": "AXTextArea", "title": "Message", "x": 0, "y": 0, "w": 128, "h": 96});
        world.app.there.replace(Some(field));
        world.app.says_yes.set(true);
        let desk = desk(&world, &live).await;
        // The model looks at the screen before it sends.
        for lines in [&["click 10 10", "type \"I send it later\""][..], &["press return"]] {
            let turn = desk.take_turn().unwrap();
            for line in lines {
                assert!(turn.act(line).await.unwrap().ran(), "{line}");
            }
        }
        assert_eq!(world.app.lines().len(), 3);
        let asked = world.app.values("confirm.request", "summary");
        assert_eq!(asked, ["Press Return in \"Message\""]);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_line_nobody_waits_for_ends_by_itself() {
        let (world, live) = world(json!({}), config());
        let desk = desk(&world, &live).await;
        world.app.takes.set(Duration::from_secs(9));
        let turn = desk.take_turn().unwrap();
        let line = timeout(Duration::from_millis(50), turn.act("press tab"));
        assert!(line.await.is_err());
        drop(turn);
        assert!(world.place.floor.is_busy(), "it has not let go yet");
        sleep(Duration::from_millis(1)).await;
        assert!(!world.place.floor.is_busy());
        assert_eq!(world.app.lines(), ["press tab"]);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn hands_a_job_to_the_planner() {
        let (world, live) = world(json!({}), config());
        let desk = desk(&world, &live).await;
        let job = desk.delegate("tidy up").unwrap();
        assert_eq!(job.ended.await, "done: did it");
        assert_eq!(world.app.heard("task.updated").last().unwrap()["origin"], "model");
        let later = desk.add_task("call Ana");
        let tasks = desk.tasks();
        assert_eq!(
            (&tasks[0]["outcome"], &tasks[1]["title"]),
            (&json!("completed"), &json!("call Ana"))
        );
        assert_eq!(tasks[1]["task_id"], later);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn what_it_handed_over_ends_with_a_stop_or_with_the_conversation() {
        let reply = Reply {
            before_first: Duration::from_secs(60),
            ..Reply::from("done\n")
        };
        for says_stop in [true, false] {
            let world = World::with(json!({}), ScriptedModel::new([reply.clone()]), config());
            let live = world.session.live.clone();
            let desk = desk(&world, &live).await;
            let job = desk.delegate("wait").unwrap();
            sleep(Duration::from_secs(1)).await;
            match says_stop {
                true => {
                    desk.stop().await;
                    assert!(job.ended.await.starts_with("stopped"));
                    sleep(Duration::from_millis(1)).await;
                    assert_eq!(world.app.labels().last().unwrap(), "Paused");
                }
                false => drop(job),
            }
            sleep(Duration::from_millis(1)).await;
            assert!(!world.place.floor.is_busy());
            assert_eq!(world.app.heard("task.updated").last().unwrap()["state"], "stopped");
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn asks_what_is_on_the_screen_only_an_app_that_can_tell() {
        for (asked, asks) in [(json!({}), 0), (json!({"capabilities": ["ax.query"]}), 1)] {
            let (world, live) = world(asked, config());
            let desk = desk(&world, &live).await;
            assert!(desk.elements().await.is_none(), "this app never answers");
            assert_eq!(world.app.heard("ax.query").len(), asks);
        }
    }
}
