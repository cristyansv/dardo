//! What a conversation may do in this session, and what the app hears of it.

use std::rc::{Rc, Weak};

use freefall_data::End;
use freefall_gate::{Question, Reply};
use freefall_instant::{Last, is_dictation, is_unfinished};
use freefall_kernel::Model;
use freefall_kernel::redact::redact;
use freefall_lines::{Element, Point};
use freefall_live::{ActingTurn, Delegated, Desk, Eyes, Finder, News, Note, Order, Ordered, Plan};
use freefall_planner::Ended;
use freefall_protocol::brain::{InkDraw, InkShape, LiveActivity, LiveTranscript, PlanUpdated, Speaker, Unread};
use freefall_protocol::{Origin, Say, TaskUpdated, ev};
use freefall_text::text::squash;
use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};

use super::asked::{Asked, end};
use super::board::Board;
use super::floor::Turn;
use super::instant::{Instant, first_step};
use super::live::LiveMode;
use super::planning::{Planning, Wanted};
use super::refusal::BUSY;
use super::spoken::Spoken;
use super::workplace::{By, Workplace, needs_an_app};

/// The model reads about this many tasks.
const TASKS: usize = 8;
/// The `code` of an error that the model itself told.
const GAVE_UP: &str = "failed";
/// What it is told of a job that made room for something else.
const LEFT_OVER: &str = ". Hand over what is left of it, unless they no longer want it.";
/// The same, of any other that is over: its last words were for the user.
const HAS_READ: &str = " (they have read that: reply SILENT, unless there is more to do for them)";

pub struct LiveDesk {
    pub place: Rc<Workplace>,
    pub planning: Rc<Planning>,
    /// Of the task that it is for. Without one, each reply that acts takes the
    /// turn.
    pub turn: Option<Rc<Turn>>,
    pub asked: Rc<Asked>,
    pub spoken: Rc<Spoken>,
    /// Where the conversation is held that this desk is for. A task has none.
    pub live: Weak<LiveMode>,
}

impl LiveDesk {
    /// Finds on this desk what a model names. `pointer`: another model, for
    /// what accessibility does not list.
    pub fn finder(self, pointer: Option<Rc<dyn Model>>) -> Finder {
        let place = self.place.clone();
        Finder {
            desk: Rc::new(self),
            eyes: Eyes::new(place.screen.ring.clone(), place.screen.hold.clone(), place.clock),
            // One that cannot be made is told with the first line.
            judge: place.decider().unwrap_or_default(),
            pointer,
        }
    }
}

impl Desk for LiveDesk {
    fn tell(&self, news: News) {
        self.spoken.hears(&news);
        let wire = &self.place.client.wire;
        match news {
            News::Talking(active) => wire.talks(Speaker::User, active),
            News::Heard {
                words,
                complete,
                goes_on,
            } => {
                self.asked.hear(&words, complete, goes_on);
                if complete {
                    self.planning.overhears(&words);
                }
                wire.tell(ev::LIVE_TRANSCRIPT, &said(Speaker::User, &words, complete));
            }
            News::Answered(words) => wire.tell(ev::LIVE_TRANSCRIPT, &said(Speaker::User, &words, true)),
            News::HeldBack => self.asked.answered(&Reply::No),
            News::Answers { words, complete } => {
                self.asked.told(&words);
                wire.tell(ev::LIVE_TRANSCRIPT, &said(Speaker::Agent, &words, complete));
            }
            News::Through => wire.tell(ev::LIVE_TRANSCRIPT, &said(Speaker::Agent, "", true)),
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
            News::Says(text) => {
                self.asked.told(&text);
                wire.tell(ev::SAY, &Say { text });
                self.place.client.did(Last::said(self.place.clock.now()));
            }
            News::Failed(failure) => {
                self.asked.told(&failure.what);
                self.place.failed(GAVE_UP, failure);
            }
            News::Found(at) => wire.tell(ev::INK_DRAW, &circle(at)),
            News::Plan(plan) => wire.tell(ev::PLAN_UPDATED, &listed(plan)),
            News::Muted => {
                if let Some(live) = self.live.upgrade() {
                    live.mute();
                }
            }
        }
    }

    fn note(&self, note: Note<'_>) {
        match note {
            Note::Asks(_) => {
                let client = &self.place.client;
                let keys = client.reported.report(client.last_line()).focus;
                self.asked.sees(keys.as_deref());
            }
            Note::Names(line) => self.asked.writes(line),
            _ => {}
        }
        self.spoken.notes(note);
    }

    fn begins(&self) {
        self.place.begins();
    }

