//! What every run of lines shares, whoever wrote them: the app and its
//! screen, the task list, the keyboard and the one turn to act.

use std::cell::{Cell, RefCell};
use std::pin::pin;
use std::rc::Rc;

use freefall_gate::Gate;
use freefall_gate::acting::{self, Acting};
use freefall_instant::Last;
use freefall_kernel::clock::seconds;
use freefall_kernel::job::unless;
use freefall_kernel::model::Space;
use freefall_kernel::{Config, Decider, SessionClock};
use freefall_lines::keys::{is_media, is_screenshot};
use freefall_lines::{Command, Effect, Grammar, Verb, quote};
use freefall_live::Failure;
use freefall_planner::{ElementStore, Ended, Forecast, Ids, Journal, Parts, Runner, Settings};
use freefall_protocol::brain::Speaker;
use freefall_protocol::{ErrorEvent, Label, Mode, WireCommand, ev};
use tokio::sync::oneshot;
use tokio::task::spawn_local;

use super::asked::{Asked, Cause};
use super::board::Board;
use super::client::Client;
use super::floor::{Floor, Stop, Turn};
use super::hands::RunHands;
use super::refusal::Refusal;
use super::reported::name;
use super::screen::Screen;
use super::terms::Terms;
use super::trace::{Came, Trace, Traced, Traces};
use super::wire::Wire;
use crate::services::{Judge, Services};

/// Why a run ended that somebody stopped.
pub const INTERRUPTED: &str = "interrupted";

/// Whose lines go on from each other: in Background one that says no place goes
/// where the last one worked. A task goes on from nobody's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    Live,
    /// Another program, through a call.
    Program,
}

pub struct Workplace {
    pub config: Rc<Config>,
    pub services: Rc<dyn Services>,
    pub clock: SessionClock,
    pub terms: Rc<Terms>,
    pub client: Rc<Client>,
    pub screen: Screen,
    pub board: Board,
    pub floor: Rc<Floor>,
    pub journal: Rc<dyn Journal>,
    /// What the user orders here, for the record and for an app that shows it.
    pub traces: Rc<Traces>,
    forecast: Rc<RefCell<Forecast>>,
    /// Whose line needed an app last. `None`: the app forgot where it worked.
    last_by: Cell<Option<By>>,
}

impl Workplace {
    pub fn new(
        config: Rc<Config>,
        services: Rc<dyn Services>,
        clock: SessionClock,
        terms: Terms,
        wire: Rc<Wire>,
        ids: Ids,
    ) -> Workplace {
        let client = Rc::new(Client::new(wire.clone()));
        let resting = client.clone();
        let elements = match terms.lists_elements() {
            true => ElementStore::expecting(),
            false => ElementStore::default(),
        };
        let screen = Screen::new(config.ring_size, elements, clock);
        let reacts_within = seconds(config.app_response_timeout_s);
        let shows_orders = terms.can("orders").then(|| wire.clone());
        Workplace {
            journal: services.journal(wire.session()),
            traces: Traces::new(
                services.record(),
                shows_orders,
                clock,
                screen.ring.clone(),
                reacts_within,
            ),
            screen,
            board: Board::new(ids, wire),
            floor: Rc::new(Floor::new(move || resting.rest(Label::Listening))),
            forecast: Rc::new(RefCell::new(Forecast::new(terms.platform))),
            last_by: Cell::default(),
            terms: Rc::new(terms),
            config,
            services,
            clock,
            client,
        }
    }

    /// The one that input goes to, when it is known.
    pub fn app(&self) -> Option<String> {
        self.terms.app(&self.client.reported)
    }

    /// The user orders this. `said`: in their words, when anybody knows them.
    pub fn orders(&self, said: &str, by: freefall_data::By, came: Came) -> Trace {
        self.traces.begins(said, by, self.app(), came)
    }

    pub fn show(&self, label: Label) {
        self.client.wire.show(label);
    }

    pub fn error(&self, code: &str, message: impl Into<String>) {
        self.client.wire.error(code, message);
    }

    /// What the user asked for did not work, and nobody goes on with it. The app
    /// shows that until they close it.
    pub fn failed(&self, code: &str, Failure { what, tried }: Failure) {
        let error = ErrorEvent {
            code: code.into(),
            message: what,
            speech_fallback: None,
            tried: Some(tried),
        };
        self.client.wire.tell(ev::ERROR, &error);
        self.client.did(Last::stays(self.clock.now()));
    }

