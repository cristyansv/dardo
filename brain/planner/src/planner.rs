//! One task, turn by turn: show the model the screen, run the lines it
//! writes while it is still writing, check what happened, and ask again.

use std::cell::Cell;
use std::convert::Infallible;
use std::future::pending;
use std::ops::ControlFlow::{self, Break, Continue};
use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::clock::seconds;
use freefall_kernel::job::unless;
use freefall_kernel::model::Cause;
use freefall_kernel::{Decider, Frame, Message, Model, ModelError, Platform, Role, StreamTiming, Turn};
use freefall_picture::Area;
use freefall_protocol::Mode;
use futures_util::StreamExt;
use futures_util::future::{LocalBoxFuture, ready, try_join};
use serde_json::json;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::time::{Instant, sleep};

use crate::clocks::Marks;
use crate::outcome::Outcome;
use crate::prompt::{self, AppNotes, Context};
use crate::repeats::Repeat;
use crate::reply::{Reply, Written};
use crate::runner::{Parts, Runner, Step, Turned};
use crate::settings::scale;
use crate::surprise::Restless;
use crate::verify::Look;

/// How long the first frame of a session may take.
const FIRST_FRAME: Duration = Duration::from_secs(5);
/// How long a run waits while the client does not send the screen.
const HELD_AT_MOST: Duration = Duration::from_secs(30);
/// The client just resumed: its next frame is on the way.
const AFTER_HOLD: Duration = Duration::from_secs(2);
const NO_FRAMES: &str = "no frames captured (Screen Recording permission? The Mac app also holds frames while \
                         Accessibility is off or a focused password field cannot be hidden)";
/// Lines that ran, in the prompt.
const LINES_SHOWN: usize = 12;
/// At or above this the task ends as soon as a turn acted, without asking the
/// model whether it is done.
const SURELY_DONE: f64 = 0.8;

/// What the session tells the model besides the task.
pub struct Briefing {
    /// Said every turn. They can hold the user's memory, so the journal never
    /// sees them.
    pub hints: Vec<String>,
    /// The user's notes for the app in front.
    pub app_notes: Box<dyn Fn() -> Option<AppNotes>>,
}

/// Who thinks during a run.
pub struct Minds {
    pub model: Rc<dyn Model>,
    /// Judges the screen while the model works. Without one nobody notices
    /// that a plan is stale or that the task is already complete.
    pub decider: Option<Rc<dyn Decider>>,
    /// Looks at the screen once the model says done. Without one nothing is
    /// verified.
    pub checker: Option<Rc<dyn Decider>>,
}

pub struct Planner {
    pub(crate) runner: Rc<Runner>,
    pub(crate) minds: Minds,
    briefing: Briefing,
    pub(crate) restless: Restless,
    /// The model heard that the screen does not show its task done, and has
    /// not acted since.
    doubted: Cell<bool>,
}

/// Why a turn ended before its reply did.
enum Cut {
    /// The screen already showed the task complete.
    Done,
    /// The call failed after this many lines.
    Failed(ModelError, usize),
}

/// The kinds of failure a turn was already planned again for.
#[derive(Default)]
struct Tried {
    unreadable: bool,
    blip: bool,
}

/// What was left for the next prompt.
struct Extras {
    news: Vec<String>,
    zooms: Vec<(Area, Rc<Frame>)>,
}

impl Planner {
    pub fn new(runner: Rc<Runner>, minds: Minds, briefing: Briefing) -> Planner {
        Planner {
            runner,
            minds,
            briefing,
            restless: Restless::default(),
            doubted: Cell::default(),
        }
    }

    /// Work until the task is done, the user stops it or it gets nowhere. The
    /// mouse button is let go however it ends.
    pub async fn run(&self) -> Outcome {
        let outcome = unless(self.runner.halt.stop_asked(), self.turns())
            .await
            .unwrap_or_else(Outcome::Stopped);
        self.runner.let_go().await;
        self.runner.update_clocks();
        self.parts()
            .journal
            .note("run", json!({"ended": outcome.as_str(), "problem": outcome.problem()}));
        outcome
    }

    pub(crate) fn parts(&self) -> &Parts {
        self.runner.parts()
    }

    async fn turns(&self) -> Outcome {
        let settings = &self.parts().settings;
        let start = Instant::now();
        // The last turn acted as it meant to: maybe there is nothing left.
        let mut maybe_done = false;
        for n in 1..=settings.max_turns {
            if start.elapsed() > settings.max_time {
                return Outcome::OutOfTime;
            }
            match self.turn(n, maybe_done).await {
                Continue(whole) => maybe_done = whole,
                Break(outcome) => return outcome,
            }
        }
        Outcome::OutOfTurns(settings.max_turns)
    }

