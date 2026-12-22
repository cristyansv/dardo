//! Live in this session: turning it on and off, and what the conversation may
//! do here.

use std::cell::RefCell;
use std::rc::Rc;

use freefall_kernel::config::split_spec;
use freefall_kernel::egress::{self, ON_DEVICE_SPEECH};
use freefall_kernel::redact::redact;
use freefall_kernel::speech::Samples;
use freefall_kernel::{Config, Job};
use freefall_live::{ActingTurn, Delegated, Desk, Eyes, Finder, News, RATE};
use freefall_planner::Ended;
use freefall_protocol::brain::{AxElement, InkDraw, InkShape, LiveActivity, LiveState, LiveTranscript, Speaker};
use freefall_protocol::{Origin, Say, ev};
use freefall_pycompat::text::{len, prefix, squash, suffix};
use freefall_speech::voice_stays_local;
use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};

use super::floor::Turn;
use super::hands::INK;
use super::planning::{Planning, Wanted};
use super::wire::Label;
use super::workplace::Workplace;
use crate::services::{Call, LiveParts};

const MAX_PROBLEM: usize = 300;
/// Of what the user said, in characters. They see the end of it.
const MAX_WORDS: usize = 400;
/// The model reads about this many tasks.
const TASKS: usize = 8;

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
        let picked = picked.filter(|_| !is_claude_code(&config.live_provider));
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
                owner: place.terms.owner,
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
        // The app that started this brain knows what the user picked. Any
        // other one gets what the settings allow.
        if !self.place.terms.owner {
            egress::check(egress::Job::Live, spec, config)?;
        }
        // Claude Code only gets words.
        if voice_stays_local(config) && !is_claude_code(spec) {
            let why = kept_here_by(config);
            return Err(format!("{why}: Live mode would stream your voice to its model"));
        }
        Ok(())
    }

    fn finder(&self, spec: &str) -> Finder {
        let place = &self.place;
        // No other company gets to see the screen because of Claude Code.
        let pointer = if is_claude_code(spec) {
            spec
        } else {
            &place.config.grounder
        };
        Finder {
            desk: Rc::new(LiveDesk {
                place: place.clone(),
                planning: self.planning.clone(),
            }),
            eyes: Eyes::new(place.screen.ring.clone(), place.screen.hold.clone()),
            judge: place.decider(),
            pointer: place.services.model(pointer).ok(),
        }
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
            audio_rate: Some(RATE),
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

fn is_claude_code(spec: &str) -> bool {
    split_spec(spec).0 == "claude-code"
}

/// The setting that keeps the voice on this computer.
fn kept_here_by(config: &Config) -> String {
    match ON_DEVICE_SPEECH.contains(&split_spec(&config.stt).0.as_str()) {
        true => format!("{} is in use on this Mac", config.stt),
        false => "Voice stays on this Mac is on".into(),
    }
}

struct LiveDesk {
    place: Rc<Workplace>,
    planning: Rc<Planning>,
}

impl Desk for LiveDesk {
    fn tell(&self, news: News) {
        let wire = &self.place.client.wire;
        match news {
            News::Talking(active) => {
                let activity = LiveActivity {
                    who: Speaker::User,
                    active,
                    interrupted: None,
                };
                wire.tell(ev::LIVE_ACTIVITY, &activity);
            }
            News::Heard { words, complete } => wire.tell(ev::LIVE_TRANSCRIPT, &said(Speaker::User, &words, complete)),
            News::Answers { words, complete } => {
                wire.tell(ev::LIVE_TRANSCRIPT, &said(Speaker::Agent, &words, complete));
            }
            News::Voice(sound) => wire.play(&sound),
            News::Hush => {
                let activity = LiveActivity {
                    who: Speaker::Agent,
                    active: false,
                    interrupted: Some(true),
                };
                wire.tell(ev::LIVE_ACTIVITY, &activity);
            }
            News::Problem(why) => crate::log(&format!("Live: {}", squash(&redact(&why)))),
            News::Says(text) => wire.tell(ev::SAY, &Say { text }),
            News::Found(at) => wire.tell(ev::INK_DRAW, &circle(at)),
        }
    }

    fn elements(&self) -> LocalBoxFuture<'_, Option<Vec<AxElement>>> {
        Box::pin(async {
            match self.place.terms.can("ax.query") {
                true => self.place.client.elements().await,
                false => None,
            }
        })
    }

    fn take_turn(&self) -> Option<Box<dyn ActingTurn>> {
        let turn = Rc::new(self.place.floor.take()?);
        let place = self.place.clone();
        Some(Box::new(LiveTurn { place, turn }))
    }

    fn delegate(&self, job: &str) -> Result<Delegated, String> {
        let started = self.planning.start(Wanted::new(job, Origin::Model));
        let started = started.map_err(|refusal| refusal.to_string())?;
        let mut working = Working {
            place: self.place.clone(),
            task: Some(started.task),
        };
        Ok(Delegated {
            task: started.task,
            ended: Box::pin(async move {
                let _ = started.work.await;
                working.task = None;
                let task = working.place.board.describe(started.task).expect("it is on the list");
                let note = task.notes.and_then(|notes| notes.into_iter().last());
                format!("{}: {}", task.state, note.unwrap_or_default())
            }),
        })
    }

    fn add_task(&self, title: &str) -> u64 {
        self.place.board.add(title)
    }

    fn tasks(&self) -> Value {
        json!(self.place.board.reports(TASKS))
    }

    fn stop(&self) -> LocalBoxFuture<'_, ()> {
        Box::pin(self.place.halt("the user said stop"))
    }
}

