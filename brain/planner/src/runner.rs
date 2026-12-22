//! Runs command lines in order: refuse what may not run, let the safety gate
//! judge the rest, look at the screen once more, hand the line to the client
//! and remember how it ended.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use freefall_gate::{AX_FOCUS_FAILED, Action, Gate, Verdict};
use freefall_kernel::job::unless;
use freefall_kernel::{Frame, FrameRing, Job, Platform, SessionClock};
use freefall_lines::drawing::Shape;
use freefall_lines::{Button, Command, ElementTable, Elements, Grammar, Hold, Place, Point, Scale, Task, Verb, links};
use freefall_picture::{Area, Picture};
use freefall_protocol::brain::DrawEvent;
use serde_json::json;
use tokio::time::timeout;

use crate::card;
use crate::clocks::{Marks, Unseen};
use crate::drawings::{Drawings, drawing_news};
use crate::elements::{ElementStore, TABLE_WAIT};
use crate::forecast::{Forecast, Planned};
use crate::halt::Halt;
use crate::hands::{Hands, Line, LineId, Ran};
use crate::hold::FrameHold;
use crate::journal::Journal;
use crate::reaction::{Before, Posted, Reaction};
use crate::refusal::{self, Refusal, lets_go};
use crate::repeats::RepeatGuard;
use crate::settings::Settings;
use crate::sight;
use crate::story::{Ended, How, Story};
use crate::strokes::StrokeLimit;
use crate::tasks::Tasks;

/// Refusals in a row that the model may work around before the run stops.
const MAX_RECOVERIES: u32 = 2;
/// How long each of the two lines that let go of the mouse may take.
const LET_GO: Duration = Duration::from_secs(2);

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

/// What the lines of a turn did.
#[derive(Debug, Default)]
pub struct Turned {
    /// The model told the user something.
    told: bool,
    /// It wrote a line that does more than to talk or to take notes, whether
    /// that one ran or not.
    worked: bool,
    strokes: StrokeLimit,
    /// A line could not run, and the lines after it were written as if it had.
    refused: bool,
    /// A line that changes something ran.
    pub acted: bool,
    /// Some line was not refused.
    pub ran: bool,
    pub inspected: bool,
    /// The model wrote `done`, with this summary.
    pub done: Option<String>,
}

impl Turned {
    fn wrote(&mut self, cmd: &Command) {
        match cmd.verb {
            Verb::Say(_) => self.told = true,
            Verb::Note(_) | Verb::Task(_) => {}
            _ => self.worked = true,
        }
    }

    /// It only talked: the model needs the user.
    pub fn asks(&self) -> bool {
        self.told && !self.worked
    }

    /// It acted, and none of its lines was left out.
    pub fn is_whole(&self) -> bool {
        self.acted && !self.refused && !self.strokes.is_capped()
    }
}

/// Why a line did not run.
enum Miss {
    /// The run or the turn is over.
    Stopped,
    /// It may not run as things are.
    Refused(Refusal),
    /// The gate or the user said no.
    Denied(String),
    /// The screen it was written for is gone.
    Outdated(String),
    /// It went out and failed, or could not go out.
    Failed(String),
}

struct Sent {
    id: LineId,
    ran: Ran,
    before: Before,
    /// Outside a dry run the user would have been asked.
    would_ask: bool,
    /// The app's name for what it acted on.
    on: Option<String>,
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
    forecast: RefCell<Forecast>,
    drawings: Drawings,
    unseen: Unseen,
    /// The buttons that lines of this run hold, and where each went down.
    mouse_down: RefCell<BTreeMap<Button, Point>>,
    recoveries: Cell<u32>,
}