    async fn turn(&self, n: u32, maybe_done: bool) -> ControlFlow<Outcome, bool> {
        let runner = &self.runner;
        if runner.halt.new_turn() {
            runner.let_go().await; // it was cut short, maybe in the middle of a stroke
        }
        let changes = self.parts().ring.changes();
        let mut tried = Tried::default();
        loop {
            let frames = match self.frames().await {
                Ok(frames) => frames,
                Err(why) => return Break(Outcome::failed(why)),
            };
            match self.ask(n, &frames, maybe_done && !tried.any()).await {
                Ok(()) => break,
                Err(Cut::Done) => return Break(Outcome::Done { summary: None }),
                Err(Cut::Failed(error, lines)) => {
                    if lines > 0 || !self.worth_another_try(&error, &mut tried).await {
                        return Break(self.call_failed(&error, &tried));
                    }
                }
            }
        }
        if let Some(why) = runner.halt.stopped() {
            return Break(Outcome::Stopped(why));
        }
        let turned = runner.turned();
        self.judge(n, &turned, changes).await?;
        Continue(turned.is_whole())
    }

    /// The newest frames, oldest first, that a plan can be made from.
    pub(crate) async fn frames(&self) -> Result<Vec<Rc<Frame>>, String> {
        let Parts {
            ring, hold, settings, ..
        } = self.parts();
        if ring.wait_for(|_| true, FIRST_FRAME).await.is_none() {
            return Err(NO_FRAMES.into());
        }
        let trusted = |f: &Frame| hold.trusts(f);
        let found = match ring.wait_for(trusted, HELD_AT_MOST).await {
            None if !hold.is_on() => ring.wait_for(trusted, AFTER_HOLD).await,
            found => found,
        };
        if found.is_none() {
            return Err(format!("the app stopped sending the screen: {}", hold.why()));
        }
        let mut frames = ring.latest(settings.frames_per_turn.max(1));
        frames.retain(|f| hold.trusts(f));
        Ok(frames)
    }

    /// Ask the model for its next lines and run them as they come.
    async fn ask(&self, n: u32, frames: &[Rc<Frame>], maybe_done: bool) -> Result<(), Cut> {
        let (runner, frame) = (&self.runner, &frames[frames.len() - 1]);
        runner.new_turn(frame).await;
        let asked = self.parts().clock.now();
        runner.shown(frame.t);
        let extras = Extras {
            news: runner.story.take_news(),
            zooms: runner.zooms.take(),
        };
        let messages = self.messages(n, frames, &extras);
        let images: Vec<_> = frames
            .iter()
            .chain(extras.zooms.iter().map(|(_, zoom)| zoom))
            .cloned()
            .collect();

        let lines = Cell::new(0);
        let (queue, mut steps) = unbounded_channel();
        let read = async {
            let read = self.read(&messages, &images, frame, asked, queue, &lines).await;
            read.map_err(|e| Cut::Failed(e, lines.get()))
        };
        // While the model starts on the next lines, check whether there is
        // anything left to do. Nothing of the new turn runs before the answer.
        let done: LocalBoxFuture<Option<f64>> = if maybe_done {
            Box::pin(self.already_done())
        } else {
            Box::pin(ready(None))
        };
        let act = async {
            if done.await.is_some_and(|p| p >= SURELY_DONE) {
                return Err(Cut::Done);
            }
            while let Some(step) = steps.recv().await {
                runner.run(step, frame).await;
            }
            Ok(())
        };
        let watch = async {
            self.watch(frame, asked).await;
            pending::<Infallible>().await // it only ends the turn, which then says so itself
        };
        let Ok(ended) = unless(watch, try_join(read, act)).await;
        if let Err(Cut::Failed(..)) = ended {
            // The model never saw these: they go with the next prompt.
            runner.story.put_back(extras.news);
            runner.zooms.borrow_mut().splice(..0, extras.zooms);
        }
        ended.map(|_| ())
    }

