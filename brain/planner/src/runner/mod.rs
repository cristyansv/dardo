//! Runs command lines in order: refuse what may not run, let the safety gate
//! judge the rest, look at the screen once more, hand the line to the client
//! and remember how it ended.

mod effect;
mod ended;
mod let_go;
mod send;
#[cfg(test)]
mod tests;
mod turned;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::future::ready;
use std::rc::Rc;

use freefall_gate::{Gate, Verdict};
use freefall_kernel::job::unless;
use freefall_kernel::{Frame, FrameRing, Job, Platform, SessionClock};
use freefall_lines::{Button, Command, ElementTable, Elements, Grammar, Hold, Point, Scale, Verb};
use freefall_picture::Area;
use freefall_protocol::brain::DrawEvent;

use self::ended::Miss;
pub(crate) use self::turned::Turned;
use crate::card::answer_card;
use crate::clocks::{Marks, Unseen};
use crate::drawings::{Drawings, drawing_news};
use crate::elements::{ElementStore, TABLE_WAIT};
use crate::forecast::{Forecast, Planned, Where, types_a_text};
use crate::halt::Halt;
use crate::hands::Hands;
use crate::hold::FrameHold;
use crate::journal::Journal;
use crate::reaction::Reaction;
use crate::repeats::RepeatGuard;
use crate::settings::Settings;
use crate::story::{Ended, Story};
use crate::tasks::Tasks;

/// What a run works with.
pub struct Parts {
    pub settings: Settings,
    pub gate: Rc<Gate>,
    pub hands: Rc<dyn Hands>,
    pub ring: Rc<FrameRing>,
    pub hold: Rc<FrameHold>,
    pub elements: Rc<ElementStore>,
    pub tasks: Rc<Tasks>,
    pub journal: Rc<dyn Journal>,
    /// Kept from run to run: the field that one clicked is where the next
    /// one types.
    pub forecast: Rc<RefCell<Forecast>>,
    pub clock: SessionClock,
}

/// A line on its way to the client.
pub struct Step {
    cmd: Command,
    planned: Planned,
    /// The gate's check. It started when the line was written.
    check: Job<Verdict>,
    marks: Marks,
}

pub struct Runner {
    parts: Parts,
    /// What the user asked for.
    task: String,
    pub(crate) halt: Halt,
    pub(crate) story: Story,
    pub(crate) reaction: Reaction,
    pub(crate) repeats: RefCell<RepeatGuard>,
    /// Zooms for the next prompt: the area and its pixels.
    pub(crate) zooms: RefCell<Vec<(Area, Rc<Frame>)>>,
    turned: RefCell<Turned>,
    /// The elements the model was shown.
    table: RefCell<Option<Rc<ElementTable>>>,
    /// The app the last `open` brought.
    opened: RefCell<Option<String>>,
    drawings: Drawings,
    unseen: Unseen,
    /// The buttons that lines of this run hold, and where each went down.
    mouse_down: RefCell<BTreeMap<Button, Point>>,
    recoveries: Cell<u32>,
}

impl Runner {
    pub fn new(task: impl Into<String>, parts: Parts) -> Runner {
        parts.forecast.borrow_mut().new_run(&parts.hands.report());
        Runner {
            task: task.into(),
            halt: Halt::default(),
            story: Story::default(),
            reaction: Reaction::default(),
            repeats: RefCell::default(),
            zooms: RefCell::default(),
            turned: RefCell::default(),
            table: RefCell::default(),
            opened: RefCell::default(),
            drawings: Drawings::new(parts.settings.draw),
            unseen: Unseen::default(),
            mouse_down: RefCell::default(),
            recoveries: Cell::default(),
            parts,
        }
    }

    pub(crate) fn parts(&self) -> &Parts {
        &self.parts
    }

    pub(crate) fn task(&self) -> &str {
        &self.task
    }

    pub(crate) fn table(&self) -> Option<Rc<ElementTable>> {
        self.table.borrow().clone()
    }

    pub(crate) fn opened(&self) -> Option<String> {
        self.opened.borrow().clone()
    }

    /// End the run. The first reason is the one the user hears.
    pub fn stop(&self, why: &str) {
        self.halt.stop(why);
    }

    /// Something happened to the drawings on the client's screen.
    pub fn drawings_changed(&self, event: &DrawEvent) {
        self.drawings.changed(event);
        self.story.tell_once(drawing_news(event));
    }

    /// Every line so far and how it ended.
    pub fn lines(&self) -> Vec<Ended> {
        self.story.lines().clone()
    }

    /// What the user was told, in order.
    pub fn said(&self) -> Vec<String> {
        self.story.said().clone()
    }

    /// Run lines nobody planned: the user's own, or a voice model's. Returns
    /// what ran and how it ended, one entry per line.
    pub async fn act(&self, lines: &[String]) -> Result<Vec<Ended>, String> {
        let frame = self.parts.ring.newest().ok_or("need a frame")?;
        self.start_turn();
        let commands = self.read_all(lines, &frame).await?;
        if commands.is_empty() {
            return Err("need at least one command".into());
        }
        let work = async {
            for cmd in commands {
                if has_a_place(&cmd) {
                    // A line before it may have opened a dialog: the gate names
                    // what a click lands on from the newest table.
                    self.look(&self.parts.ring.newest().unwrap_or_else(|| frame.clone()))
                        .await;
                }
                let marks = Marks::at(self.parts.clock.now(), frame.t);
                self.run(self.plan(cmd, &frame, marks), &frame).await;
                if self.halt.is_set() || self.turned.borrow().refused {
                    break;
                }
            }
        };
        let _ = unless(self.halt.stop_asked(), work).await;
        self.let_go().await;
        Ok(self.lines())
    }