    /// A line that needs an app is next.
    pub fn next_by(&self, by: By) {
        if self.last_by.get().is_some_and(|last| last != by) {
            self.start_afresh();
            self.forgot();
        }
        self.last_by.set(Some(by));
    }

    /// The user says something new to Live. A program goes on with its lines,
    /// whatever is said beside it.
    pub fn begins(&self) {
        if self.last_by.get() != Some(By::Program) {
            self.last_by.take();
            self.start_afresh();
        }
    }

    /// The app forgets where the last line worked when it hears of an agent that
    /// nobody cut off and that has nothing left to do.
    fn start_afresh(&self) {
        self.client.wire.talks(Speaker::Agent, false);
    }

    /// The app forgot it, so the next keys go elsewhere: what is known to have
    /// them was there. The only app keeps them, and so does the one in front.
    pub fn forgot(&self) {
        let worked = self.last_by.take().is_some();
        if worked && self.terms.mode() == Mode::Background && self.terms.target_app.is_none() {
            let client = &self.client;
            client.reported.focus_moved(self.clock.now(), client.last_line());
            self.forecast.replace(Forecast::new(self.terms.platform));
        }
    }

    /// The decider of the user's settings.
    pub fn decider(&self) -> Judge {
        self.services.decider(&self.config.decider)
    }

    /// Get ready to run lines, in the mode the session is in now. `space`: how
    /// they write X Y.
    pub fn run(
        &self,
        turn: Rc<Turn>,
        asked: Rc<Asked>,
        space: Space,
        decider: Option<Rc<dyn Decider>>,
    ) -> Result<Run, Refusal> {
        let mode = self.terms.mode();
        let acting = match mode.posts_nothing() {
            true => None,
            false => Some(acting::lock(&self.config.env.home())?),
        };
        let Cause { task, blind, .. } = asked.cause();
        let trace = turn.trace().clone();
        let hands = RunHands::new(
            self.client.clone(),
            self.terms.clone(),
            self.clock,
            asked,
            trace.clone(),
        );
        let hands = Rc::new(hands);
        let gate = Gate::new(decider, hands.clone(), self.safety(mode), self.client.keyboard.clone());
        let parts = Parts {
            settings: Settings {
                blind,
                ..self.settings(mode, space)
            },
            gate: Rc::new(gate),
            hands,
            ring: self.screen.ring.clone(),
            hold: self.screen.hold.clone(),
            elements: self.screen.elements.clone(),
            tasks: self.board.tasks.clone(),
            journal: Rc::new(Traced::new(self.journal.clone(), trace, !mode.posts_nothing())),
            forecast: self.forecast.clone(),
            clock: self.clock,
        };
        Ok(Run {
            runner: Rc::new(Runner::new(task, parts)),
            turn,
            _acting: acting,
        })
    }

    /// Run lines nobody planned: the user's own, another program's or a voice
    /// model's. The answer is which ones ran and how they ended. They run by
    /// themselves: dropping the answer stops them, and then they still let go
    /// of the mouse.
    pub fn act(
        self: &Rc<Self>,
        turn: Rc<Turn>,
        asked: Rc<Asked>,
        lines: Vec<String>,
    ) -> impl Future<Output = Result<Vec<Ended>, Refusal>> + use<> {
        let place = self.clone();
        let (mut answer, ended) = oneshot::channel();
        spawn_local(async move {
            let ended = place.run_lines(turn, asked, &lines, answer.closed()).await;
            let _ = answer.send(ended);
        });
        async { ended.await.unwrap_or_else(|_| Err("the lines broke off".into())) }
    }

    async fn run_lines(
        &self,
        turn: Rc<Turn>,
        asked: Rc<Asked>,
        lines: &[String],
        unwanted: impl Future<Output = ()>,
    ) -> Result<Vec<Ended>, Refusal> {
        let trace = turn.trace().clone();
        // The run notes only what it had.
        let never_began = |why: &str| lines.iter().for_each(|line| trace.refused(line, why));
        let ready = self.get_ready(turn, asked).await;
        let run = ready.inspect_err(|refusal| never_began(&refusal.to_string()))?;
        match run.finish(unwanted, run.runner.act(lines)).await {
            (_, Some(_)) => Err(INTERRUPTED.into()),
            (ended, None) => Ok(ended.inspect_err(|why| never_began(why))?),
        }
    }