fn said(role: Speaker, words: &str, complete: bool) -> LiveTranscript {
    LiveTranscript {
        role,
        text: suffix(words, len(words).saturating_sub(MAX_WORDS)).into(),
        is_final: Some(complete),
    }
}

/// Where the model found something.
fn circle((x, y): (i64, i64)) -> InkDraw {
    const RADIUS: i64 = 14;
    const SHOWS_MS: u64 = 900;
    let size = 2 * RADIUS;
    let params = json!({"x": x - RADIUS, "y": y - RADIUS, "w": size, "h": size});
    InkDraw {
        shape: InkShape::Circle,
        params: serde_json::from_value(params).expect("an object"),
        color: Some(INK.into()),
        ttl_ms: Some(SHOWS_MS),
    }
}

/// A task that Live handed over. It ends when the conversation does.
struct Working {
    place: Rc<Workplace>,
    task: Option<u64>,
}

impl Drop for Working {
    fn drop(&mut self) {
        if self.task.is_some() && self.task == self.place.board.current() {
            self.place.floor.interrupt("Live ended");
        }
    }
}

struct LiveTurn {
    place: Rc<Workplace>,
    turn: Rc<Turn>,
}

impl ActingTurn for LiveTurn {
    fn act<'a>(&'a self, line: &'a str) -> LocalBoxFuture<'a, Result<Ended, String>> {
        let ended = self.place.act(self.turn.clone(), vec![line.into()]);
        Box::pin(async {
            let mut lines = ended.await.map_err(|refusal| refusal.to_string())?;
            lines.pop().ok_or("the line did not run".into())
        })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use freefall_kernel::testing::{Reply, ScriptedModel};
    use tokio::time::{sleep, timeout};

    use super::*;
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
        let on = json!({"on": true, "provider": CLAUDE, "audio_rate": 24000});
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
                json!({"on": true, "provider": other, "fps": 1.0, "audio_rate": 24000}),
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
        let world = World::for_guest(json!({}), settings);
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
    async fn only_claude_sees_the_screen_with_claude_code() {
        let (world, live) = world(json!({}), config());
        desk(&world, &live).await;
        assert_eq!(world.services.asked.borrow().last().unwrap(), CLAUDE);
        let (world, live) = self::world(json!({}), Config::default());
        desk(&world, &live).await;
        assert_eq!(
            *world.services.asked.borrow().last().unwrap(),
            Config::default().grounder
        );
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn the_app_shows_the_conversation() {
        let (world, live) = world(json!({}), config());
        let desk = desk(&world, &live).await;
        desk.tell(News::Talking(true));
        desk.tell(News::Heard {
            words: format!("{}the end", "x".repeat(MAX_WORDS)),
            complete: false,
        });
        desk.tell(News::Says("Done.".into()));
        desk.tell(News::Found((100, 50)));
        sleep(Duration::from_millis(1)).await;
        let app = &world.app;
        assert_eq!(app.heard("live.activity"), [json!({"who": "user", "active": true})]);
        let said = &app.heard("live.transcript")[0];
        assert_eq!((&said["role"], &said["final"]), (&json!("user"), &json!(false)));
        let words = said["text"].as_str().unwrap();
        assert!(len(words) == MAX_WORDS && words.ends_with("the end"));
        assert_eq!(app.heard("say"), [json!({"text": "Done."})]);
        let circle = json!({
            "shape": "circle", "params": {"x": 86, "y": 36, "w": 28, "h": 28}, "color": INK, "ttl_ms": 900,
        });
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
        assert_eq!(world.app.lines(), ["press tab", "press enter"]);
        world.place.screen.held(Some("a password".into())).unwrap();
        let why = desk.take_turn().unwrap().act("press tab").await.unwrap_err();
        assert!(why.contains("a password"), "{why}");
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
