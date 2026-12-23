//! What the tests of Live share: a 320x240 screen, what is on it, and
//! a session that notes what Live asks of it.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::{Rc, Weak};
use std::time::Duration;

use freefall_gate::{Question, Reply};
use freefall_kernel::config::Words;
use freefall_kernel::online::Online;
use freefall_kernel::{Frame, FrameRing, SessionClock};
use freefall_lines::{Area, Element};
use freefall_picture::Picture;
use freefall_planner::{Ended, FrameHold, How, Posted};
use freefall_protocol::brain::Unread;
use futures_util::future::{LocalBoxFuture, ready};
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio::sync::mpsc::UnboundedSender;
use tokio::time::{sleep, timeout};

use crate::desk::{ActingTurn, Delegated, Desk, News, Note, Order, Ordered};
use crate::eyes::Eyes;
use crate::finder::Finder;
use crate::targets::Targets;
use crate::tools::Tools;

const WIDTH: usize = 320;
const HEIGHT: usize = 240;
const SPOT: usize = 40;

/// One flat color, `level` bright.
pub fn view(t: f64, width: usize, height: usize, level: u8) -> Frame {
    frame(
        t,
        Picture {
            width,
            height,
            rgb: vec![level; width * height * 3],
        },
    )
}

/// A gray screen with a white square on it, from its left top corner.
pub fn screen(t: f64, square: Option<(usize, usize)>) -> Frame {
    let square = square.map(|(left, top)| Area {
        x: left as i64,
        y: top as i64,
        w: SPOT as i64,
        h: SPOT as i64,
    });
    marked(t, square.as_slice())
}

/// A gray screen where these areas are white.
pub fn marked(t: f64, areas: &[Area]) -> Frame {
    let mut rgb = vec![90; WIDTH * HEIGHT * 3];
    for area in areas {
        let (left, wide) = (area.x as usize, area.w as usize);
        for y in area.y as usize..(area.y + area.h) as usize {
            rgb[(y * WIDTH + left) * 3..(y * WIDTH + left + wide) * 3].fill(255);
        }
    }
    frame(
        t,
        Picture {
            width: WIDTH,
            height: HEIGHT,
            rgb,
        },
    )
}

fn frame(t: f64, picture: Picture) -> Frame {
    Frame::new(picture.to_jpeg(90), picture.width as u32, picture.height as u32, t)
}

/// A 40x20 button, from its left top corner.
pub fn button(title: &str, x: i64, y: i64) -> Element {
    Element {
        role: "AXButton".into(),
        title: title.into(),
        area: Area { x, y, w: 40, h: 20 },
        ..Element::default()
    }
}

pub struct World {
    pub desk: Rc<FakeDesk>,
    pub ring: Rc<FrameRing>,
    pub hold: Rc<FrameHold>,
    pub clock: SessionClock,
    pub online: Online,
}

impl World {
    /// An app that cannot say what it shows, on an empty screen.
    pub fn new() -> World {
        let world = World {
            desk: Rc::new_cyclic(|me| FakeDesk {
                me: me.clone(),
                ..FakeDesk::default()
            }),
            ring: Rc::new(FrameRing::new(8)),
            hold: Rc::default(),
            clock: SessionClock::start(),
            online: Online::default(),
        };
        world.push_screen(0.0, None);
        world
    }

    pub fn push_screen(&self, t: f64, square: Option<(usize, usize)>) {
        self.ring.push(screen(t, square));
    }

    /// A screen that is like none of the ones before.
    pub fn show_another(&self) {
        let n = 10 * self.ring.changes() as usize;
        self.push_screen(self.clock.now(), Some((n % 250, 60 + n / 250 % 100)));
    }

    pub fn eyes(&self) -> Eyes {
        Eyes::new(self.ring.clone(), self.hold.clone(), self.clock)
    }

    pub fn finder(&self) -> Finder {
        Finder {
            desk: self.desk.clone(),
            eyes: self.eyes(),
            judge: None,
            pointer: None,
        }
    }

    pub fn tools(&self, notes: UnboundedSender<String>) -> Tools {
        Tools::new(self.desk.clone(), Targets::new(self.finder()), notes)
    }
}

impl Default for World {
    fn default() -> World {
        World::new()
    }
}

