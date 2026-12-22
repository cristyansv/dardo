//! What the tests of this crate share.

use std::cell::RefCell;
use std::future::pending;
use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::Platform;
use freefall_kernel::speech::Samples;
use freefall_live::testing::World;
use freefall_live::{Finder, News};
use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio::sync::oneshot;
use tokio::task::{LocalSet, spawn_local};
use tokio::time::{Instant, sleep};

use crate::realtime::{Parts, Realtime};
use crate::service::{Event, Facts, Input, Service};

/// A service that takes a film of the screen, one picture a second.
pub fn facts() -> Facts {
    Facts {
        fps: 1.0,
        burst_fps: 1.0,
        kept: None,
        longest_side: None,
        duplex: false,
        follows_playback: true,
        ready_within: None,
        silence_after: None,
    }
}

pub fn duplex() -> Facts {
    Facts {
        duplex: true,
        follows_playback: false,
        ..facts()
    }
}

/// What a service was told.
#[derive(Debug, Clone)]
pub enum Told {
    Sound(Samples),
    Screen,
    Note(String),
    Result(String, Value),
}

/// The service's end of a conversation, which the test plays.
struct Script {
    facts: Facts,
    told: Rc<RefCell<Vec<(Instant, Told)>>>,
    events: oneshot::Sender<UnboundedSender<Event>>,
    over: oneshot::Receiver<String>,
}

impl Service for Script {
    fn facts(&self) -> Facts {
        self.facts
    }

    fn carry(
        self: Box<Self>,
        mut inputs: UnboundedReceiver<Input>,
        events: UnboundedSender<Event>,
    ) -> LocalBoxFuture<'static, String> {
        assert!(self.events.send(events).is_ok());
        let (told, over) = (self.told, self.over);
        spawn_local(async move {
            while let Some(input) = inputs.recv().await {
                let input = match input {
                    Input::Sound(samples) => Told::Sound(samples),
                    Input::Screen(shot) => {
                        let _ = shot.sent.send(());
                        Told::Screen
                    }
                    Input::Note(text) => Told::Note(text),
                    Input::Result { id, result, .. } => Told::Result(id, result),
                };
                told.borrow_mut().push((Instant::now(), input));
            }
        });
        Box::pin(async move {
            match over.await {
                Ok(why) => why,
                Err(_) => pending().await,
            }
        })
    }
}

/// A conversation with a service the test plays.
pub struct Scene {
    pub world: World,
    pub live: Realtime,
    pub told: Rc<RefCell<Vec<(Instant, Told)>>>,
    events: UnboundedSender<Event>,
    pub over: oneshot::Sender<String>,
}

impl Scene {
    pub async fn play(facts: Facts, speak: bool, test: impl AsyncFnOnce(Scene)) {
        LocalSet::new()
            .run_until(async {
                let world = World::new();
                let (events, given) = oneshot::channel();
                let (over, ends) = oneshot::channel();
                let told = Rc::default();
                let script = Script {
                    facts,
                    told: Rc::clone(&told),
                    events,
                    over: ends,
                };
                let live = Realtime::start(
                    Box::new(script),
                    "script:test".into(),
                    None,
                    parts(world.finder(), speak),
                );
                let events = given.await.expect("the conversation begins");
                test(Scene {
                    world,
                    live,
                    told,
                    events,
                    over,
                })
                .await;
            })
            .await;
    }

    /// The service says this, and the conversation has taken it in.
    pub async fn says(&self, events: impl IntoIterator<Item = Event>) {
        for event in events {
            self.events.send(event).expect("the conversation goes on");
        }
        sleep(Duration::from_millis(1)).await;
    }

    pub async fn calls(&self, id: &str, tool: &str, args: Value) {
        let (id, tool) = (id.into(), tool.into());
        self.says([Event::Call { id, tool, args }]).await;
    }

    pub async fn acts(&self, id: &str, line: &str) {
        self.calls(id, "act", json!({"lines": [line]})).await;
    }

    /// What the user saw and heard since the last time.
    pub fn news(&self) -> Vec<News> {
        self.world.desk.news.take()
    }

    /// The answers to the calls so far.
    pub fn results(&self) -> Vec<(String, Value)> {
        let told = self.told.borrow();
        let results = told.iter().filter_map(|(_, told)| match told {
            Told::Result(id, result) => Some((id.clone(), result.clone())),
            _ => None,
        });
        results.collect()
    }

    /// What the model was told of the jobs that it had handed over.
    pub fn notes(&self) -> Vec<String> {
        let told = self.told.borrow();
        let notes = told.iter().filter_map(|(_, told)| match told {
            Told::Note(text) => Some(text.trim_start_matches("[Freefall note] ").to_owned()),
            _ => None,
        });
        notes.collect()
    }

    /// The seconds from `start` to each screenshot after it.
    pub fn screenshots(&self, start: Instant) -> Vec<f64> {
        let told = self.told.borrow();
        let times = told.iter().filter(|(_, told)| matches!(told, Told::Screen));
        let after = times.filter(|(at, _)| *at > start);
        after.map(|(at, _)| (*at - start).as_secs_f64()).collect()
    }
}

pub fn parts(finder: Finder, speak: bool) -> Parts {
    Parts {
        finder,
        platform: Platform::Macos,
        speak,
        ours: true,
    }
}
