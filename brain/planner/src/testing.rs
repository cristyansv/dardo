//! What the tests of this crate share: a 1000x800 screen, lines on it, and a
//! client that runs them.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use freefall_gate::{Ask, AskedFor, Asks, Confirm, Gate, Reply, Verdict};
use freefall_kernel::config::RiskCheck;
use freefall_kernel::model::Space;
use freefall_kernel::online::Online;
use freefall_kernel::testing::ScriptedDecider;
use freefall_kernel::{Decider, Frame, FrameRing, Platform, SessionClock};
pub use freefall_lines::testing::{element, line, line_in, line_on, listed};
use freefall_lines::{Command, Element, Point};
use freefall_picture::{Area, Picture};
use freefall_protocol::Mode;
use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, ready};
use tokio::time::sleep;

use crate::clocks::Marks;
use crate::elements::ElementStore;
use crate::forecast::Forecast;
use crate::hands::{Hands, Line, LineId, Ran, Report};
use crate::hold::FrameHold;
use crate::journal::Journal;
use crate::reaction::Posted;
use crate::runner::{Parts, Runner};
use crate::settings::Settings;
use crate::tasks::Tasks;

pub const WIDTH: u32 = 1000;
pub const HEIGHT: u32 = 800;

/// From the brain to the client and back.
pub const LINE_TAKES: Duration = Duration::from_millis(5);

/// A frame nobody looks into.
pub fn frame_at(seq: u64, t: f64) -> Frame {
    let mut frame = Frame::new(format!("frame {seq}").into_bytes(), WIDTH, HEIGHT, t);
    frame.seq = seq;
    frame
}

/// A gray screen, with a white rectangle on it.
pub fn screen(seq: u64, t: f64, white: Option<Area>) -> Frame {
    let (width, height) = (WIDTH as usize, HEIGHT as usize);
    let mut rgb = vec![90; width * height * 3];
    if let Some(area) = white {
        for y in area.top..area.bottom {
            rgb[(y * width + area.left) * 3..(y * width + area.right) * 3].fill(255);
        }
    }
    let mut frame = frame_at(seq, t);
    frame.jpeg = Picture { width, height, rgb }.to_jpeg(90).into();
    frame
}

/// Drive on a Mac, with a client that cannot draw.
pub fn settings() -> Settings {
    Settings {
        mode: Mode::Drive,
        private: false,
        platform: Platform::Macos,
        space: Space::Pixels,
        language: String::new(),
        draw: false,
        draw_visible: false,
        frames_per_turn: 1,
        max_tokens: 400,
        max_turns: 6,
        max_time: Duration::from_secs(60),
        reaction: Duration::from_millis(1_500),
        blind: false,
    }
}

/// A client that does what it is told and shows it on its screen.
pub struct FakeHands {
    pub report: RefCell<Report>,
    /// How the next lines end; everything works once these are used up.
    pub fails: RefCell<VecDeque<Option<&'static str>>>,
    /// Whether the screen changes after a line that acts.
    pub reacts: Cell<bool>,
    /// A window of Freefall itself has to step aside for the next line.
    pub steps_aside: Cell<bool>,
    pub stays_behind: Cell<bool>,
    /// What a click anywhere would press.
    pub there: RefCell<Option<Arc<Element>>>,
    /// What has the keys, and how often it was asked.
    pub keys: RefCell<Option<Arc<Element>>>,
    pub asked_keys: Cell<usize>,
    /// Whom the model has not seen, and nobody named.
    pub stranger: Cell<Option<&'static str>>,
    /// What it was asked, in order: `run click 1 1`, `withdraw click 1 1`.
    pub calls: RefCell<Vec<String>>,
    /// The lines that had to empty their field.
    pub sent: RefCell<Vec<String>>,
    begun: RefCell<Vec<String>>,
    ring: Rc<FrameRing>,
    clock: SessionClock,
}

impl FakeHands {
    /// The lines it ran, in order.
    pub fn ran(&self) -> Vec<String> {
        self.calls
            .borrow()
            .iter()
            .filter_map(|c| c.strip_prefix("run "))
            .map(str::to_owned)
            .collect()
    }

    fn called(&self, what: &str, line: &str) {
        self.calls.borrow_mut().push(format!("{what} {line}"));
    }
}

impl Hands for FakeHands {
    fn report(&self) -> Report {
        self.report.borrow().clone()
    }

    fn begin(&self, cmd: &Command, _: &Frame) -> LineId {
        self.begun.borrow_mut().push(cmd.to_string());
        self.begun.borrow().len() as LineId
    }

