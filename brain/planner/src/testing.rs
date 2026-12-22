//! What the tests of this crate share: a 1000x800 screen, lines on it, and a
//! client that runs them.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use freefall_gate::{Ask, Confirm, Gate, Verdict};
use freefall_kernel::config::RiskCheck;
use freefall_kernel::model::Space;
use freefall_kernel::testing::ScriptedDecider;
use freefall_kernel::{Decider, Frame, FrameRing, Platform, SessionClock};
use freefall_lines::elements::{ElementTable, parse_table};
use freefall_lines::{Command, Elements, Parsed, parse_line};
use freefall_picture::{Area, Picture};
use freefall_protocol::Mode;
use futures_util::future::{LocalBoxFuture, ready};
use serde_json::{Value, json};
use tokio::time::sleep;

use crate::clocks::Marks;
use crate::elements::ElementStore;
use crate::forecast::Point;
use crate::hands::{Hands, Line, LineId, Ran, Report};
use crate::hold::FrameHold;
use crate::reaction::Posted;
use crate::runner::{Parts, Runner};
use crate::settings::Settings;
use crate::tasks::Tasks;

pub const WIDTH: u32 = 1000;
pub const HEIGHT: u32 = 800;

fn parse(text: &str, elements: Option<&ElementTable>) -> Command {
    let elements = elements.map(Elements::from);
    match parse_line(
        text,
        Some(WIDTH.into()),
        Some(HEIGHT.into()),
        0,
        elements.as_ref(),
        false,
    ) {
        Some(Parsed::Command(cmd)) => cmd,
        other => panic!("{text:?} is not a line: {other:?}"),
    }
}

pub fn line(text: &str) -> Command {
    parse(text, None)
}

pub fn line_in(text: &str, table: &ElementTable) -> Command {
    parse(text, Some(table))
}

/// The elements a client read for frame 1.
pub fn table(elements: Value) -> ElementTable {
    let data = json!({"table": "t", "frame_seq": 1, "frame": [WIDTH, HEIGHT], "elements": elements});
    parse_table(data.as_object().unwrap()).unwrap()
}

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
    }
}

/// A client that does what it is told and shows it on its screen.
pub struct FakeHands {
    pub report: RefCell<Report>,
    /// How the next lines end; everything works once these are used up.
    pub fails: RefCell<VecDeque<Option<&'static str>>>,
    /// Whether the screen changes after a line that acts.
    pub reacts: Cell<bool>,
    /// What a click anywhere would press.
    pub there: RefCell<Option<Value>>,
    /// What it was asked, in order: `run click 1 1`, `withdraw click 1 1`.
    pub calls: RefCell<Vec<String>>,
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
        self.begun.borrow_mut().push(cmd.raw.clone());
        self.begun.borrow().len() as LineId
    }

    fn under(&self, _: Point, _: &Frame) -> LocalBoxFuture<'static, Option<Value>> {
        Box::pin(ready(self.there.borrow().clone()))
    }

    fn run<'a>(&'a self, line: Line<'a>) -> LocalBoxFuture<'a, Result<Ran, String>> {
        self.called(if line.ax_only { "try" } else { "run" }, &line.cmd.raw);
        let fails = self.fails.borrow_mut().pop_front().flatten();
        Box::pin(async move {
            sleep(Duration::from_millis(5)).await;
            if let Some(why) = fails {
                return Err(why.to_owned());
            }
            if line.cmd.is_mutating() && self.reacts.get() {
                let seq = self.ring.newest().map_or(0, |f| f.seq) + 1;
                self.ring.push(frame_at(seq, self.clock.now()));
            }
            Ok(Ran {
                posted: Posted {
                    at: self.clock.now(),
                    client_at: None,
                },
                opened: None,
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
    pub says_no: Cell<bool>,
    /// The lines it was asked about.
    pub asked: RefCell<Vec<String>>,
}

impl Confirm for FakeUser {
    fn reported_held(&self) -> Option<Vec<String>> {
        Some(vec![])
    }

    fn decided(&self, _: &Command, _: &Verdict) {}

    fn ask(&self, ask: Ask) -> LocalBoxFuture<'_, bool> {
        self.asked.borrow_mut().push(ask.summary);
        Box::pin(ready(!self.says_no.get()))
    }
}

/// Everything around a run, with a first frame on the screen.
pub struct World {
    pub settings: Settings,
    pub hands: Rc<FakeHands>,
    pub user: Rc<FakeUser>,
    pub decider: Rc<ScriptedDecider>,
    pub ring: Rc<FrameRing>,
    pub hold: Rc<FrameHold>,
    pub elements: Rc<ElementStore>,
    pub tasks: Rc<Tasks>,
    pub clock: SessionClock,
}

impl World {
    pub fn new(settings: Settings) -> World {
        let (ring, clock) = (Rc::new(FrameRing::new(8)), SessionClock::start());
        ring.push(frame_at(1, 0.0));
        World {
            settings,
            hands: Rc::new(FakeHands {
                report: RefCell::default(),
                fails: RefCell::default(),
                reacts: Cell::new(true),
                there: RefCell::default(),
                calls: RefCell::default(),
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
            clock,
        }
    }

    pub fn runner(&self) -> Rc<Runner> {
        let gate = freefall_gate::Settings {
            platform: self.settings.platform,
            live: !self.settings.dry_run(),
            confirmations: true,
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
                journal: Rc::new(()),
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