    fn messages(&self, n: u32, frames: &[Rc<Frame>], extras: &Extras) -> [Message; 2] {
        let Parts {
            settings,
            hands,
            tasks,
            journal,
            ..
        } = self.parts();
        let frame = &frames[frames.len() - 1];
        let table = self.runner.table();
        let news: Vec<_> = extras
            .news
            .iter()
            .cloned()
            .chain(about_zooms(frames.len(), &extras.zooms))
            .collect();
        journal.note(
            "turn",
            json!({
                "turn": n, "frame": frame.seq, "news": news,
                "elements": table.as_ref().map_or(0, |table| table.elements.rows.len()),
            }),
        );
        let background = settings.mode == Mode::Background && settings.platform == Platform::Macos;
        let hints: Vec<_> = background
            .then(|| prompt::BACKGROUND.to_owned())
            .into_iter()
            .chain(self.briefing.hints.clone())
            .collect();
        let text = Context {
            task: self.runner.task(),
            frame,
            turn: n,
            settings,
            held: &hands.report().held,
            confirmed: &self.runner.story.recent(LINES_SHOWN),
            feedback: &news,
            hints: &hints,
            notes: &tasks.active().map(|t| tasks.notes(t.id)).unwrap_or_default(),
            tasks: &tasks.summary(),
            app_notes: (self.briefing.app_notes)().as_ref(),
            elements: &table
                .as_ref()
                .map(|table| table.lines(scale(settings.space, frame)))
                .unwrap_or_default(),
            more_elements: table.as_ref().is_some_and(|table| table.is_cut),
        }
        .text();
        let system = prompt::system(settings, table.is_some());
        [Message::new(Role::System, system), Message::new(Role::User, text)]
    }

    /// Hand over each line as soon as the model finished writing it.
    async fn read(
        &self,
        messages: &[Message],
        images: &[Rc<Frame>],
        frame: &Rc<Frame>,
        asked: f64,
        queue: UnboundedSender<Step>,
        lines: &Cell<usize>,
    ) -> Result<(), ModelError> {
        let (
            runner,
            Parts {
                settings,
                clock,
                journal,
                ..
            },
        ) = (&self.runner, self.parts());
        let timing = StreamTiming::start();
        let turn = Turn {
            messages,
            images,
            max_tokens: settings.max_tokens,
            timing: &timing,
        };
        let hand_over = |written: Vec<Written>| {
            for Written { cmd, started, ended } in written {
                lines.set(lines.get() + 1);
                let marks = Marks {
                    seen: Some(frame.t),
                    asked: Some(asked),
                    answered: timing.headers().map(|t| clock.at(t)),
                    line_started: Some(started),
                    line_ended: Some(ended),
                    ..Marks::default()
                };
                // Nobody listens only when the turn is over.
                let _ = queue.send(runner.plan(cmd, frame, marks));
            }
        };
        let table = runner.table();
        let elements = table.as_ref().map(|table| &table.elements);
        let mut reply = Reply::new(frame, elements, settings, &runner.story);
        let mut stream = self.minds.model.stream(turn);
        loop {
            let Ok(piece) = unless(runner.halt.asked(), stream.next()).await else {
                break;
            };
            let now = clock.now();
            match piece {
                None => {
                    hand_over(reply.end(timing.truncated.get(), now)?);
                    break;
                }
                Some(piece) => match reply.feed(&piece?, now) {
                    Ok(written) => hand_over(written),
                    Err(_) => break,
                },
            }
        }
        let since = |t: Option<Instant>| t.map(|t| (t - timing.started).as_millis() as u64);
        journal.note(
            "reply",
            json!({
                "text": reply.text(), "first_token_ms": since(timing.first_token()),
                "input_tokens": timing.input_tokens.get(), "output_tokens": timing.output_tokens.get(),
            }),
        );
        Ok(())
    }

    /// Whether to plan the turn again after a failed call that ran nothing:
    /// once for a reply the server could not read, and once for a busy server
    /// or a broken connection.
    async fn worth_another_try(&self, error: &ModelError, tried: &mut Tried) -> bool {
        if error.unreadable_reply() && !std::mem::replace(&mut tried.unreadable, true) {
            self.runner.story.tell(
                "Your last reply could not be read by the model server. Answer in plain command lines only, one per \
                 line, with no XML or tool-call markup.",
            );
            return true;
        }
        match error.blip_delay() {
            Some(wait) if !std::mem::replace(&mut tried.blip, true) => {
                sleep(seconds(wait)).await;
                true
            }
            _ => false,
        }
    }

    fn call_failed(&self, error: &ModelError, tried: &Tried) -> Outcome {
        let cause: String = error.to_string().chars().take(200).collect();
        let why = match error.next_step() {
            _ if tried.unreadable && error.unreadable_reply() => format!(
                "the model server could not read the model's reply twice in a row, so the task stopped ({cause}). Try \
                 again, or pick another model."
            ),
            Some(step) => {
                let again = if tried.blip { " after one retry" } else { "" };
                format!("{step} (the model call failed{again}: {cause})")
            }
            None => error.to_string(),
        };
        Outcome::Failed {
            why,
            model: Some(self.minds.model.name().chars().take(80).collect()),
            late: error.cause == Cause::TimedOut,
        }
    }