    async fn get_ready(&self, turn: Rc<Turn>, asked: Rc<Asked>) -> Result<Run, Refusal> {
        // Every line is read for a picture, also when nothing on it matters.
        if !asked.cause().blind || self.screen.ring.newest().is_none() {
            unless(turn.stopped(), self.screen.fresh())
                .await
                .map_err(|_| INTERRUPTED)??;
        }
        self.run(turn, asked, Space::Pixels, self.decider()?)
    }

    /// Words on a card of an app that can `draw`: to read and to copy. The user
    /// gets it whether the screen can be seen or not.
    pub fn show_card(&self, words: &str) {
        let card = WireCommand {
            cmd_id: name(self.client.begin_line()),
            line: format!("answer {}", quote(words)),
            ..WireCommand::default()
        };
        // It is on its way, and nobody waits until it is there.
        drop(self.client.run(card));
        self.client.did(Last::said(self.clock.now()));
    }

    /// Stop whatever acts, and wait until it has let go of everything.
    pub async fn halt(&self, why: &'static str) {
        self.screen.hold.stopped(self.clock.now());
        let stops = self.floor.is_busy();
        self.floor.clear(why).await;
        self.client.rest(if stops { Label::Paused } else { Label::Listening });
    }

    /// The user asks for something now: whoever acts stops for that, and lets go
    /// of everything first.
    pub async fn make_room(&self) {
        if self.floor.is_busy() {
            self.floor.clear(Stop::MadeRoom).await;
            // The app drops the line that still runs there.
            self.client.rest(Label::Listening);
        }
    }

    fn safety(&self, mode: Mode) -> freefall_gate::Settings {
        let config = &self.config;
        freefall_gate::Settings {
            platform: self.terms.platform,
            live: mode != Mode::DryRun,
            asks: self.terms.asks,
            risk_check: config.risk_check,
            fast_path: config.risk_fast_path,
            threshold: config.risk_threshold,
            timeout: seconds(config.risk_timeout_s),
        }
    }

    fn settings(&self, mode: Mode, space: Space) -> Settings {
        let (config, terms) = (&self.config, &self.terms);
        Settings {
            mode,
            private: terms.private,
            platform: terms.platform,
            space,
            language: config.stt_language.clone(),
            draw: terms.can("draw"),
            draw_visible: terms.can("draw.visible"),
            frames_per_turn: config.frames_per_turn,
            max_tokens: config.max_tokens,
            max_turns: config.most_turns(),
            max_time: config.most_time(),
            reaction: seconds(config.app_response_timeout_s),
            blind: false,
        }
    }
}

/// It does more than to show something, to copy it, to turn the sound up or to
/// take a picture of the screen.
pub fn needs_an_app(line: &str) -> bool {
    let cmd = Grammar::default().read(line).and_then(Result::ok);
    cmd.is_some_and(|cmd| acts_on_an_app(&cmd))
}

pub fn acts_on_an_app(cmd: &Command) -> bool {
    let acts = matches!(cmd.effect(), Effect::Acts | Effect::Prepares);
    let is_for_the_mac = cmd.keys().iter().any(|key| is_media(key)) || is_screenshot(cmd.keys());
    acts && !is_for_the_mac && !matches!(cmd.verb, Verb::Copy(_))
}

/// Lines that may run now. Nothing else acts until it is dropped: not in this
/// session, and in a mode that acts not on this computer.
pub struct Run {
    pub runner: Rc<Runner>,
    turn: Rc<Turn>,
    _acting: Option<Acting>,
}

/// What ended a run before its own end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cut {
    /// Somebody wants the turn, or everything to stop.
    Stopped,
    Late,
}

/// Ends when somebody wants the turn back, or it is `too_late`. The answer
/// says why.
pub async fn cut(turn: &Turn, too_late: impl Future<Output = ()>) -> (Cut, &'static str) {
    match unless(turn.stopped(), too_late).await {
        Err(stop) => (Cut::Stopped, stop.as_str()),
        Ok(()) => (Cut::Late, "its time was up"),
    }
}

impl Run {
    /// Do `work`, and end it when it has to stop or it is `too_late`. It ends
    /// by itself even then, because it lets go of the mouse first.
    pub async fn finish<T>(
        &self,
        too_late: impl Future<Output = ()>,
        work: impl Future<Output = T>,
    ) -> (T, Option<Cut>) {
        let mut work = pin!(work);
        match unless(cut(&self.turn, too_late), work.as_mut()).await {
            Ok(done) => (done, None),
            Err((cut, why)) => {
                self.runner.stop(why);
                (work.await, Some(cut))
            }
        }
    }
}