    /// The lines planned so far have run: start afresh on `frame`. Returns
    /// what the last turn did.
    pub(crate) async fn new_turn(&self, frame: &Frame) -> Turned {
        self.look(frame).await;
        self.start_turn()
    }

    fn start_turn(&self) -> Turned {
        self.drawings.new_turn();
        self.repeats.borrow_mut().new_turn();
        self.parts.forecast.borrow_mut().new_turn(self.parts.gate.held());
        self.turned.take()
    }

    async fn look(&self, frame: &Frame) {
        self.table
            .replace(self.parts.elements.wait_for(frame, TABLE_WAIT).await);
    }

    pub(crate) fn turned(&self) -> Turned {
        self.turned.take()
    }

    /// Start checking a line while the lines before it still run.
    pub(crate) fn plan(&self, cmd: Command, frame: &Rc<Frame>, marks: Marks) -> Step {
        let Parts {
            gate, hands, forecast, ..
        } = &self.parts;
        let (table, report) = (self.table(), hands.report());
        let elements = table.as_ref().map(|table| &table.elements);
        let ask = |place| match place {
            Where::Under(at) => hands.under(at, frame),
            Where::Keys if self.needs_the_keys(&cmd) => hands.keys(),
            Where::Keys => Box::pin(ready(None)),
        };
        let planned = forecast.borrow_mut().plan(&cmd, elements, &report, ask);
        let check = {
            let (gate, cmd, frame) = (gate.clone(), cmd.clone(), frame.clone());
            let (context, planned) = (self.context(), planned.clone());
            Job::spawn(async move {
                gate.assess(&cmd, Some(&frame), &context, &planned.landing().await, true)
                    .await
            })
        };
        Step {
            cmd,
            planned,
            check,
            marks,
        }
    }

    /// What has them says what to ask the user about, and whether a text has a
    /// place to go.
    fn needs_the_keys(&self, cmd: &Command) -> bool {
        self.parts.gate.asks() || types_a_text(cmd)
    }

    /// What the gate knows about the run.
    fn context(&self) -> String {
        format!("Task: {}\nRecent: {}", self.task, self.story.recent(4))
    }

    /// Run a line in its turn.
    pub(crate) async fn run(&self, step: Step, frame: &Rc<Frame>) {
        let cmd = step.cmd.clone();
        self.turned.borrow_mut().wrote(&cmd);
        let Some(ran) = self.attempt(step, frame).await else {
            return;
        };
        self.took_effect(&cmd, ran, frame).await;
        // A model is told to write `answer` for what is long, and often says it.
        if self.parts.settings.draw
            && let Verb::Say(words) = &cmd.verb
            && let Some(card) = answer_card(words)
        {
            let marks = Marks::at(self.parts.clock.now(), frame.t);
            self.attempt(self.plan(card, frame, marks), frame).await;
        }
    }

    /// Tell the client what else is known about earlier lines.
    pub(crate) fn update_clocks(&self) {
        let limit = self.parts.settings.reaction.as_secs_f64();
        for (id, marks) in self.unseen.look(&self.parts.ring, limit) {
            self.parts.hands.clocks(id, &marks);
        }
    }

    /// The model is asked with a frame from `seen`.
    pub(crate) fn shown(&self, seen: f64) {
        self.update_clocks();
        for (id, marks) in self.unseen.show(seen, self.parts.clock.now()) {
            self.parts.hands.clocks(id, &marks);
        }
    }

    /// Only a line that names an element by its number has to wait for the
    /// elements.
    async fn read_all(&self, lines: &[String], frame: &Frame) -> Result<Vec<Command>, String> {
        let read = |table: Option<Rc<ElementTable>>| {
            let elements = table.as_ref().map(|table| &table.elements);
            let read = |line: &String| self.read(line, frame, elements);
            lines.iter().map(read).collect::<Result<Vec<_>, _>>()
        };
        if let Ok(commands) = read(None) {
            return Ok(commands);
        }
        self.look(frame).await;
        read(self.table())
    }

    /// A line of somebody who counts in pixels.
    fn read(&self, line: &str, frame: &Frame, elements: Option<&Elements>) -> Result<Command, String> {
        if line.contains(['\n', '\r']) {
            return Err(format!("more than one line: {line:?}"));
        }
        let grammar = Grammar {
            scale: Scale::Pixels(frame.width.into(), frame.height.into()),
            elements,
            windows: self.parts.settings.platform == Platform::Windows,
        };
        match grammar.read(line) {
            Some(Ok(cmd)) => Ok(cmd),
            Some(Err(rejected)) => Err(format!("bad line {line:?}: {}", rejected.reason)),
            None => Err(format!("not a command: {line:?}")),
        }
    }
}

/// It lands on what is at a place, or under the pointer.
fn has_a_place(cmd: &Command) -> bool {
    let is_button = matches!(cmd.verb, Verb::Hold(Hold::Mouse(_)) | Verb::Release(_));
    is_button || cmd.point().is_some()
}
