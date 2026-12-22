//! What every run of lines shares, whoever wrote them: the app and its
//! screen, the task list, the keyboard and the one turn to act.

use std::cell::RefCell;
use std::pin::pin;
use std::rc::Rc;

use freefall_gate::Gate;
use freefall_gate::acting::{self, Acting};
use freefall_kernel::clock::seconds;
use freefall_kernel::job::unless;
use freefall_kernel::model::Space;
use freefall_kernel::{Config, Decider, SessionClock};
use freefall_planner::{ElementStore, Ended, Forecast, Ids, Journal, Parts, Runner, Settings};
use freefall_protocol::{Label, Mode};
use tokio::sync::oneshot;
use tokio::task::spawn_local;

use super::asked::Cause;
use super::board::Board;
use super::client::Client;
use super::floor::{Floor, Turn};
use super::hands::RunHands;
use super::refusal::Refusal;
use super::screen::Screen;
use super::terms::Terms;
use super::wire::Wire;
use crate::services::{Judge, Services};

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
    forecast: Rc<RefCell<Forecast>>,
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
        Workplace {
            journal: services.journal(wire.session()),
            screen: Screen::new(config.ring_size, elements, clock),
            board: Board::new(ids, wire),
            floor: Rc::new(Floor::new(move || resting.rest(Label::Listening))),
            forecast: Rc::new(RefCell::new(Forecast::new(terms.platform))),
            terms: Rc::new(terms),
            config,
            services,
            clock,
            client,
        }
    }

    /// The one that input goes to, when it is known.
    pub fn app(&self) -> Option<String> {
        let target = self.terms.target_app.clone();
        target.or_else(|| self.client.reported.front_app())
    }

    pub fn show(&self, label: Label) {
        self.client.wire.show(label);
    }

    pub fn error(&self, code: &str, message: impl Into<String>) {
        self.client.wire.error(code, message);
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
        cause: Cause,
        space: Space,
        decider: Option<Rc<dyn Decider>>,
    ) -> Result<Run, Refusal> {
        let mode = self.terms.mode();
        let acting = match mode.posts_nothing() {
            true => None,
            false => Some(acting::lock(&self.config.env.home())?),
        };
        let hands = Rc::new(RunHands::new(self.client.clone(), self.terms.clone(), self.clock));
        let gate = Gate::new(decider, hands.clone(), self.safety(mode), self.client.keyboard.clone());
        let parts = Parts {
            settings: self.settings(mode, space),
            gate: Rc::new(gate.for_the_user(cause.asked)),
            hands,
            ring: self.screen.ring.clone(),
            hold: self.screen.hold.clone(),
            elements: self.screen.elements.clone(),
            tasks: self.board.tasks.clone(),
            journal: self.journal.clone(),
            forecast: self.forecast.clone(),
            clock: self.clock,
        };
        Ok(Run {
            runner: Rc::new(Runner::new(&cause.task, parts)),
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
        cause: Cause,
        lines: Vec<String>,
    ) -> impl Future<Output = Result<Vec<Ended>, Refusal>> + use<> {
        let place = self.clone();
        let (mut answer, ended) = oneshot::channel();
        spawn_local(async move {
            let ended = place.run_lines(turn, cause, &lines, answer.closed()).await;
            let _ = answer.send(ended);
        });
        async { ended.await.unwrap_or_else(|_| Err("the lines broke off".into())) }
    }

    async fn run_lines(
        &self,
        turn: Rc<Turn>,
        cause: Cause,
        lines: &[String],
        unwanted: impl Future<Output = ()>,
    ) -> Result<Vec<Ended>, Refusal> {
        const INTERRUPTED: &str = "interrupted";
        unless(turn.stopped(), self.screen.fresh())
            .await
            .map_err(|_| INTERRUPTED)??;
        let run = self.run(turn, cause, Space::Pixels, self.decider()?)?;
        match run.finish(unwanted, run.runner.act(lines)).await {
            (_, Some(_)) => Err(INTERRUPTED.into()),
            (ended, None) => Ok(ended?),
        }
    }

    /// Stop whatever acts, and wait until it has let go of everything.
    pub async fn halt(&self, why: &str) {
        self.screen.hold.stopped(self.clock.now());
        let stops = self.floor.is_busy();
        self.floor.clear(why).await;
        self.client.rest(if stops { Label::Paused } else { Label::Listening });
    }

    fn safety(&self, mode: Mode) -> freefall_gate::Settings {
        let config = &self.config;
        freefall_gate::Settings {
            platform: self.terms.platform,
            live: mode != Mode::DryRun,
            confirmations: self.terms.confirmations,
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
            max_turns: config.turns_for(mode == Mode::Drive),
            max_time: seconds(config.max_seconds),
            reaction: seconds(config.app_response_timeout_s),
        }
    }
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
pub async fn cut(turn: &Turn, too_late: impl Future<Output = ()>) -> (Cut, String) {
    match unless(turn.stopped(), too_late).await {
        Err(why) => (Cut::Stopped, why),
        Ok(()) => (Cut::Late, "its time was up".into()),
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
                self.runner.stop(&why);
                (work.await, Some(cut))
            }
        }
    }
}