    fn elements(&self) -> LocalBoxFuture<'_, Option<Vec<Element>>> {
        Box::pin(async {
            match self.place.terms.can("ax.query") {
                true => self.place.client.elements().await,
                false => None,
            }
        })
    }

    fn order(&self, words: &str) -> Option<Order> {
        let order = Instant::read(words, None, true, &self.place)?;
        let (place, spoken) = (self.place.clone(), self.spoken.clone());
        // "Send it" may go on with "to Ana". Ultra fast it does not wait for
        // that.
        let is_harmless = order.is_harmless() || place.terms.ultra_fast && order.sends();
        let run = Box::pin(async move {
            let Some(turn) = place.floor.take_for(spoken.trace()) else {
                return Ordered::Failed(order.give_back(&place, BUSY.into()));
            };
            // Before its lines: a text asks the app what has the keys.
            if order.needs_an_app() {
                place.next_by(By::Live);
            }
            order.run(&place, turn).await
        });
        Some(Order { is_harmless, run })
    }

    fn cancel(&self, words: &str, was_busy: bool) -> Option<Order> {
        let cancel = Instant::cancels(words, was_busy || self.spoken.was_busy(), &self.place)?;
        let (place, trace) = (self.place.clone(), self.spoken.cancels(words));
        let run = Box::pin(async move {
            match place.floor.take_for(trace) {
                Some(turn) => cancel.run(&place, turn).await,
                None => Ordered::Nothing,
            }
        });
        Some(Order {
            is_harmless: false,
            run,
        })
    }

    fn first_step<'a>(&'a self, words: &'a str) -> LocalBoxFuture<'a, Option<String>> {
        // A task was typed, or said with the talk keys.
        Box::pin(first_step(words, self.turn.is_none(), &self.place))
    }

    fn is_dictation(&self, words: &str) -> bool {
        is_dictation(words)
    }

    fn is_unfinished(&self, words: &str) -> bool {
        is_unfinished(words)
    }

    fn take_turn(&self) -> Option<Box<dyn ActingTurn>> {
        let turn = match &self.turn {
            Some(turn) => turn.clone(),
            None => Rc::new(self.place.floor.take_for(self.spoken.works())?),
        };
        let (place, asked) = (self.place.clone(), self.asked.clone());
        Some(Box::new(LiveTurn { place, turn, asked }))
    }

    fn delegate(&self, job: &str) -> Result<Delegated, String> {
        let wanted = Wanted {
            asked: Some(self.asked.cause().asked),
            trace: self.spoken.trace(),
            ..Wanted::new(job, Origin::Model)
        };
        let started = self.planning.start(wanted);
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
                let place = &working.place;
                if place.board.made_room(started.task) {
                    // Nobody can take it up again before that.
                    place.floor.is_free().await;
                }
                how_it_ended(&place.board, started.task)
            }),
        })
    }

    fn add_task(&self, title: &str) -> u64 {
        self.place.board.add(title)
    }

    fn tasks(&self) -> Value {
        json!(self.place.board.reports(TASKS))
    }

    fn learn(&self, word: &str, on: bool) -> Result<(), String> {
        self.place.config.words.learn(word, on)
    }

    fn stop(&self) -> LocalBoxFuture<'_, ()> {
        self.place.traces.stopped(End::ByVoice, &self.spoken.trace());
        Box::pin(self.place.halt("the user said stop"))
    }

    fn make_room(&self) -> LocalBoxFuture<'_, Option<String>> {
        Box::pin(async {
            let task = self.planning.make_room().await?;
            let board = &self.place.board;
            let title = board.tasks.get(task)?.title;
            Some(format!("Their request {title:?} ended: {}", how_it_ended(board, task)))
        })
    }

    fn unread(&self) -> LocalBoxFuture<'_, Option<Unread>> {
        Box::pin(self.place.client.unread())
    }

    fn question(&self) -> Option<Question> {
        self.place.client.question()
    }

    fn answer(&self, words: &str, seen: Option<&Question>) {
        self.place.client.hears(words, seen);
    }
}

/// What the model is told of a task that is over.
fn how_it_ended(board: &Board, task: u64) -> String {
    let TaskUpdated { state, notes, .. } = board.describe(task).expect("it is on the list");
    let note = notes.iter().flatten().last().map_or("", |note| note);
    let next = match state.as_str() {
        _ if board.made_room(task) => LEFT_OVER,
        "done" | "stopped" if !note.is_empty() => HAS_READ,
        _ => "",
    };
    format!("{state}: {note}{next}")
}

fn said(role: Speaker, words: &str, complete: bool) -> LiveTranscript {
    LiveTranscript {
        role,
        text: end(words).into(),
        is_final: Some(complete),
    }
}

/// As the app gets it.
fn listed(Plan { steps, done }: Plan) -> PlanUpdated {
    let places = steps.iter().enumerate().filter(|(_, step)| step.is_added);
    PlanUpdated {
        added: places.map(|(place, _)| place).collect(),
        steps: steps.into_iter().map(|step| step.says).collect(),
        done,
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
    asked: Rc<Asked>,
}

impl ActingTurn for LiveTurn {
    fn act<'a>(&'a self, line: &'a str) -> LocalBoxFuture<'a, Result<Ended, String>> {
        if needs_an_app(line) {
            self.place.next_by(By::Live);
        }
        self.asked.writes(line);
        let ended = self.place.act(self.turn.clone(), self.asked.clone(), vec![line.into()]);
        Box::pin(async {
            let mut lines = ended.await.map_err(|refusal| refusal.to_string())?;
            lines.pop().ok_or("the line did not run".into())
        })
    }
}

#[cfg(test)]
mod tests;