/// Every line runs, unless a test says otherwise.
#[derive(Default)]
pub struct FakeDesk {
    me: Weak<FakeDesk>,
    elements: RefCell<Option<Vec<Element>>>,
    /// What the user saw and heard.
    pub news: RefCell<Vec<News>>,
    /// What it was told for a record.
    pub notes: RefCell<Vec<String>>,
    /// How many times the model was through with what they said.
    pub through: Cell<usize>,
    /// How many times something new began.
    pub begins: Cell<usize>,
    /// The lines that got a turn, in order.
    pub lines: RefCell<Vec<String>>,
    /// How the next lines end.
    pub ends: RefCell<VecDeque<Result<How, String>>>,
    /// When the app did the next lines, if it says so.
    pub posted: Cell<Option<Posted>>,
    /// What comes of the next words, which are orders then.
    pub orders: RefCell<VecDeque<Ordered>>,
    pub is_harmless: Cell<bool>,
    /// What the requests begin with that a model reads.
    pub first: RefCell<Option<String>>,
    /// The orders that began.
    pub ordered: Rc<RefCell<Vec<String>>>,
    /// What they said to cancel something, and whether that may have been the
    /// work.
    pub cancels: RefCell<Vec<(String, bool)>>,
    /// How long a line takes.
    pub takes: Cell<Duration>,
    /// How long a job takes, unless it is stopped.
    pub jobs_take: Cell<Duration>,
    stopped: Rc<Notify>,
    /// Turns taken so far.
    pub turns: Cell<usize>,
    pub stops: Cell<usize>,
    /// How many times somebody had to stop for the user.
    pub rooms: Cell<usize>,
    /// What they had asked for elsewhere, and stops the next time.
    pub elsewhere: RefCell<Option<String>>,
    /// A line waits until the user answers this.
    pub asks: RefCell<Option<Question>>,
    pub answers: RefCell<Vec<Reply>>,
    acting: Rc<Cell<bool>>,
    /// What was sent waits, for this reason.
    pub unread: Cell<Option<Unread>>,
    pub tasks: RefCell<Vec<String>>,
    /// The user's own.
    pub words: Words,
}

impl FakeDesk {
    pub fn shows(&self, elements: impl IntoIterator<Item = Element>) {
        self.elements.replace(Some(elements.into_iter().collect()));
    }

    pub fn is_acting(&self) -> bool {
        self.acting.get()
    }

    /// A job stops. A line of the test has to end by itself.
    fn let_go(&self) -> LocalBoxFuture<'_, ()> {
        self.stopped.notify_waiters();
        Box::pin(async {
            while self.is_acting() {
                sleep(Duration::from_millis(1)).await;
            }
        })
    }

    pub fn ask(&self, question: &str) {
        self.asks.replace(Some(Question {
            name: question.into(),
            by_itself: false,
        }));
    }

    /// The same, but it runs in a moment, unless they say something else.
    pub fn announce(&self, question: &str) {
        self.asks.replace(Some(Question {
            name: question.into(),
            by_itself: true,
        }));
    }
}

impl Desk for FakeDesk {
    fn tell(&self, news: News) {
        match news {
            News::Through => self.through.set(self.through.get() + 1),
            news => self.news.borrow_mut().push(news),
        }
    }

    fn note(&self, note: Note<'_>) {
        self.notes.borrow_mut().push(match note {
            Note::Silent(since) => format!("silent for {} ms", since.elapsed().as_millis()),
            Note::Asks(shown) => shown.map_or("asks without a picture", |_| "asks with a picture").into(),
            note => format!("{note:?}"),
        });
    }

    fn begins(&self) {
        self.begins.set(self.begins.get() + 1);
    }