impl Runner {
    pub fn new(task: impl Into<String>, parts: Parts) -> Runner {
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
            forecast: RefCell::new(Forecast::new(parts.settings.platform)),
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
        self.new_turn(&frame).await;
        let table = self.table();
        let elements = table.as_ref().map(|table| &table.elements);
        let read = |line: &String| self.read(line, &frame, elements);
        let commands = lines.iter().map(read).collect::<Result<Vec<Command>, _>>()?;
        if commands.is_empty() {
            return Err("need at least one command".into());
        }
        let work = async {
            for cmd in commands {
                // A line before it may have opened a dialog: the gate names
                // what a click lands on from the newest table.
                self.look(&self.parts.ring.newest().unwrap_or_else(|| frame.clone()))
                    .await;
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
        self.drawings.new_turn();
        self.repeats.borrow_mut().new_turn();
        self.forecast
            .borrow_mut()
            .new_turn(self.parts.gate.held(), self.parts.hands.report().front_bundle);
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
        let Parts { gate, hands, .. } = &self.parts;
        let (table, report) = (self.table(), hands.report());
        let elements = table.as_ref().map(|table| &table.elements);
        let ask = |at| hands.under(at, frame);
        let planned = self.forecast.borrow_mut().plan(&cmd, elements, &report, ask);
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
        if self.parts.settings.draw
            && let Some(card) = card::for_long_reply(&cmd)
        {
            let marks = Marks::at(self.parts.clock.now(), frame.t);
            self.attempt(self.plan(card, frame, marks), frame).await;
        }
    }

    async fn attempt(&self, mut step: Step, frame: &Rc<Frame>) -> Option<Ran> {
        let sent = if self.halt.is_set() {
            Err(Miss::Stopped)
        } else if let Some(refusal) = self.refusal(&step) {
            Err(Miss::Refused(refusal))
        } else {
            self.turned.borrow_mut().ran = true;
            let sent = self.send(&mut step, frame).await;
            if sent.is_err() {
                self.drawings.not_shown(&step.cmd);
            }
            sent
        };
        match sent {
            Ok(sent) => Some(self.ran(step, sent)),
            Err(miss) => {
                self.missed(&step.cmd, miss);
                None
            }
        }
    }

    /// Why a line may not run as things are. Nobody is asked about it.
    fn refusal(&self, step: &Step) -> Option<Refusal> {
        let cmd = &step.cmd;
        let mouse_down = !self.mouse_down.borrow().is_empty() || self.parts.gate.mouse_held();
        let mut turned = self.turned.borrow_mut();
        if turned.refused {
            return (!lets_go(cmd, mouse_down)).then(|| Refusal::skipped("an earlier line was refused"));
        }
        refusal::by_mode(cmd, &self.parts.settings)
            .or_else(|| self.drawings.refuse(cmd, self.parts.clock.now()))
            .or_else(|| turned.strokes.refuse(cmd, mouse_down))
            .or_else(|| (cmd.holds_mouse() && step.planned.presses_at.is_none()).then(|| refusal::unplaced_press(cmd)))
            .or_else(|| self.repeats.borrow_mut().refuse(cmd))
    }

    /// Ask the gate and post the line.
    async fn send(&self, step: &mut Step, frame: &Rc<Frame>) -> Result<Sent, Miss> {
        let Parts { gate, hands, ring, .. } = &self.parts;
        let snapped = self.on_element(&step.cmd);
        let cmd = snapped.as_ref().unwrap_or(&step.cmd);
        let preview = Preview {
            hands: &**hands,
            id: hands.begin(cmd, frame),
            sent: Cell::new(false),
        };
        let held = gate.held();
        let mut verdict = gate.finalize(cmd, (&mut step.check).await).await;
        loop {
            if verdict.action == Action::Deny {
                return Err(Miss::Denied(verdict.reason));
            }
            let picture = match self.last_look(cmd, frame).await {
                Ok(picture) => picture,
                Err(miss) => {
                    gate.restore_held(held);
                    self.repeats.borrow_mut().forget(cmd);
                    return Err(miss);
                }
            };
            let before = Before::now(ring);
            preview.sent.set(true);
            let line = Line {
                id: preview.id,
                cmd,
                frame,
                picture,
                ax_only: verdict.fast,
            };
            match hands.run(line).await {
                Ok(ran) => {
                    let would_ask = verdict.action == Action::Confirm;
                    return Ok(Sent {
                        id: preview.id,
                        ran,
                        before,
                        would_ask,
                        on: verdict.on(),
                    });
                }
                // The gate let the line through without a judgment because it
                // would go into one known field. The field refused keyboard
                // focus, and nothing was typed: judge it the normal way.
                Err(why) if verdict.fast && why.starts_with(AX_FOCUS_FAILED) => {
                    let landing = step.planned.landing().await;
                    let again = gate.assess(cmd, Some(frame), &self.context(), &landing, false).await;
                    verdict = gate.finalize(cmd, again).await;
                }
                Err(why) => return Err(Miss::Failed(why)),
            }
        }
    }

    /// Whether the line still fits the screen, right before it goes out, and
    /// the picture a `copy` takes. Nothing is awaited between the last checks
    /// here and the post.
    async fn last_look(&self, cmd: &Command, frame: &Rc<Frame>) -> Result<Option<Picture>, Miss> {
        let Parts { ring, hold, clock, .. } = &self.parts;
        let changed = sight::changed_under(cmd, frame, ring, clock.now()).await;
        let copied = match cmd.verb {
            Verb::Copy(area) => Some(sight::cut(area, frame).await),
            _ => None,
        };
        if self.halt.is_set() {
            Err(Miss::Stopped)
        } else if changed {
            Err(Miss::Outdated("stale_target".into()))
        } else if !matches!(cmd.verb, Verb::Release(_)) && hold.covers(frame) {
            Err(Miss::Outdated(hold.message()))
        } else if let Some(None) = copied {
            Err(Miss::Failed("bad_command: nothing to copy in that region".into()))
        } else {
            Ok(copied.flatten().map(|(_, picture)| picture))
        }
    }

    fn ran(
        &self,
        step: Step,
        Sent {
            id,
            ran,
            before,
            would_ask,
            on,
        }: Sent,
    ) -> Ran {
        let Step {
            cmd,
            planned,
            mut marks,
            ..
        } = step;
        marks.posted = Some(ran.posted.at);
        if cmd.acts() {
            self.reaction.ran(&cmd, ran.posted, before);
            self.recoveries.set(0);
            self.turned.borrow_mut().acted = true;
            self.unseen.add(id, marks);
        }
        self.follow_mouse(&cmd, &planned);
        self.ended_on(&cmd, on, if would_ask { How::WouldAsk } else { How::Ran });
        self.parts.hands.clocks(id, &marks);
        self.update_clocks();
        ran
    }

    fn follow_mouse(&self, cmd: &Command, planned: &Planned) {
        let mut down = self.mouse_down.borrow_mut();
        match cmd.verb {
            Verb::Hold(Hold::Mouse(button)) => down.extend(planned.presses_at.map(|at| (button, at))),
            Verb::Release(Some(Hold::Mouse(button))) => drop(down.remove(&button)),
            Verb::Release(None) => down.clear(),
            _ => {}
        }
    }

    fn missed(&self, cmd: &Command, miss: Miss) {
        self.forecast.borrow_mut().did_not_run(cmd);
        match miss {
            Miss::Stopped => self.ended(cmd, How::Skipped("skipped: interrupted".into())),
            Miss::Refused(Refusal { why, advice, ends_turn }) => {
                self.ended(cmd, How::Skipped(why));
                advice.into_iter().for_each(|a| self.story.tell(a));
                self.turned.borrow_mut().refused |= ends_turn;
            }
            Miss::Denied(why) => {
                self.ended(cmd, How::Denied(why));
                self.give_up();
            }
            Miss::Outdated(why) => {
                self.failed(cmd, &why);
                self.end_turn();
            }
            Miss::Failed(why) => {
                if cmd.acts() {
                    // It may have reached the app: give the screen time to react.
                    self.reaction.sent(Posted {
                        at: self.parts.clock.now(),
                        client_at: None,
                    });
                }
                self.failed(cmd, &why);
                self.recover(cmd, &why);
            }
        }
    }

    fn failed(&self, cmd: &Command, why: &str) {
        self.ended(cmd, How::Failed(why.into()));
        self.story.tell(format!("{} failed: {why}", cmd.written));
    }

    fn ended(&self, cmd: &Command, how: How) {
        self.ended_on(cmd, None, how);
    }

    fn ended_on(&self, cmd: &Command, on: Option<String>, how: How) {
        self.parts.journal.note(
            "line",
            json!({"line": cmd.to_string(), "on": on, "how": how.to_string()}),
        );
        self.story.ended(cmd, on, how);
    }

    /// After a line failed: go on, let the model try another way, or stop.
    fn recover(&self, cmd: &Command, why: &str) {
        if cmd.draws() || matches!(cmd.verb, Verb::Inspect(_)) {
            return; // nothing was acted on
        }
        match refusal::way_around(why, self.parts.settings.mode) {
            Some(hint) if self.recoveries.get() < MAX_RECOVERIES => {
                self.recoveries.set(self.recoveries.get() + 1);
                self.story.tell(format!("{} did not run: {hint}", cmd.written));
                self.end_turn();
            }
            _ => self.give_up(),
        }
    }

    /// The rest of the turn was written for another screen.
    fn end_turn(&self) {
        self.turned.borrow_mut().refused = true;
        self.halt.end_turn();
    }

    fn give_up(&self) {
        self.stop("command failed or denied");
    }

    /// What a line that ran means for the run.
    async fn took_effect(&self, cmd: &Command, ran: Ran, frame: &Rc<Frame>) {
        let tasks = &self.parts.tasks;
        match &cmd.verb {
            Verb::Say(words) => self.story.say(words),
            Verb::Draw(drawing) if drawing.shape == Shape::Answer => self.story.say(&drawing.words),
            Verb::Done(words) => {
                let summary = if words.is_empty() { "done" } else { words };
                self.turned.borrow_mut().done = Some(summary.into());
            }
            Verb::Note(words) => tasks.note(tasks.active().map(|task| task.id), words),
            Verb::Task(change) => self.story.tell(self.change_tasks(change)),
            // A link names a page, not the browser or mail app that shows it.
            Verb::Open(what) => {
                let app = (!links::is_link(what)).then(|| ran.opened.unwrap_or_else(|| what.clone()));
                self.opened.replace(app);
            }
            Verb::Inspect(area) => {
                self.turned.borrow_mut().inspected = true;
                match sight::zoom(*area, frame).await {
                    Some(zoom) => self.zooms.borrow_mut().push(zoom),
                    None => self.story.tell("inspect failed: region outside the screenshot"),
                }
            }
            _ => {}
        }
    }

    fn change_tasks(&self, change: &Task) -> String {
        let tasks = &self.parts.tasks;
        let (id, known, now) = match change {
            Task::Add(title) => {
                let task = tasks.add(title, false);
                return format!("task #{} added ({})", task.id, task.status.as_str());
            }
            Task::Activate(id) => (id, tasks.activate(*id), "activated"),
            Task::Done(id) => (id, tasks.finish(*id), "done"),
        };
        format!("task #{id} {}", if known { now } else { "not found" })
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

    /// `point X Y` on a known element points at the element: the client then
    /// flies to its exact place and not to the model's guess.
    fn on_element(&self, cmd: &Command) -> Option<Command> {
        let Verb::Point(Place::At(at), label) = &cmd.verb else {
            return None;
        };
        let target = self.table()?.elements.at(*at)?;
        Some(Command {
            verb: Verb::Point(Place::On(target), label.clone()),
            written: cmd.written.clone(),
        })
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

    /// Never leave a mouse button down. Letting go where the pointer is now
    /// would press what is under it, so it goes back to where it went down
    /// first. Both lines undo a press the gate allowed, and run after a stop.
    pub(crate) async fn let_go(&self) {
        let Some(frame) = self.parts.ring.newest() else {
            return;
        };
        for (button, at) in self.mouse_down.take() {
            self.forecast.borrow_mut().pointer_moved(at);
            for verb in [Verb::Move(at), Verb::Release(Some(Hold::Mouse(button)))] {
                // The client runs lines in order: when the move takes too
                // long, the button still goes up after it.
                if timeout(LET_GO, self.undo(&Command::new(verb), &frame)).await == Ok(false) {
                    return;
                }
            }
        }
    }

    async fn undo(&self, cmd: &Command, frame: &Rc<Frame>) -> bool {
        let Parts { gate, hands, .. } = &self.parts;
        let id = hands.begin(cmd, frame);
        let verdict = gate
            .finalize(cmd, Verdict::allow("let go where the button went down"))
            .await;
        if verdict.action == Action::Deny {
            return false;
        }
        let line = Line {
            id,
            cmd,
            frame,
            picture: None,
            ax_only: false,
        };
        let ran = hands.run(line).await;
        let worked = ran.is_ok();
        self.ended(cmd, ran.map_or_else(How::Failed, |_| How::Ran));
        worked
    }
}

/// Where the client shows that a line will act. Taken back if it never does,
/// also when the run is stopped in the middle of the check.
struct Preview<'a> {
    hands: &'a dyn Hands,
    id: LineId,
    sent: Cell<bool>,
}

impl Drop for Preview<'_> {
    fn drop(&mut self) {
        if !self.sent.get() {
            self.hands.withdraw(self.id);
        }
    }
}

#[cfg(test)]
mod tests;
