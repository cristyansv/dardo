//! Asks the model for its next lines and runs them while it is still writing.

use std::cell::Cell;
use std::convert::Infallible;
use std::future::pending;
use std::rc::Rc;

use freefall_kernel::job::unless;
use freefall_kernel::model::Cause;
use freefall_kernel::{Frame, Message, ModelError, Platform, Role, StreamTiming, Turn};
use freefall_picture::Area;
use freefall_protocol::Mode;
use futures_util::StreamExt;
use futures_util::future::{LocalBoxFuture, ready, try_join};
use serde_json::json;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::time::Instant;

use super::Planner;
use crate::clocks::Marks;
use crate::prompt::{self, Context};
use crate::reply::{Reply, Written};
use crate::runner::{Parts, Step};
use crate::settings::scale;

/// Lines that ran, in the prompt.
const LINES_SHOWN: usize = 12;

/// At or above this the task ends as soon as a turn acted, without asking the
/// model whether it is done.
const SURELY_DONE: f64 = 0.8;

/// What the model is told of a reply that ended where the connection did.
pub(super) const CUT_OFF: &str =
    "The connection was lost, and your last reply broke off there. Go on from what the screen shows.";

/// Why a turn ended before its reply did.
pub(super) enum Cut {
    /// The screen already showed the task complete.
    Done,
    /// The call failed after this many lines.
    Failed(ModelError, usize),
}

/// What was left for the next prompt.
struct Extras {
    news: Vec<String>,
    zooms: Vec<(Area, Rc<Frame>)>,
}

impl Planner {
    /// Ask the model for its next lines and run them as they come. The answer
    /// is whether the reply came to its end: the connection may before.
    pub(super) async fn ask(&self, n: u32, frames: &[Rc<Frame>], maybe_done: bool) -> Result<bool, Cut> {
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
        ended.map(|(is_whole, ())| is_whole)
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

    /// Hand over each line as soon as the model finished writing it. The answer
    /// is that of [`Self::ask`].
    async fn read(
        &self,
        messages: &[Message],
        images: &[Rc<Frame>],
        frame: &Rc<Frame>,
        asked: f64,
        queue: UnboundedSender<Step>,
        lines: &Cell<usize>,
    ) -> Result<bool, ModelError> {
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
        journal.asks();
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
        let mut reply = Reply::new(frame, elements, settings, &runner.story, &**journal);
        let mut stream = self.minds.model.stream(turn);
        let (online, mut is_whole) = (&self.minds.online, true);
        loop {
            let Ok(piece) = unless(runner.halt.asked(), unless(online.goes(), stream.next())).await else {
                break;
            };
            let now = clock.now();
            if matches!(piece, Ok(Some(_))) {
                journal.writes();
            }
            match piece.unwrap_or_else(|()| Some(Err(ModelError::network("the connection was lost")))) {
                None => {
                    hand_over(reply.end(timing.truncated.get(), now)?);
                    break;
                }
                // What it wrote until then has its effect.
                Some(Err(error)) if lines.get() > 0 && (error.cause == Cause::Network || !online.is()) => {
                    runner.story.tell(CUT_OFF);
                    is_whole = false;
                    break;
                }
                Some(piece) => hand_over(reply.feed(&piece?, now)),
            }
        }
        let since = |t: Option<Instant>| t.map(|t| (t - timing.started).as_millis() as u64);
        journal.note(
            "reply",
            json!({
                "text": reply.text, "first_token_ms": since(timing.first_token()),
                "input_tokens": timing.input_tokens.get(), "cached_tokens": timing.cached_tokens.get(),
                "output_tokens": timing.output_tokens.get(),
            }),
        );
        Ok(is_whole)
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