    /// What a finished turn means for the run.
    async fn judge(&self, n: u32, turned: &Turned, changes: u64) -> ControlFlow<Outcome> {
        let (runner, settings) = (&self.runner, &self.parts().settings);
        if turned.acted {
            self.doubted.set(false);
        }
        if settings.guide() && turned.ran && (turned.done.is_some() || !turned.inspected) {
            // Answered: the user acts next. When every line was refused, the
            // model gets another turn with the reasons.
            let said = runner.story.said();
            let words = || said[said.len().saturating_sub(2)..].join(" ");
            let summary = turned.done.clone().unwrap_or_else(words);
            return Break(Outcome::Done {
                summary: Some(if summary.is_empty() { "answered".into() } else { summary }),
            });
        }
        if let Some(claim) = &turned.done {
            return self.check_done(n, claim, changes).await;
        }
        if let Some(question) = runner.story.said().last().filter(|_| turned.asks()) {
            // Another turn would only ask again on the same screen.
            return Break(Outcome::Asked {
                question: question.clone(),
            });
        }
        self.settle().await;
        self.progress(changes)
    }

    /// The model said done. Believe it when the screen shows it.
    async fn check_done(&self, n: u32, claim: &str, changes: u64) -> ControlFlow<Outcome> {
        let settings = &self.parts().settings;
        let done = || {
            Break(Outcome::Done {
                summary: Some(claim.into()),
            })
        };
        let unverified = |why: String| {
            Break(Outcome::Unverified {
                claim: claim.into(),
                why: format!("the model said done, {why}"),
            })
        };
        let reacted = self.settle().await;
        let doubt = match self.verify(claim, reacted).await {
            Look::Shown => return done(),
            Look::Unknown(_) if settings.dry_run() => return done(),
            // It may well have worked: no answer is no reason to do it again.
            Look::Unknown(why) => return unverified(why),
            Look::Doubt(why) => why,
        };
        if settings.dry_run() {
            return unverified(format!("but {doubt}; in a dry run the screen never changes"));
        }
        if self.doubted.replace(true) {
            return unverified(format!("but {doubt}"));
        }
        self.progress(changes)?;
        if n >= settings.max_turns {
            return unverified(format!("but {doubt}; no turns left"));
        }
        self.runner.story.tell(format!(
            "You wrote done, but {doubt}. Look again and do what is missing. If nothing is, reply with done alone. Do \
             not send, post or pay again unless the screen shows that it failed the first time."
        ));
        Continue(())
    }

    /// Give the screen time to react to the last action. False when a click or
    /// a Return changed nothing: the model hears it.
    async fn settle(&self) -> bool {
        let Parts { settings, ring, .. } = self.parts();
        if settings.dry_run() {
            return true;
        }
        let advice = self.runner.reaction.settle(ring, settings.reaction.as_secs_f64()).await;
        let reacted = advice.is_none();
        advice.into_iter().for_each(|a| self.runner.story.tell(a));
        reacted
    }

    /// Notice a run that goes round in circles.
    fn progress(&self, changes: u64) -> ControlFlow<Outcome> {
        let moved = self.parts().ring.changes() > changes;
        match self.runner.repeats.borrow_mut().end_turn(moved) {
            Repeat::No => {}
            Repeat::Stuck(lines) => return Break(Outcome::Stuck(lines)),
            Repeat::First(lines) => self.runner.story.tell(format!(
                "You wrote exactly the same actions as last turn: {}. They did not finish the task. Do something \
                 different, or say what is blocking you. The same actions again will be skipped.",
                lines.join("; ")
            )),
        }
        Continue(())
    }
}

impl Tried {
    fn any(&self) -> bool {
        self.unreadable || self.blip
    }
}

/// How the model reads the zooms it asked for: they come after the frames.
fn about_zooms(frames: usize, zooms: &[(Area, Rc<Frame>)]) -> Option<String> {
    let each = zooms.iter().enumerate().map(
        |(
            i,
            (
                Area {
                    left,
                    top,
                    right,
                    bottom,
                },
                _,
            ),
        )| {
            format!(
                "Image {} shows inspect ({left}, {top}, {right}, {bottom}).",
                frames + 1 + i
            )
        },
    );
    let each = each.collect::<Vec<_>>().join(" ");
    (!zooms.is_empty()).then(|| {
        format!(
            "Use image {frames} for screen coordinates. Zooms from the previous turn use pixel bounds (left, top, right, \
             bottom). {each}"
        )
    })
}

#[cfg(test)]
mod tests;