    fn under(&self, _: Point, _: &Frame) -> LocalBoxFuture<'static, Option<Arc<Element>>> {
        Box::pin(ready(self.there.borrow().clone()))
    }

    fn keys(&self) -> LocalBoxFuture<'static, Option<Arc<Element>>> {
        self.asked_keys.update(|asked| asked + 1);
        Box::pin(ready(self.keys.borrow().clone()))
    }

    fn knows(&self, reader: &str) -> bool {
        self.stranger.get() != Some(reader)
    }

    fn run<'a>(&'a self, line: Line<'a>) -> LocalBoxFuture<'a, Result<Ran, String>> {
        self.called(if line.ax_only { "try" } else { "run" }, &line.cmd.to_string());
        self.sent.borrow_mut().extend(line.sends.then(|| line.cmd.to_string()));
        let fails = self.fails.borrow_mut().pop_front().flatten();
        Box::pin(async move {
            sleep(LINE_TAKES).await;
            if let Some(why) = fails {
                return Err(why.to_owned());
            }
            if line.cmd.acts() && self.reacts.get() {
                let seq = self.ring.newest().map_or(0, |f| f.seq) + 1;
                self.ring.push(frame_at(seq, self.clock.now()));
            }
            Ok(Ran {
                posted: Posted {
                    at: self.clock.now(),
                    client_at: None,
                },
                opened: None,
                stepped_aside: self.steps_aside.take(),
                stayed_behind: self.stays_behind.take(),
            })
        })
    }

    fn withdraw(&self, id: LineId) {
        let line = self.begun.borrow()[id as usize - 1].clone();
        self.called("withdraw", &line);
    }

    fn clocks(&self, _: LineId, _: &Marks) {}
}

/// Answers what the gate asks.
#[derive(Default)]
pub struct FakeUser {
    pub asked_for: RefCell<AskedFor>,
    pub says_no: Cell<bool>,
    /// The first times they are asked, instead of a yes or a no.
    pub says: RefCell<VecDeque<String>>,
    /// The lines it was asked about.
    pub asked: RefCell<Vec<String>>,
    /// How long they take to answer.
    pub thinks: Cell<Duration>,
}

impl Confirm for FakeUser {
    fn asked_for(&self) -> AskedFor {
        self.asked_for.borrow().clone()
    }

    fn reported_held(&self) -> Option<Vec<String>> {
        Some(vec![])
    }

    fn decided(&self, _: &Command, _: &Verdict) {}

    fn ask(&self, ask: Ask) -> LocalBoxFuture<'_, Reply> {
        self.asked.borrow_mut().push(ask.summary);
        let says = self.says.borrow_mut().pop_front().map(Reply::Else);
        let reply = says.unwrap_or((!self.says_no.get()).into());
        Box::pin(sleep(self.thinks.get()).map(|()| reply))
    }
}

/// Everything around a run, with a first frame on the screen.
pub struct World {
    pub settings: Settings,
    pub asks: Asks,
    pub hands: Rc<FakeHands>,
    pub user: Rc<FakeUser>,
    pub decider: Rc<ScriptedDecider>,
    pub ring: Rc<FrameRing>,
    pub hold: Rc<FrameHold>,
    pub elements: Rc<ElementStore>,
    pub tasks: Rc<Tasks>,
    pub journal: Rc<dyn Journal>,
    pub clock: SessionClock,
    pub online: Online,
}

impl World {
    pub fn new(settings: Settings) -> World {
        let (ring, clock) = (Rc::new(FrameRing::new(8)), SessionClock::start());
        ring.push(frame_at(1, 0.0));
        World {
            settings,
            asks: Asks::First,
            hands: Rc::new(FakeHands {
                report: RefCell::default(),
                fails: RefCell::default(),
                reacts: Cell::new(true),
                steps_aside: Cell::default(),
                stays_behind: Cell::default(),
                there: RefCell::default(),
                keys: RefCell::default(),
                asked_keys: Cell::default(),
                stranger: Cell::default(),
                calls: RefCell::default(),
                sent: RefCell::default(),
                begun: RefCell::default(),
                ring: ring.clone(),
                clock,
            }),
            user: Rc::default(),
            decider: Rc::default(),
            ring,
            hold: Rc::default(),
            elements: Rc::default(),
            tasks: Rc::default(),
            journal: Rc::new(()),
            clock,
            online: Online::default(),
        }
    }

    pub fn runner(&self) -> Rc<Runner> {
        let gate = freefall_gate::Settings {
            platform: self.settings.platform,
            live: !self.settings.dry_run(),
            asks: self.asks,
            risk_check: RiskCheck::Mutating,
            fast_path: true,
            threshold: 0.6,
            timeout: Duration::from_secs(5),
        };
        let decider: Rc<dyn Decider> = self.decider.clone();
        Rc::new(Runner::new(
            "open Notes",
            Parts {
                settings: self.settings.clone(),
                gate: Rc::new(Gate::new(Some(decider), self.user.clone(), gate, Rc::default())),
                hands: self.hands.clone(),
                ring: self.ring.clone(),
                hold: self.hold.clone(),
                elements: self.elements.clone(),
                tasks: self.tasks.clone(),
                journal: self.journal.clone(),
                forecast: Rc::new(RefCell::new(Forecast::new(self.settings.platform))),
                clock: self.clock,
            },
        ))
    }

    /// Run lines nobody planned; what ran and how it ended.
    pub async fn act(&self, lines: &[&str]) -> Vec<String> {
        let lines: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
        let ended = self.runner().act(&lines).await.unwrap();
        ended.iter().map(ToString::to_string).collect()
    }
}
