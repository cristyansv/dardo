//! What a conversation may do in this session, and what the app hears of it.

use std::rc::Rc;

use freefall_kernel::redact::redact;
use freefall_lines::{Element, Point};
use freefall_live::{ActingTurn, Delegated, Desk, News};
use freefall_planner::Ended;
use freefall_protocol::brain::{InkDraw, InkShape, LiveActivity, LiveTranscript, Speaker};
use freefall_protocol::{Origin, Say, ev};
use freefall_text::text::{len, squash, suffix};
use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};

use crate::session::floor::Turn;
use crate::session::planning::{Planning, Wanted};
use crate::session::workplace::Workplace;

/// Of what the user said, in characters. They see the end of it.
pub(super) const MAX_WORDS: usize = 400;

/// The model reads about this many tasks.
const TASKS: usize = 8;

pub(super) struct LiveDesk {
    pub(super) place: Rc<Workplace>,
    pub(super) planning: Rc<Planning>,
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

    fn elements(&self) -> LocalBoxFuture<'_, Option<Vec<Element>>> {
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
fn circle((x, y): Point) -> InkDraw {
    const RADIUS: i64 = 14;
    const SHOWS_MS: u64 = 900;
    let size = 2 * RADIUS;
    InkDraw {
        shape: InkShape::Circle,
        x: x - RADIUS,
        y: y - RADIUS,
        w: size,
        h: size,
        ttl_ms: SHOWS_MS,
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