    fn elements(&self) -> LocalBoxFuture<'_, Option<Vec<Element>>> {
        Box::pin(ready(self.elements.borrow().clone()))
    }

    fn order(&self, words: &str) -> Option<Order> {
        let (came, ordered, words) = (
            self.orders.borrow_mut().pop_front()?,
            self.ordered.clone(),
            words.to_owned(),
        );
        Some(Order {
            is_harmless: self.is_harmless.get(),
            run: Box::pin(async move {
                ordered.borrow_mut().push(words);
                came
            }),
        })
    }

    fn cancel(&self, words: &str, was_busy: bool) -> Option<Order> {
        self.cancels.borrow_mut().push((words.into(), was_busy));
        self.order(words)
    }

    fn first_step<'a>(&'a self, _: &'a str) -> LocalBoxFuture<'a, Option<String>> {
        Box::pin(ready(self.first.borrow().clone()))
    }

    fn is_dictation(&self, words: &str) -> bool {
        words.starts_with("type")
    }

    fn is_unfinished(&self, words: &str) -> bool {
        words.ends_with(" the")
    }

    fn take_turn(&self) -> Option<Box<dyn ActingTurn>> {
        let acts = Acts::begin(&self.acting)?;
        self.turns.set(self.turns.get() + 1);
        Some(Box::new(FakeTurn {
            desk: self.me.upgrade()?,
            _acts: acts,
        }))
    }

    fn delegate(&self, job: &str) -> Result<Delegated, String> {
        let acts = Acts::begin(&self.acting).ok_or("busy")?;
        let (takes, stopped, job) = (self.jobs_take.get(), self.stopped.clone(), job.to_owned());
        Ok(Delegated {
            task: self.add_task(&job),
            ended: Box::pin(async move {
                let ended = timeout(takes, stopped.notified()).await;
                drop(acts);
                format!("{}: {job}", if ended.is_ok() { "stopped" } else { "done" })
            }),
        })
    }

    fn add_task(&self, title: &str) -> u64 {
        self.tasks.borrow_mut().push(title.into());
        self.tasks.borrow().len() as u64
    }

    fn tasks(&self) -> Value {
        json!(*self.tasks.borrow())
    }

    fn learn(&self, word: &str, on: bool) -> Result<(), String> {
        self.words.learn(word, on)
    }

    /// Like a session, it waits until whoever acts has let go.
    fn stop(&self) -> LocalBoxFuture<'_, ()> {
        self.stops.set(self.stops.get() + 1);
        self.let_go()
    }

    fn make_room(&self) -> LocalBoxFuture<'_, Option<String>> {
        self.rooms.set(self.rooms.get() + 1);
        Box::pin(async {
            self.let_go().await;
            self.elsewhere.take()
        })
    }

    fn unread(&self) -> LocalBoxFuture<'_, Option<Unread>> {
        Box::pin(ready(self.unread.take()))
    }

    fn question(&self) -> Option<Question> {
        self.asks.borrow().clone()
    }

    fn answer(&self, words: &str, seen: Option<&Question>) {
        let reply = self.question().and_then(|question| question.reply(words, seen));
        if reply.is_some() {
            self.asks.take();
        }
        self.answers.borrow_mut().extend(reply);
    }
}

/// Somebody has the one turn, until this is dropped.
struct Acts(Rc<Cell<bool>>);

impl Acts {
    fn begin(acting: &Rc<Cell<bool>>) -> Option<Acts> {
        (!acting.replace(true)).then(|| Acts(acting.clone()))
    }
}

impl Drop for Acts {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

struct FakeTurn {
    desk: Rc<FakeDesk>,
    _acts: Acts,
}

impl ActingTurn for FakeTurn {
    fn act<'a>(&'a self, line: &'a str) -> LocalBoxFuture<'a, Result<Ended, String>> {
        Box::pin(async move {
            self.desk.lines.borrow_mut().push(line.into());
            sleep(self.desk.takes.get()).await;
            let asks = Asks(&self.desk);
            while self.desk.question().is_some() {
                sleep(Duration::from_millis(1)).await;
            }
            drop(asks);
            let how = self.desk.ends.borrow_mut().pop_front().unwrap_or(Ok(How::Ran));
            how.map(|how| Ended {
                line: line.into(),
                on: None,
                how,
                posted: self.desk.posted.get(),
            })
        })
    }
}

/// Whoever drops a line has no question any more.
struct Asks<'a>(&'a FakeDesk);

impl Drop for Asks<'_> {
    fn drop(&mut self) {
        self.0.asks.take();
    }
}

/// Somebody talks, as the microphone hears it at 24 kHz.
pub fn speech(ms: usize) -> Vec<i16> {
    let tone = |i: usize| (6_000.0 * (std::f64::consts::TAU * 200.0 * i as f64 / 24_000.0).sin()) as i16;
    (0..24 * ms).map(tone).collect()
}

pub fn quiet(ms: usize) -> Vec<i16> {
    vec![0; 24 * ms]
}
