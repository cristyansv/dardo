//! The model's side of the conversation. It is told what was said and shown
//! the screen, and what it asks for is done while it is still writing.

use std::cell::{Cell, RefCell};
use std::convert::Infallible;
use std::future::pending;
use std::mem::{replace, take};
use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::job::unless;
use freefall_kernel::model::Cause;
use freefall_kernel::online::{OFFLINE, Online};
use freefall_kernel::{Conversation, Frame, ModelError, StreamTiming};
use freefall_planner::{AGAIN, Circles, Round, answer_card};
use freefall_text::text::prefix;
use freefall_text::tongue::Tongue;
use futures_util::StreamExt;
use futures_util::future::try_join;
use futures_util::stream::{LocalBoxStream, iter};
use tokio::sync::SetOnce;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::sleep;

use crate::command::{Command, Doer, Outcome};
use crate::desk::{News, Note, Order, Ordered};
use crate::eyes::{Act, Eyes};
use crate::failure::Failure;
use crate::history::History;
use crate::plan::still_on_it;
use crate::reply::{Line, Lines};
use crate::sight::Sight;
use crate::tools::{AFTER_A_FAILURE, Tools};

/// Commands of one reply. A long form needs fewer.
const MAX_COMMANDS: usize = 40;
/// What the model is told of one, in characters: the names of forty tabs fit.
const MAX_TOLD: usize = 3200;
/// Of a command that began and of which nothing more was heard.
const BROKEN_OFF: &str = "broken off: it may be done, or a part of it";
/// What the model is told when the user said something else than yes or no to a
/// line that waited for them.
pub const HELD_BACK: &str = "[Freefall note] Your last command was waiting for their yes, and they said that instead. \
                             If they ask something, only answer it, in words and without a command: they say when to \
                             go on. If they change the request, follow them. If it was not for you, carry on.";
/// What it is told with the screen, before the words are there.
const BEGINS: &str = "[Freefall note] The user begins to talk.";
const WAIT: &str = "What they say comes next. Reply with exactly: .";
/// What it is told when it wrote to the user as if a command had gone well.
const NOT_SHOWN: &str = "[Freefall note] What you wrote to the user after that was not shown to them.";
/// The same, when what it had sent was not read.
const NOT_TOLD: &str = "What you wrote to them was not shown.";
/// What it is told of what it reads late.
pub const WAITED: &str = "[Freefall note] You could not be reached until now, so that waited. Do what is still to be \
                          done of all they asked for; if they changed their mind, follow what they said last. The \
                          screen may be another one by now.";
/// So long nobody wonders whether they were heard.
const PATIENCE: Duration = Duration::from_secs(6);
/// What they are told then.
pub const SLOW: [&str; 2] = ["I heard you. Claude is slow.", "Te he oído. Claude está tardando."];
/// What it is told of a reply that ended where the connection did.
const CUT_OFF: &str = "[Freefall note] The connection was lost, and your reply broke off there. What you wrote to the \
                       user in it was not shown to them.";
/// Why, when it says that it is done.
const DID_NOTHING: &str = "Nothing on the screen changed after your last command: it may have done nothing.";
/// Why, when parts of its list are left. What they are comes before that.
const UNDONE: &str = "Cross off what is done, go on with what is not, and ask the user where you need a word of \
                      theirs. If nobody wants the rest, say so and end once more.";
/// What the user is told.
const STUCK: &str = "I did the same three times and got nowhere, so I stopped.";

pub struct Mind {
    pub model: Box<dyn Conversation>,
    pub history: History,
    /// Its last words were a question, so what the user says next is for it.
    pub asks: bool,
    /// It does nothing now, for the user to look.
    pub gives_time: Rc<Cell<bool>>,
    pub tools: Tools,
    eyes: Eyes,
    /// Whether the model can be reached.
    online: Online,
    /// Replies to one request.
    most_steps: usize,
    /// The reply under way.
    reply: RefCell<Reply>,
    /// An order that needs no model is under way.
    ordered: bool,
    /// Something was done for the request before the reply under way, or they
    /// heard that it waits.
    has_begun: bool,
    /// The reply under way has not begun for so long that they were told.
    is_late: Cell<bool>,
    /// What they are told in.
    pub tongue: Tongue,
    sight: Sight,
}

/// How the answer to a request ended.
#[derive(Debug)]
pub enum Answer {
    /// With these last words, which the user has seen. There may be none.
    Given(String),
    /// With a question for the user, which they have seen.
    Asked(String),
    /// The model could not do it. The user has seen that, and what it tried.
    GaveUp(Failure),
    /// After so many replies, which are all that it may write.
    Unfinished(usize),
    /// It did the same for the third time, and got nowhere.
    Stuck,
    Failed(ModelError),
}

impl Answer {
    /// For the user, who has not seen yet that it did not end well.
    pub fn problem(&self) -> Option<Failure> {
        match self {
            Answer::Given(_) | Answer::Asked(_) | Answer::GaveUp(_) => None,
            Answer::Unfinished(steps) => Some(Failure::because(&format!("Stopped after {steps} steps."))),
            Answer::Stuck => Some(Failure::because(STUCK)),
            Answer::Failed(problem) => Some(Failure::because(&problem.to_string())),
        }
    }
}

#[derive(Debug, Default)]
struct Reply {
    written: String,
    /// Each command, and what came of it, if anything did yet.
    commands: Vec<(String, Option<Outcome>)>,
    /// One of them acts.
    acts: bool,
    /// For the user, each with how many commands stand before it.
    words: Vec<(usize, String)>,
    /// Nothing is for the user: what was said was not for the model.
    silent: bool,
    /// The commands finish the request, and then it says this.
    done: Option<String>,
    /// It goes on with the request no longer.
    failed: Option<Failure>,
    /// The connection was lost before its end.
    is_cut_off: bool,
}

/// Why a reply was not read to its end.
enum Halt {
    /// It needs the screen as it is now, after what it did last. The commands
    /// that are left did not run, because of this.
    Look(&'static str, Option<Act>),
    Failed(ModelError),
}

/// What one reply may do.
struct Limits<'a> {
    /// The screenshot it is written with.
    shown: Option<&'a Rc<Frame>>,
    /// The model has one already that shows the same.
    is_known: bool,
    /// It was sent none, and may ask for one.
    may_look: bool,
    /// What it points at may have changed since the screenshot.
    recheck: bool,
    /// Set once the user has finished talking. Nothing runs or shows before.
    sure: &'a SetOnce<()>,
}

impl Mind {
    pub fn new(model: Box<dyn Conversation>, tools: Tools, eyes: Eyes, online: Online, most_steps: usize) -> Mind {
        Mind {
            model,
            history: History::default(),
            asks: false,
            gives_time: Rc::default(),
            tools,
            eyes,
            online,
            most_steps,
            reply: RefCell::default(),
            ordered: false,
            has_begun: false,
            is_late: Cell::default(),
            tongue: Tongue::default(),
            sight: Sight::default(),
        }
    }

    /// Have the model ready for the next words, for as long as there are none.
    /// `talks`: the user does, and they are on their way.
    pub async fn rest(&mut self, talks: bool) -> Infallible {
        // Whoever asks it next gets the problem.
        if let Ok(remembers_nothing) = self.model.ready().await
            && talks
            && self.online.is()
            && self.sight.is_worth_a_look(&self.eyes).await
        {
            self.look_ahead(remembers_nothing).await;
        }
        pending().await
    }

    /// Show the model the screen before it has the words.
    async fn look_ahead(&mut self, remembers_nothing: bool) {
        let Some(frame) = self.eyes.look() else {
            return;
        };
        if !remembers_nothing && self.sight.has(&self.eyes, &frame).await {
            return;
        }
        let news = self.history.next_message(remembers_nothing);
        let message = format!("{news}\n\n{BEGINS} {} {WAIT}", attached(&frame));
        // It stays in the conversation also when nobody waits for the answer.
        self.sight.gets(Some(&frame));
        let timing = StreamTiming::start();
        let pictures = std::slice::from_ref(&frame);
        let mut answer = self.model.ask(message.trim_start(), pictures, &timing);
        while let Some(piece) = answer.next().await {
            if piece.is_err() {
                self.sight.gets(None);
            }
        }
    }

    /// Do what the user wants: an `order` as it is, and anything else with the
    /// model. The answer is for the user, when it did not go well.
    pub async fn carry_out(
        &mut self,
        order: Option<Order>,
        request: Option<&str>,
        look: bool,
        sure: &SetOnce<()>,
    ) -> Option<News> {
        self.sight.hears(&self.eyes, look && order.is_none());
        self.has_begun = self.history.waits;
        if let Some(order) = order {
            sure.wait().await;
            self.tools.make_room().await;
            self.ordered = true;
            let came = order.run.await;
            self.ordered = false;
            self.tools.note(Note::Ordered(&came));
            let (note, told) = match came {
                Ordered::Done(line) => (format!("That is done: {line}."), None),
                Ordered::Waits { why, told } => (format!("{why} They have read that."), Some(told.into())),
                Ordered::Failed(why) => (format!("That did not work: {why}"), Some(why)),
                Ordered::Nothing => return None,
                Ordered::Unknown { tried, .. } => {
                    if let Some(tried) = tried {
                        self.history.tell(format!("[Freefall note] That did not work: {tried}"));
                    }
                    return self.answer(request, look, sure).await.problem().map(News::Failed);
                }
            };
            self.has_begun = true;
            self.history.tell(format!("[Freefall note] {note}"));
            if !self.history.waits {
                return told.map(News::Says);
            }
            told.iter().for_each(|told| self.tools.say(told));
        }
        self.answer(request, look, sure).await.problem().map(News::Failed)
    }

    /// Answer what the history has for the model, until there is nothing left
    /// to do. `request`: what the user asks for, when that goes on from nothing.
    /// `look`: with the screen from the start.
    pub async fn answer(&mut self, request: Option<&str>, look: bool, sure: &SetOnce<()>) -> Answer {
        self.tools.begin();
        let first = match request {
            Some(request) => self.tools.first_step(request).await,
            None => None,
        };
        // The model does the rest on what that opens.
        let look = look || first.is_some();
        let answer = match self.steps(first, look, sure).await {
            Ok(answer) => answer,
            Err(problem) => {
                sure.wait().await;
                Answer::Failed(problem)
            }
        };
        self.asks = matches!(answer, Answer::Asked(_));
        self.tools.note(Note::Answered(&answer));
        answer
    }

    async fn steps(
        &mut self,
        mut first: Option<String>,
        mut look: bool,
        sure: &SetOnce<()>,
    ) -> Result<Answer, ModelError> {
        let (mut acted, mut recheck, mut owed) = (None, true, usize::MAX);
        let mut circles = Circles::default();
        for step in 0..self.most_steps {
            if let Some(act) = acted.take() {
                self.tools.note(Note::Looked(self.eyes.settled(act).await));
                look = true;
            }
            self.wait_for_internet(step == 0, sure).await;
            let frame = self.eyes.look();
            let is_known = match &frame {
                Some(frame) if step == 0 => self.sight.has(&self.eyes, frame).await,
                _ => false,
            };
            let frame = frame.filter(|_| look || is_known);
            let limits = Limits {
                shown: frame.as_ref(),
                is_known,
                may_look: !look || is_known,
                recheck,
                sure,
            };
            match self.step(first.take(), limits).await {
                Ok(last_act) => acted = last_act,
                Err(Halt::Look(why, last_act)) => {
                    self.close(why);
                    (acted, look, recheck) = (last_act, true, false);
                    continue;
                }
                Err(Halt::Failed(problem)) => {
                    self.close("not run: the reply broke off");
                    return Err(problem);
                }
            }
            if self.reply.get_mut().is_cut_off {
                self.close("");
                self.history.tell(CUT_OFF);
                (look, recheck) = (true, true);
                continue;
            }
            sure.wait().await;
            let left = self.leaves();
            let not_yet = match self.not_yet(acted).await {
                Some(why) => Some(why.into()),
                // It hears of them again when some of them are done since.
                None if (1..owed).contains(&left.len()) => {
                    owed = left.len();
                    Some(format!("{} {UNDONE}", still_on_it(&left)))
                }
                None => None,
            };
            let mut reply = self.close("");
            if let Some(why) = not_yet {
                self.history.tell(format!("[Freefall note] {why} {NOT_TOLD}"));
                continue;
            }
            let words = reply.says();
            if reply.finishes() {
                if let Some(failure) = reply.failed.take() {
                    self.tools.give_up(&failure);
                    return Ok(Answer::GaveUp(failure));
                }
                if reply.silent {
                    return Ok(Answer::Given(String::new()));
                }
                let is_question = asks(&words);
                if !left.is_empty() && !is_question {
                    self.tools.end_plan();
                }
                self.show(&words).await;
                return Ok(match is_question {
                    true => Answer::Asked(words),
                    false => Answer::Given(words),
                });
            }
            if !words.is_empty() {
                self.tools.say(&words);
            }
            if let Some(did) = reply.did() {
                match circles.turn(did, frame).await {
                    Round::New => {}
                    Round::Again => self.history.tell(format!("[Freefall note] {AGAIN}")),
                    Round::Stuck => return Ok(Answer::Stuck),
                }
            }
            (look, recheck) = (true, true);
        }
        Ok(Answer::Unfinished(self.most_steps))
    }

    /// What they asked for stays, and they can say more, or something else.
    /// `is_new`: nothing was done for it yet, so they hear that it waits.
    async fn wait_for_internet(&mut self, is_new: bool, sure: &SetOnce<()>) {
        let is_gone = async {
            // They may go on, and nothing shows before they have finished.
            sure.wait().await;
            self.online.goes().await;
        };
        if unless(self.online.comes(), is_gone).await.is_err() {
            return;
        }
        self.has_begun = true;
        if !replace(&mut self.history.waits, true) && is_new {
            self.tools.say(self.tongue.pick(OFFLINE));
        }
        // A noise breaks nothing off.
        self.gives_time.set(true);
        // It stops at what nobody reads any more.
        let _ = self.model.ready().await;
        self.online.comes().await;
        self.gives_time.set(false);
    }

    /// Why the user must not hear yet that something is done or was sent. Only
    /// words wait for that: the commands of the reply have run.
    async fn not_yet(&self, acted: Option<Act>) -> Option<&'static str> {
        let (speaks, is_done) = {
            let reply = self.reply.borrow();
            (reply.speaks(), reply.done.is_some())
        };
        if speaks && let Some(why) = self.tools.unread().await {
            return Some(why);
        }
        match acted {
            Some(act) if is_done && self.eyes.did_nothing(act).await => Some(DID_NOTHING),
            _ => None,
        }
    }

    /// The parts of its list that nobody has done, when the reply ends the work
    /// for them. A question leaves them open, and so does an answer that has
    /// nothing to do with them.
    fn leaves(&self) -> Vec<String> {
        let reply = self.reply.borrow();
        let ends = reply.finishes() && reply.speaks() && reply.failed.is_none();
        let waits = reply.done.is_none() && asks(&reply.says());
        let has_begun = |(_, outcome): &(String, Option<Outcome>)| outcome.is_some();
        let is_at_work = self.has_begun || self.tools.is_planned() || reply.commands.iter().any(has_begun);
        match ends && !waits && is_at_work {
            true => self.tools.left(),
            false => vec![],
        }
    }

    /// One reply, and its commands. The answer is the last one on the screen.
    /// `first`: a command that runs meanwhile, before those of the reply.
    async fn step(&mut self, first: Option<String>, limits: Limits<'_>) -> Result<Option<Act>, Halt> {
        self.tools.looks_at(limits.shown);
        let (commands, queue) = unbounded_channel();
        let given = first.map(|line| {
            let _ = commands.send(Ok(Command::Act(line.clone())));
            self.reply.borrow_mut().commands.push((line.clone(), None));
            already(&line, limits.shown.is_some())
        });
        let (has_begun, is_late, gives_time) = (Cell::new(false), &self.is_late, &self.gives_time);
        // With its first letter, or never.
        let answers = || {
            if is_late.take() {
                gives_time.set(false);
            }
        };
        let (model, history, eyes, reply) = (&mut self.model, &mut self.history, &self.eyes, &self.reply);
        let sight = &mut self.sight;
        let tools = &self.tools;
        let reading = async {
            let remembers_nothing = model.ready().await.map_err(Halt::Failed)?;
            let waited = history.waits.then(|| WAITED.into());
            let news = history.next_message(remembers_nothing);
            let is_known = limits.is_known && !remembers_nothing;
            let picture = limits.shown.filter(|_| !is_known);
            if picture.is_some() || remembers_nothing {
                sight.gets(picture);
            }
            let screen = about_the_screen(eyes, &limits, is_known);
            let about = [Some(news), waited, Some(screen), given];
            let message = about.into_iter().flatten().collect::<Vec<_>>().join("\n\n");
            let timing = StreamTiming::start();
            tools.note(Note::Asks(limits.shown));
            let stream = model.ask(
                message.trim_start(),
                picture.map(std::slice::from_ref).unwrap_or(&[]),
                &timing,
            );
            let writes = |_: &_| {
                has_begun.set(true);
                answers();
                tools.note(Note::Writes);
            };
            read(stream.inspect(writes).boxed_local(), &limits, reply, commands).await
        };
        // What was written by the time the connection is lost runs to its end.
        let is_cut_off = |problem: &ModelError| {
            let has_begun = !reply.borrow().written.is_empty();
            !self.online.is() || has_begun && problem.cause == Cause::Network
        };
        let waiting = async {
            limits.sure.wait().await;
            sleep(PATIENCE).await;
            if !has_begun.get() {
                tools.say(self.tongue.pick(SLOW));
                // They can say more, and a noise breaks nothing off.
                is_late.set(true);
                gives_time.set(true);
            }
            pending::<Infallible>().await
        };
        let reading = async {
            let read = match unless(self.online.goes(), unless(waiting, reading)).await {
                Ok(Ok(Err(Halt::Failed(problem)))) if is_cut_off(&problem) => None,
                Ok(Ok(read)) => Some(read),
                Err(()) => None,
            };
            answers();
            reply.borrow_mut().is_cut_off = read.is_none();
            read.unwrap_or(Ok(()))
        };
        let doer = Doer::new(tools, eyes, &self.gives_time);
        let running = run(queue, &limits, reply, eyes, doer);
        try_join(reading, running).await.map(|((), acted)| acted)
    }

    /// They asked for something, and the model cannot be told, or does not answer.
    pub fn waits(&self) -> bool {
        self.history.waits || self.is_late.get()
    }

    /// Everything was stopped: how a job ends is no news, no question waits for
    /// an answer, and nothing for the internet.
    pub fn let_go(&mut self) {
        self.tools.let_go();
        self.tools.end_plan();
        self.asks = false;
        self.history.waits = false;
    }

    /// Whether a line was under way when the work was dropped.
    pub fn was_acting(&self) -> bool {
        let reply = self.reply.borrow();
        let mut commands = reply.commands.iter();
        self.ordered || commands.any(|(line, outcome)| *outcome == Some(Outcome::new(line, false, BROKEN_OFF)))
    }

    /// Whether nothing came of the request so far: no line of it began.
    pub fn did_nothing(&self) -> bool {
        let reply = self.reply.borrow();
        let is_new = |(_, outcome): &(String, Option<Outcome>)| outcome.is_none();
        !(self.has_begun || self.is_late.get() || self.ordered) && reply.commands.iter().all(is_new)
    }

    /// Nothing came of what they said, and it was not all: it is as if the model
    /// had not been asked.
    pub fn take_back(&mut self) {
        self.reply.take();
        self.history.take_back();
    }

    /// The work was dropped where it was. `why`: for the model, of what had
    /// not begun. The last line had not either if it was waiting for a yes.
    pub fn break_off(&mut self, why: &str, was_waiting: bool) {
        if self.is_late.take() {
            self.history.is_late();
        }
        let commands = &mut self.reply.get_mut().commands;
        if let Some((_, last)) = commands
            .iter_mut()
            .rfind(|(_, outcome)| was_waiting && outcome.is_some())
        {
            *last = None;
        }
        self.close(why);
        if take(&mut self.ordered) {
            let what = if was_waiting { why } else { BROKEN_OFF };
            self.history.tell(format!("[Freefall note] That was {what}."));
        }
    }

    /// The reply is over: it and what came of it are history. `why`: what to
    /// say of the commands that did not begin.
    fn close(&mut self, why: &str) -> Reply {
        let mut reply = self.reply.take();
        self.has_begun |= reply.commands.iter().any(|(_, outcome)| outcome.is_some());
        if !reply.written.is_empty() {
            self.history.wrote(&reply.written);
        }
        let (mut came, mut held_back) = (String::new(), false);
        for (line, outcome) in &mut reply.commands {
            let outcome = outcome.get_or_insert_with(|| {
                self.tools.note(Note::Refused { line, why });
                Outcome::new(line, false, why)
            });
            if !outcome.told.is_empty() {
                came += "\n";
                came += prefix(&outcome.told, MAX_TOLD);
            }
            held_back |= outcome.held_back;
        }
        if !came.is_empty() {
            self.history.tell(format!("[what came of your commands]{came}"));
        }
        let (well, written) = (reply.went_well(), reply.words.len());
        reply.words.retain(|(after, _)| *after <= well);
        if reply.words.len() < written {
            self.history.tell(NOT_SHOWN);
        }
        if held_back {
            self.history.tell(HELD_BACK);
        }
        reply
    }

    /// The last words of an answer.
    async fn show(&self, words: &str) {
        if let Some(card) = answer_card(words) {
            let on_card = match self.tools.take_turn() {
                Ok(turn) => turn.act(&card.to_string()).await,
                Err(why) => Err(why),
            };
            // A client that does not draw shows what fits in the bubble.
            if on_card.is_ok_and(|card| card.ran()) {
                return;
            }
        }
        if !words.is_empty() {
            self.tools.say(words);
        }
    }
}

impl Reply {
    /// So many commands did, before one that did not.
    fn went_well(&self) -> usize {
        let went_well = |(_, outcome): &&(String, Option<Outcome>)| outcome.as_ref().is_some_and(|it| it.went_well);
        self.commands.iter().take_while(went_well).count()
    }

    /// All of its commands, when it does something with them.
    fn did(&self) -> Option<String> {
        let lines = self.commands.iter().map(|(line, _)| line.as_str());
        self.acts.then(|| lines.collect::<Vec<_>>().join("\n"))
    }

    /// The user hears something, or that it is done.
    fn speaks(&self) -> bool {
        !self.silent && (self.is_last() || !self.words.is_empty())
    }

    /// The model thinks that nothing is left to do for the request.
    fn is_last(&self) -> bool {
        self.done.is_some() || self.failed.is_some()
    }

    /// Nothing is left to do for the request.
    fn finishes(&self) -> bool {
        self.commands.is_empty() || self.is_last() && self.went_well() == self.commands.len()
    }

    /// To the user.
    fn says(&self) -> String {
        let done = self.done.iter().filter(|words| self.finishes() && !words.is_empty());
        let words = self.words.iter().map(|(_, words)| words).chain(done);
        words.map(String::as_str).collect::<Vec<_>>().join("\n")
    }
}

fn about_the_screen(eyes: &Eyes, limits: &Limits<'_>, is_known: bool) -> String {
    match limits.shown {
        Some(frame) if is_known => format!(
            "[The screen still looks as in the last screenshot, which counts as attached; it is {}x{} pixels.]",
            frame.width, frame.height
        ),
        Some(frame) => format!("[{}]", attached(frame)),
        None if limits.may_look => "[No screenshot is attached. Reply LOOK if you need to see the screen.]".into(),
        None => format!("[The screen cannot be shown now: {}.]", eyes.why_not()),
    }
}

fn attached(frame: &Frame) -> String {
    format!(
        "A screenshot of the screen as it is now is attached; it is {}x{} pixels.",
        frame.width, frame.height
    )
}

/// What the model is told of a command that does not wait for it.
fn already(line: &str, is_shown: bool) -> String {
    let look = match is_shown {
        true => {
            " The screenshot is from before it: if you need to see what it brings before you go on, reply with \
             exactly: LOOK"
        }
        false => "",
    };
    format!(
        "[Freefall note] The first line of your reply is written and runs already: {line}. Write what comes after it.{look}"
    )
}

/// Also of Chinese and Japanese, and of Arabic.
const QUESTION_MARKS: [char; 3] = ['?', '？', '؟'];

/// The words ask the user something. Before their end, a question in quotes is
/// somebody else's, and a "?" before a letter is a part of a link.
pub fn asks(words: &str) -> bool {
    let is_after_it = |c: char| !c.is_alphanumeric() && !QUESTION_MARKS.contains(&c);
    if words.trim_end_matches(is_after_it).ends_with(QUESTION_MARKS) {
        return true;
    }
    let mut is_quoted = false;
    let next = words.chars().skip(1).map(Some).chain([None]);
    words.chars().zip(next).any(|(c, next)| {
        is_quoted = match c {
            '"' => !is_quoted,
            '«' | '“' => true,
            '»' | '”' => false,
            _ => is_quoted,
        };
        QUESTION_MARKS.contains(&c) && !is_quoted && !next.is_some_and(char::is_alphanumeric)
    })
}

/// Read a reply to its end. Its commands go out as soon as each is written.
async fn read(
    pieces: LocalBoxStream<'_, Result<String, ModelError>>,
    limits: &Limits<'_>,
    reply: &RefCell<Reply>,
    commands: UnboundedSender<Result<Command, String>>,
) -> Result<(), Halt> {
    let mut lines = Lines::default();
    // The last line may have no end.
    let mut pieces = pieces.map(Some).chain(iter([None]));
    while let Some(piece) = pieces.next().await {
        let piece = piece.transpose().map_err(Halt::Failed)?;
        let mut reply = reply.borrow_mut();
        let whole = match &piece {
            Some(piece) => {
                reply.written.push_str(piece);
                lines.feed(piece)
            }
            None => lines.end().into_iter().collect(),
        };
        for line in whole {
            match line {
                Line::Do(line, command) => {
                    reply.commands.push((line, None));
                    reply.acts |= command.as_ref().is_ok_and(Command::acts);
                    let points = command.as_ref().is_ok_and(|command| !command.points().is_empty());
                    let blind = points && limits.shown.is_none();
                    let command = match command {
                        _ if blind && limits.may_look && reply.commands.len() == 1 => {
                            let why = "not run: you had no screenshot to point in. Here it is.";
                            return Err(Halt::Look(why, None));
                        }
                        _ if blind => Err("not run: you have no screenshot to point in".into()),
                        _ if reply.commands.len() > MAX_COMMANDS => {
                            Err(format!("not run: at most {MAX_COMMANDS} commands in one reply"))
                        }
                        command => command,
                    };
                    // Nobody takes it when the running of commands was halted.
                    let _ = commands.send(command);
                }
                Line::Look if limits.may_look && reply.commands.is_empty() => return Err(Halt::Look("", None)),
                Line::Look => {}
                Line::Silent => reply.silent = true,
                Line::Done(words) => reply.done = Some(words),
                Line::Failed(failure) => reply.failed = Some(failure),
                Line::Said(words) => {
                    let after = reply.commands.len();
                    reply.words.push((after, words));
                }
            }
        }
    }
    Ok(())
}

/// Run the commands one after another, once the user has finished talking.
async fn run(
    mut commands: UnboundedReceiver<Result<Command, String>>,
    limits: &Limits<'_>,
    reply: &RefCell<Reply>,
    eyes: &Eyes,
    mut doer: Doer<'_>,
) -> Result<Option<Act>, Halt> {
    let mut to_recheck = limits.shown.filter(|_| limits.recheck);
    let mut stuck = false;
    let mut n = 0;
    while let Some(command) = commands.recv().await {
        limits.sure.wait().await;
        if !stuck && command.as_ref().is_ok_and(Command::acts) {
            // Before the look: a job would go on changing the screen.
            doer.make_room().await;
        }
        let points = command.as_ref().map(Command::points).unwrap_or_default();
        if let Some(shown) = to_recheck.filter(|_| !points.is_empty()) {
            // What it opened covers what is in the screenshot.
            if doer.acted.is_some_and(|act| act.opened) {
                doer.looks().await;
            }
            if eyes.moved(shown, points).await {
                let why = "not run: the screen changed after that screenshot. Here it is now.";
                return Err(Halt::Look(why, doer.acted));
            }
            to_recheck = None;
        }
        let line = reply.borrow().commands[n].0.clone();
        reply.borrow_mut().commands[n].1 = Some(Outcome::new(&line, false, BROKEN_OFF));
        let outcome = match &command {
            Err(why) => doer.refused(&line, why),
            Ok(_) if stuck => doer.refused(&line, AFTER_A_FAILURE),
            Ok(command) => doer.run(&line, command).await,
        };
        stuck |= !outcome.went_well;
        reply.borrow_mut().commands[n].1 = Some(outcome);
        n += 1;
    }
    Ok(doer.acted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desk::News;
    use crate::plan::Plan;
    use crate::testing::{World, button, marked, view};
    use freefall_kernel::testing::{Reply as Script, ScriptedModel};
    use freefall_lines::{Area, Element, quote};
    use freefall_planner::{How, Posted};
    use freefall_protocol::brain::Unread;
    use futures_util::future::join;
    use std::future::pending;
    use std::time::Duration;
    use tokio::time::{Instant, sleep, timeout};

    const STEPS: usize = 3;
    const LOOK: &str = "[A screenshot of the screen as it is now is attached; it is 320x240 pixels.]";
    const NO_LOOK: &str = "[No screenshot is attached. Reply LOOK if you need to see the screen.]";
    const KNOWN: &str =
        "[The screen still looks as in the last screenshot, which counts as attached; it is 320x240 pixels.]";
    const OPEN: &str = "open \"Safari\"";

    fn mind(world: &World, model: &Rc<ScriptedModel>) -> Mind {
        let tools = world.tools(unbounded_channel().0);
        Mind::new(
            Box::new(model.clone()),
            tools,
            world.eyes(),
            world.online.clone(),
            STEPS,
        )
    }

    /// The user said `words`, and has finished.
    async fn answer(world: &World, model: &Rc<ScriptedModel>, words: &str, look: bool) -> Answer {
        let mut mind = mind(world, model);
        mind.history.tell(words);
        mind.answer(Some(words), look, &SetOnce::new_with(Some(()))).await
    }

    fn says(words: &str) -> News {
        News::Says(words.into())
    }

    #[tokio::test(start_paused = true)]
    async fn acts_and_closes_without_a_second_reply() {
        let world = World::new();
        let model = ScriptedModel::new(["click 100 50\npress enter\nDONE Done."]);
        let ended = answer(&world, &model, "press accept", true).await;
        assert!(matches!(ended, Answer::Given(words) if words == "Done."));
        assert_eq!(*world.desk.lines.borrow(), ["click 100 50", "press enter"]);
        assert_eq!(*world.desk.news.borrow(), [says("Done.")]);
        assert_eq!((model.turns(), model.sent.borrow()[0].images), (1, 1));
        assert_eq!(model.prompt(0), format!("press accept\n\n{LOOK}"));
    }

    #[tokio::test(start_paused = true)]
    async fn tells_what_a_record_of_it_needs() {
        let world = World::new();
        let model = ScriptedModel::new(["press tab\nclick @t9\npress enter", "wait 5\nDONE"]);
        answer(&world, &model, "the next one", true).await;
        let expected = [
            "asks with a picture",
            "Writes",
            "Refused { line: \"click @t9\", why: \"unknown ref t9\" }",
            "Refused { line: \"press enter\", why: \"not run: the one before it did not finish\" }",
            "Looked(Look { first: None, last: None, look: 1000, then: None })",
            "asks with a picture",
            "Writes",
            "Did(\"wait 5\")",
            "Answered(Given(\"\"))",
        ];
        assert_eq!(world.desk.notes.take(), expected);

        let model = ScriptedModel::new(["click 5 5\nDONE", "DONE"]);
        answer(&world, &model, "go ahead", false).await;
        assert_eq!(world.desk.notes.borrow()[0], "asks without a picture");
        let why = "not run: you had no screenshot to point in. Here it is.";
        assert_eq!(
            world.desk.notes.borrow()[2],
            format!("Refused {{ line: \"click 5 5\", why: {why:?} }}")
        );
    }

    #[tokio::test(start_paused = true)]
    async fn looks_at_the_result_when_more_depends_on_it() {
        let world = World::new();
        let model = ScriptedModel::new(["click 100 50", "It is open now."]);
        let start = Instant::now();
        answer(&world, &model, "open the mail", true).await;
        assert_eq!(*world.desk.news.borrow(), [says("It is open now.")]);
        assert_eq!(
            model.prompt(1),
            format!("[what came of your commands]\nclick 100 50 (ok)\n\n{LOOK}")
        );
        assert_eq!(start.elapsed().as_millis(), 1000, "the screen had its time to react");
    }

    #[tokio::test(start_paused = true)]
    async fn it_gets_all_the_names_to_choose_a_tab_from() {
        let world = World::new();
        let names = vec![format!("\"{}\"", "n".repeat(60)); 40].join(", ");
        let why = format!("no_tab: Google Chrome: {names}");
        world.desk.ends.borrow_mut().push_back(Ok(How::Failed(why.clone())));
        let model = ScriptedModel::new(["tab \"Ana\"", "There is none."]);
        answer(&world, &model, "go to the Ana tab", true).await;
        let told = format!("[what came of your commands]\ntab \"Ana\" (error: {why})\n");
        assert!(model.prompt(1).starts_with(&told), "{}", model.prompt(1));
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_command_gets_another_reply_even_after_done() {
        let world = World::new();
        world.desk.ends.borrow_mut().push_back(Ok(How::Denied("no".into())));
        let model = ScriptedModel::new(["click 1 1\npress enter\nMm.\nDONE Hecho.", "I could not."]);
        answer(&world, &model, "delete everything", true).await;
        assert_eq!(
            *world.desk.lines.borrow(),
            ["click 1 1"],
            "what was to follow does not run"
        );
        assert_eq!(*world.desk.news.borrow(), [says("I could not.")]);
        let told = model.prompt(1);
        assert!(
            told.contains("\nclick 1 1 (denied: no)\npress enter (not run: the one before it did not finish)\n"),
            "{told}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn never_says_that_it_is_done_when_it_is_not() {
        let world = World::new();
        let ends = [Ok(How::Ran), Ok(How::Failed("it is still there".into()))];
        world.desk.ends.borrow_mut().extend(ends);
        let model = ScriptedModel::new([
            "type \"Hola\"\nEscrito.",
            "Un momento.\npress enter\nEnviado a Ana.",
            "click 1 1\nDONE Enviado a Ana.",
        ]);
        answer(&world, &model, "tell Ana hello", true).await;
        let shown = ["Escrito.", "Un momento.", "Enviado a Ana."].map(says);
        assert_eq!(*world.desk.news.borrow(), shown);
        assert!(!model.prompt(1).contains(NOT_SHOWN));
        let told = model.prompt(2);
        let came = "\npress enter (error: it is still there)";
        assert!(told.contains(&format!("{came}\n\n{NOT_SHOWN}\n\n")), "{told}");
    }

    /// The program in the terminal is busy. Whatever comes next runs, and only
    /// the words wait.
    #[tokio::test(start_paused = true)]
    async fn never_says_that_it_was_sent_while_it_waits_to_be_read() {
        for (first, second, lines) in [
            ("press enter\nEnviado.", "", 1),
            ("press enter\nclick 1 1\nDONE Enviado.", "", 2),
            ("press enter\nDONE", "", 1),
            (
                "press enter\nfailed \"Enviado, pero sin la foto.\" \"Adjuntarla\"",
                "",
                1,
            ),
            // It looks first, and says it then.
            ("press enter", "Enviado.", 1),
        ] {
            let world = World::new();
            world.desk.unread.set(Some(Unread::Queued));
            let replies = [first, second, "Está en la cola."].into_iter();
            let model = ScriptedModel::new(replies.filter(|reply| !reply.is_empty()));
            answer(&world, &model, "tell it to stop", true).await;
            assert_eq!(*world.desk.news.borrow(), [says("Está en la cola.")], "{first}");
            assert_eq!(world.desk.lines.borrow().len(), lines, "{first}");
            let told = model.prompt(model.turns() - 1);
            assert!(told.contains("[Freefall note] Claude Code is busy: "), "{told}");
            assert!(told.contains(NOT_TOLD), "{told}");
        }
        // Whoever only acts, or says nothing, asks nobody.
        let world = World::new();
        world.desk.unread.set(Some(Unread::Queued));
        let model = ScriptedModel::new(["press enter", "SILENT"]);
        answer(&world, &model, "tell it to stop", true).await;
        assert!(world.desk.unread.get().is_some());
    }

    #[tokio::test(start_paused = true)]
    async fn crosses_off_what_is_done_as_it_is_done() {
        let world = World::new();
        world.desk.takes.set(Duration::from_secs(1));
        let model = ScriptedModel::new([
            "open \"Mail\"\nplan \"Find it\" \"Copy it\" \"Send it\"\nclick 1 1\ntick",
            "press COMMAND+c\ntick\nclick 2 2\ntick\nDONE Sent.",
        ]);
        let mut mind = mind(&world, &model);
        mind.history.tell("send it to Ana");
        let sure = SetOnce::new_with(Some(()));
        // What came, and how many lines had begun: the next one does as soon as a part is crossed off.
        let seen = RefCell::new(vec![]);
        let look = || {
            let ran = world.desk.lines.borrow().len();
            let news = world.desk.news.take().into_iter();
            seen.borrow_mut().extend(news.map(|news| (ran, news)));
        };
        let watch = async {
            loop {
                look();
                sleep(Duration::from_millis(100)).await;
            }
        };
        tokio::select! {
            _ = mind.answer(None, true, &sure) => {}
            () = watch => {}
        }
        look();
        let plan = |done| {
            let steps = ["Find it", "Copy it", "Send it"].map(Into::into).into();
            News::Plan(Plan { steps, done })
        };
        assert_eq!(
            *seen.borrow(),
            [
                (2, plan(0)),
                (2, plan(1)),
                (4, plan(2)),
                (4, plan(3)),
                (4, says("Sent."))
            ],
            "each part when it is done"
        );
        let told = model.prompt(1);
        assert!(
            told.contains("[what came of your commands]\nopen \"Mail\" (ok)\nclick 1 1 (ok)\n\n"),
            "{told}"
        );
    }

    fn list(steps: &[&str], done: usize) -> News {
        let steps = steps.iter().map(|&step| step.into()).collect();
        News::Plan(Plan { steps, done })
    }

    #[tokio::test(start_paused = true)]
    async fn is_not_done_before_all_of_the_list_is() {
        let world = World::new();
        let model = ScriptedModel::new([
            "plan \"Pay it\" \"Raise the limit\"\nclick 1 1\nDONE Raised.",
            "tick\nclick 2 2\ntick\nDONE Both.",
        ]);
        answer(&world, &model, "pay it and raise the limit", true).await;
        let parts = ["Pay it", "Raise the limit"];
        let seen = [list(&parts, 0), list(&parts, 1), list(&parts, 2), says("Both.")];
        assert_eq!(world.desk.news.take(), seen, "the first words were not true");
        let told = model.prompt(1);
        let still = "[Freefall note] Still on the list: \"Pay it\", \"Raise the limit\". ";
        assert!(told.contains(still) && told.contains(NOT_TOLD), "{told}");
    }

    /// It cannot be done, or they do not want it any more.
    #[tokio::test(start_paused = true)]
    async fn is_asked_once_for_what_it_leaves_on_the_list() {
        for says_so in ["DONE Only that.", "Only that."] {
            let world = World::new();
            let begins = "plan \"Pay it\" \"Raise the limit\"\nclick 1 1\ntick";
            let model = ScriptedModel::new([begins, says_so, says_so, "click 2 2\nDONE Open."]);
            let mut mind = mind(&world, &model);
            mind.history.tell("pay it and raise the limit");
            let sure = SetOnce::new_with(Some(()));
            mind.carry_out(None, None, true, &sure).await;
            assert_eq!(model.turns(), 3, "{says_so}");
            let news = world.desk.news.take();
            assert_eq!(news[news.len() - 2..], [list(&[], 0), says("Only that.")], "{says_so}");
            mind.history.tell("open Notes");
            mind.carry_out(None, None, true, &sure).await;
            assert_eq!(model.turns(), 4, "nothing is left of it");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn is_asked_again_when_it_went_on_and_left_more() {
        let world = World::new();
        let model = ScriptedModel::new([
            "plan \"One\" \"Two\" \"Three\"\nclick 1 1\ntick\nDONE",
            "click 2 2\ntick\nDONE",
            "click 3 3\ntick\nDONE All.",
        ]);
        answer(&world, &model, "all three", true).await;
        assert_eq!(world.desk.lines.borrow().len(), 3);
        assert!(model.prompt(1).contains("Still on the list: \"Two\", \"Three\"."));
        assert!(model.prompt(2).contains("Still on the list: \"Three\"."));
        assert_eq!(world.desk.news.borrow().last(), Some(&says("All.")));
    }

    #[tokio::test(start_paused = true)]
    async fn the_list_waits_for_what_they_have_to_say() {
        let world = World::new();
        let model = ScriptedModel::new([
            "plan \"Open the cards\" \"Pay it\"\nclick 1 1\ntick",
            "With which one?",
            "DONE It is five.",
            "click 2 2\ntick\nDONE Paid.",
        ]);
        let mut mind = mind(&world, &model);
        let sure = SetOnce::new_with(Some(()));
        let parts = ["Open the cards", "Pay it"];
        for (said, seen) in [
            (
                "pay it, and show me the cards first",
                vec![list(&parts, 0), list(&parts, 1), says("With which one?")],
            ),
            ("what time is it?", vec![says("It is five.")]),
            ("the blue one", vec![list(&parts, 2), says("Paid.")]),
        ] {
            mind.history.tell(said);
            mind.carry_out(None, None, true, &sure).await;
            assert_eq!(world.desk.news.take(), seen, "{said}");
        }
        assert_eq!(model.turns(), 4, "nobody asks it for what waits for them");
    }

    /// The parts that it wrote down for one thing they asked for before are
    /// also in the way of being done with another.
    #[tokio::test(start_paused = true)]
    async fn what_they_ask_for_in_between_is_not_all() {
        for asks in [
            "Raised. With which one do I pay?",
            "DONE Raised. With which one do I pay? I see two.",
        ] {
            let world = World::new();
            let model = ScriptedModel::new([
                "plan \"Open the cards\" \"Pay it\"\nclick 1 1\ntick",
                "With which one?",
                "click 3 3\nDONE Raised.",
                asks,
            ]);
            let mut mind = mind(&world, &model);
            let sure = SetOnce::new_with(Some(()));
            for said in ["pay it, and show me the cards first", "raise the limit of that one"] {
                mind.history.tell(said);
                mind.carry_out(None, None, true, &sure).await;
            }
            assert!(model.prompt(3).contains("Still on the list: \"Pay it\". "));
            assert_eq!(
                world.desk.news.borrow().last(),
                Some(&says(asks.trim_start_matches("DONE ")))
            );
            assert_eq!(mind.tools.left(), ["Pay it"], "it waits for their word");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn ends_with_what_it_tried_when_nothing_worked() {
        let world = World::new();
        let model = ScriptedModel::new([
            "plan \"Find it\" \"Copy it\" \"Send it\"\nclick 1 1",
            "No está.\npress escape\nfailed \"No la encuentro.\" \"Abrirla: no está\" \"Buscarla: no sale\"\nDONE",
        ]);
        let ended = answer(&world, &model, "copy the links of the collection", true).await;
        let failure = Failure {
            what: "No la encuentro.".into(),
            tried: vec!["Abrirla: no está".into(), "Buscarla: no sale".into()],
        };
        let steps = ["Find it", "Copy it", "Send it"].map(Into::into).into();
        assert_eq!(
            *world.desk.news.borrow(),
            [
                News::Plan(Plan { steps, done: 0 }),
                list(&[], 0),
                News::Failed(failure.clone())
            ],
            "nothing of it is done, and nothing else is said"
        );
        assert_eq!(*world.desk.lines.borrow(), ["click 1 1", "press escape"]);
        assert_eq!(ended.problem(), None, "they have read it");
        assert!(matches!(ended, Answer::GaveUp(ended) if ended == failure));
    }

    #[tokio::test(start_paused = true)]
    async fn does_not_give_up_when_what_it_did_last_is_not_as_it_thinks() {
        let world = World::new();
        world
            .desk
            .ends
            .borrow_mut()
            .push_back(Ok(How::Failed("too soon".into())));
        let model = ScriptedModel::new([
            "click 1 1\nfailed \"I could not.\" \"Open it\"",
            "click 1 1\nDONE Open.",
        ]);
        answer(&world, &model, "open it", true).await;
        assert_eq!(*world.desk.news.borrow(), [says("Open.")]);
    }

    /// Such as words that they typed: nothing broke off the reply.
    #[tokio::test(start_paused = true)]
    async fn hears_what_they_said_to_a_line_that_waited() {
        let world = World::new();
        let words = How::Answered("how much is it?".into());
        world.desk.ends.borrow_mut().push_back(Ok(words));
        let model = ScriptedModel::new(["click 1 1\npress enter\nDONE Paid.", "It is $41.20."]);
        answer(&world, &model, "pay it", true).await;
        assert_eq!(*world.desk.news.borrow(), [says("It is $41.20.")]);
        let told = model.prompt(1);
        let came = "\nclick 1 1 (not run: the user was asked about it, and said this instead: \"how much is it?\")\n\
                    press enter (not run: the one before it did not finish)";
        assert!(told.contains(&format!("{came}\n\n{HELD_BACK}\n\n")), "{told}");
    }

    #[tokio::test(start_paused = true)]
    async fn gets_the_screen_when_it_asks_or_points_without_one() {
        for first in ["LOOK", "click 5 5\nDONE"] {
            let world = World::new();
            let model = ScriptedModel::new([first, "click 100 50\nDONE"]);
            answer(&world, &model, "go ahead", false).await;
            assert_eq!(model.prompt(0), format!("go ahead\n\n{NO_LOOK}"));
            assert!(model.prompt(1).ends_with(LOOK));
            assert_eq!(*world.desk.lines.borrow(), ["click 100 50"], "{first}");
        }
        // It may name what it wants without having seen it.
        let world = World::new();
        world.desk.shows([button("Send", 100, 40)]);
        let model = ScriptedModel::new(["click @'Send'\nDONE"]);
        answer(&world, &model, "press send", false).await;
        assert_eq!(
            (&*world.desk.lines.borrow(), model.turns()),
            (&vec!["click 120 50".into()], 1)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn says_so_when_there_is_nothing_to_see() {
        let world = World::new();
        world.hold.report(Some("a password field".into()));
        let model = ScriptedModel::new(["LOOK", "click 5 5\nDONE", "I cannot see the screen."]);
        answer(&world, &model, "go ahead", false).await;
        assert_eq!(model.prompt(1), "[The screen cannot be shown now: a password field.]");
        assert!(model.prompt(2).contains("you have no screenshot to point in"));
        assert!(model.sent.borrow().iter().all(|sent| sent.images == 0));
        assert!(world.desk.lines.borrow().is_empty());
        assert_eq!(*world.desk.news.borrow(), [says("I cannot see the screen.")]);
        world.desk.first.replace(Some(OPEN.into()));
        let model = ScriptedModel::new(["DONE"]);
        answer(&world, &model, "open Safari and go on", false).await;
        assert!(!model.prompt(0).contains("LOOK"), "it would see nothing");
    }

    #[tokio::test(start_paused = true)]
    async fn points_again_when_the_screen_changed_there() {
        let world = World::new();
        let slow = Script {
            before_first: Duration::from_millis(30),
            ..Script::from("click 100 100\nDONE")
        };
        let model = ScriptedModel::new([slow.clone(), "click 9 9\nDONE".into()]);
        let changes = async {
            sleep(Duration::from_millis(10)).await;
            world.push_screen(1.0, Some((90, 90)));
        };
        futures_util::future::join(answer(&world, &model, "press accept", true), changes).await;
        assert_eq!(*world.desk.lines.borrow(), ["click 9 9"]);
        assert!(model.prompt(1).contains("the screen changed after that screenshot"));
    }

    /// Asks it something on a screen with this mark, and answers with how many
    /// pictures went along and what was said of the screen.
    async fn shown(
        world: &World,
        mind: &mut Mind,
        model: &ScriptedModel,
        mark: Option<Area>,
        look: bool,
    ) -> (usize, String) {
        world.ring.push(marked(world.clock.now(), mark.as_slice()));
        mind.history.tell("go on");
        mind.answer(None, look, &SetOnce::new_with(Some(()))).await;
        let images = model.sent.borrow().last().unwrap().images;
        let said = model.prompt(model.turns() - 1);
        (images, said.lines().last().unwrap().to_owned())
    }

    #[tokio::test(start_paused = true)]
    async fn a_screenshot_that_it_has_is_not_sent_again() {
        let world = World::new();
        let model = ScriptedModel::new(["DONE"; 10]);
        let mut mind = mind(&world, &model);
        let area = |x, y, w, h| Some(Area { x, y, w, h });
        let (sent, kept, none) = ((1, LOOK.to_owned()), (0, KNOWN.to_owned()), (0, NO_LOOK.to_owned()));
        for (mark, look, expected) in [
            (None, true, &sent),
            (None, true, &kept),
            // It has it, whether the words need it or not.
            (None, false, &kept),
            // A cursor blinks.
            (area(200, 100, 2, 16), true, &kept),
            // An icon in the menu bar shows that they talk.
            (area(200, 0, 60, 8), true, &kept),
            // A switch as small as a word flips.
            (area(200, 100, 13, 13), false, &none),
            (area(200, 100, 13, 13), true, &sent),
            (area(200, 100, 13, 13), true, &kept),
        ] {
            assert_eq!(
                shown(&world, &mut mind, &model, mark, look).await,
                *expected,
                "{mark:?} {look}"
            );
        }
        // One that remembers nothing has no screenshot either.
        model.forgot.set(true);
        let (images, _) = shown(&world, &mut mind, &model, area(200, 100, 13, 13), true).await;
        assert_eq!(images, 1);
    }

    /// Longer than any reply takes.
    const AWAY: Duration = Duration::from_secs(600);

    #[tokio::test(start_paused = true)]
    async fn without_internet_a_request_waits_and_then_sees_the_screen_as_it_is() {
        let world = World::new();
        let model = ScriptedModel::new(["press tab\nDONE Done."]);
        world.online.set(false);
        let comes_back = async {
            sleep(AWAY).await;
            assert_eq!((model.turns(), world.desk.news.take()), (0, vec![says(OFFLINE[0])]));
            world.ring.push(view(world.clock.now(), 400, 300, 90));
            world.online.set(true);
        };
        let (ended, ()) = join(answer(&world, &model, "press accept", true), comes_back).await;
        assert!(matches!(ended, Answer::Given(words) if words == "Done."));
        assert_eq!(
            (&*world.desk.lines.borrow(), model.turns()),
            (&vec!["press tab".into()], 1)
        );
        let look = LOOK.replace("320x240", "400x300");
        assert_eq!(model.prompt(0), format!("press accept\n\n{WAITED}\n\n{look}"));
    }

    /// A reply that is written in these pieces, one a second.
    fn written(pieces: &[&str]) -> Script {
        Script {
            deltas: pieces.iter().map(|&piece| piece.into()).collect(),
            between: Duration::from_secs(1),
            ..Script::default()
        }
    }

    /// It gets this reply, and after half a second the internet goes.
    async fn loses_the_internet(reply: Script, away: Duration) -> (World, Rc<ScriptedModel>) {
        let world = World::new();
        // Longer than the reply has left.
        world.desk.takes.set(Duration::from_secs(4));
        let model = ScriptedModel::new([reply, "press enter\nDONE Done.".into()]);
        let goes = async {
            sleep(Duration::from_millis(500)).await;
            world.online.set(false);
            sleep(away).await;
            world.online.set(true);
        };
        join(answer(&world, &model, "fill it in", true), goes).await;
        (world, model)
    }

    #[tokio::test(start_paused = true)]
    async fn a_reply_that_loses_the_internet_goes_on_from_what_it_did() {
        let long = written(&["press tab\n", "I am at it.\n", "press sp", "ace\nDONE"]);
        let (world, model) = loses_the_internet(long, AWAY).await;
        assert_eq!(*world.desk.lines.borrow(), ["press tab", "press enter"]);
        assert_eq!(*world.desk.news.borrow(), [says("Done.")]);
        assert_eq!(
            model.prompt(1),
            format!("[what came of your commands]\npress tab (ok)\n\n{CUT_OFF}\n\n{WAITED}\n\n{LOOK}")
        );
        assert_eq!(model.readied.get(), 3, "nor does it write for nobody meanwhile");
    }

    #[tokio::test(start_paused = true)]
    async fn an_error_without_internet_is_no_failure() {
        let failed = Script {
            error: Some(ModelError::other("no way to it")),
            ..written(&["press tab\n"])
        };
        let (world, model) = loses_the_internet(failed, AWAY).await;
        assert_eq!(*world.desk.lines.borrow(), ["press tab", "press enter"]);
        assert!(model.prompt(1).contains(CUT_OFF));
    }

    #[tokio::test(start_paused = true)]
    async fn another_network_is_not_worth_a_word() {
        const CHANGES: Duration = Duration::from_millis(1900);
        let long = written(&["press tab\n", "", "", "press space\nDONE"]);
        let (world, model) = loses_the_internet(long, CHANGES).await;
        assert_eq!(*world.desk.lines.borrow(), ["press tab", "press space"]);
        assert_eq!(model.turns(), 1, "it breaks no reply off");

        let world = World::new();
        let model = ScriptedModel::new(["DONE Done."]);
        world.online.set(false);
        let comes_back = async {
            sleep(CHANGES).await;
            assert_eq!(model.turns(), 0);
            world.online.set(true);
        };
        join(answer(&world, &model, "press accept", true), comes_back).await;
        assert_eq!(*world.desk.news.borrow(), [says("Done.")]);
        assert_eq!(model.prompt(0), format!("press accept\n\n{LOOK}"));
    }

    /// It is there again by then, or it was only that connection.
    #[tokio::test(start_paused = true)]
    async fn a_reply_that_loses_its_connection_goes_on_at_once() {
        let world = World::new();
        let lost = |reply: Script| Script {
            error: Some(ModelError::network("the connection was lost")),
            ..reply
        };
        let model = ScriptedModel::new([lost(written(&["press tab\n", "press sp"])), "press enter\nDONE".into()]);
        assert!(answer(&world, &model, "fill it in", true).await.problem().is_none());
        assert_eq!(*world.desk.lines.borrow(), ["press tab", "press enter"]);
        assert_eq!(
            model.prompt(1),
            format!("[what came of your commands]\npress tab (ok)\n\n{CUT_OFF}\n\n{LOOK}")
        );
        // Where nothing came of it, the next one would fail as well.
        let model = ScriptedModel::new([lost(Script::default())]);
        assert!(answer(&world, &model, "fill it in", true).await.problem().is_some());
        assert_eq!(model.turns(), 1);
    }

    /// They talk for a while, and then their words are there.
    async fn talks(world: &World, mind: &mut Mind, words: &str, look: bool, moves: Option<usize>) {
        let _ = timeout(Duration::from_millis(1), mind.rest(true)).await;
        if let Some(x) = moves {
            world.push_screen(world.clock.now(), Some((x, 90)));
        }
        mind.history.tell(format!("[the user said] {words}"));
        mind.carry_out(None, None, look, &SetOnce::new_with(Some(()))).await;
    }

    #[tokio::test(start_paused = true)]
    async fn it_sees_the_screen_while_they_talk() {
        let world = World::new();
        world.push_screen(0.0, None);
        let model = ScriptedModel::new(["DONE", "DONE", ".", "DONE", ".", "DONE", "DONE", "DONE"]);
        let mut mind = mind(&world, &model);
        let pictures = || model.sent.borrow().iter().map(|sent| sent.images).collect::<Vec<_>>();
        // The first time nobody knows whether the screen holds still.
        talks(&world, &mut mind, "what is this?", true, None).await;
        assert_eq!(pictures(), [1]);
        // It has this one.
        talks(&world, &mut mind, "and that?", true, None).await;
        assert_eq!(pictures(), [1, 0]);

        world.push_screen(1.0, Some((30, 90)));
        let _ = timeout(Duration::from_millis(1), mind.rest(false)).await;
        assert_eq!(pictures(), [1, 0], "nobody talks");
        mind.history.tell("[Freefall note] It is done.");
        talks(&world, &mut mind, "click it", true, None).await;
        assert_eq!(pictures(), [1, 0, 1, 0]);
        assert_eq!(
            model.prompt(2),
            "[Freefall note] It is done.\n\n[Freefall note] The user begins to talk. A screenshot of the screen as it \
             is now is attached; it is 320x240 pixels. What they say comes next. Reply with exactly: ."
        );
        assert_eq!(model.prompt(3), format!("[the user said] click it\n\n{KNOWN}"));
        assert!(world.desk.news.borrow().is_empty(), "its answer is for nobody");

        // It moves while they talk: that one was for nothing, and the next one would be.
        world.push_screen(2.0, Some((60, 90)));
        talks(&world, &mut mind, "and this?", true, Some(90)).await;
        assert_eq!(pictures(), [1, 0, 1, 0, 1, 1]);
        world.push_screen(3.0, Some((120, 90)));
        talks(&world, &mut mind, "and now?", true, Some(150)).await;
        assert_eq!(pictures(), [1, 0, 1, 0, 1, 1, 1]);
    }

    /// Words that need no screen say nothing about the next ones.
    #[tokio::test(start_paused = true)]
    async fn it_sees_nothing_ahead_of_words_that_need_no_screen() {
        let world = World::new();
        let model = ScriptedModel::new(["DONE"; 9]);
        let mut mind = mind(&world, &model);
        for (i, (look, turns)) in [(true, 1), (false, 3), (true, 4), (true, 6)].into_iter().enumerate() {
            world.push_screen(i as f64, Some((20 * i, 90)));
            talks(&world, &mut mind, "go on", look, None).await;
            assert_eq!(model.turns(), turns, "{i}");
        }
        // Nor while the app hides something.
        world.hold.report(Some("a password field".into()));
        world.push_screen(9.0, Some((200, 90)));
        let _ = timeout(Duration::from_millis(1), mind.rest(true)).await;
        assert_eq!(model.turns(), 6);
    }

    #[tokio::test(start_paused = true)]
    async fn it_shows_nothing_ahead_without_internet() {
        let world = World::new();
        let model = ScriptedModel::new(["DONE"; 9]);
        let mut mind = mind(&world, &model);
        talks(&world, &mut mind, "what is this?", true, None).await;
        for (is_there, turns) in [(false, 1), (true, 2)] {
            world.online.set(is_there);
            world.push_screen(1.0, Some((30, 90)));
            let _ = timeout(Duration::from_millis(1), mind.rest(true)).await;
            assert_eq!(model.turns(), turns);
        }
    }

    /// It would have pointed at the other one: that has its sign in there.
    #[tokio::test(start_paused = true)]
    async fn a_name_is_for_what_is_not_in_its_screenshot() {
        let world = World::new();
        let sign = Area {
            x: 210,
            y: 45,
            w: 10,
            h: 10,
        };
        world.ring.push(marked(0.0, &[sign]));
        world
            .desk
            .shows([button("New Message", 200, 40), button("Message body", 60, 100)]);
        let model = ScriptedModel::new(["click 20 20\nclick @\"Message\"\nDONE"]);
        answer(&world, &model, "reply that I agree", true).await;
        assert_eq!(*world.desk.lines.borrow(), ["click 20 20", "click 80 110"]);
    }

    /// The menu of their last message did not open, and the list of chats beside it
    /// has the word: what they wrote would go to somebody else.
    #[tokio::test(start_paused = true)]
    async fn nothing_is_written_when_what_it_hoped_for_did_not_come() {
        let world = World::new();
        let area = |x, y, w, h| Area { x, y, w, h };
        world.ring.push(marked(0.0, &[area(14, 104, 60, 8)]));
        world.desk.shows([Element {
            role: "AXStaticText".into(),
            value: "Can you edit the video by Friday?".into(),
            area: area(10, 100, 90, 20),
            ..Element::default()
        }]);
        let edits = "click 200 90\nclick @\"Edit|Editar\"\npress cmd+a\ntype \"See you at six.\"\npress return\nDONE";
        let model = ScriptedModel::new([edits, "The menu did not open."]);
        answer(&world, &model, "change my last message, it is at six", true).await;
        assert_eq!(*world.desk.lines.borrow(), ["click 200 90"]);
        let told = model.prompt(1);
        assert!(told.contains("could not find \"Edit|Editar\" on screen"), "{told}");
    }

    /// Not a picture of a window that is still on its way.
    #[tokio::test(start_paused = true)]
    async fn looks_again_when_what_it_did_has_settled() {
        let world = World::new();
        world.desk.takes.set(Duration::from_millis(40));
        let model = ScriptedModel::new(["press cmd+n\nclick 100 100\nDONE", "click 9 9\nDONE"]);
        let slides_in = async {
            for step in 0..5 {
                sleep(Duration::from_millis(30)).await;
                world.push_screen(world.clock.now(), Some((90 + 10 * step, 90)));
            }
            model.turns()
        };
        let (_, turns) = futures_util::future::join(answer(&world, &model, "a new note", true), slides_in).await;
        assert!(model.prompt(1).contains("the screen changed after that screenshot"));
        assert_eq!(turns, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_command_runs_while_the_rest_is_still_written() {
        let world = World::new();
        let model = ScriptedModel::new([Script {
            deltas: vec!["press tab\n".into(), "DONE Done.".into()],
            between: Duration::from_secs(5),
            ..Script::default()
        }]);
        let early = timeout(
            Duration::from_secs(1),
            answer(&world, &model, "go to the next one", false),
        )
        .await;
        assert!(early.is_err());
        assert_eq!(*world.desk.lines.borrow(), ["press tab"]);
    }

    #[tokio::test(start_paused = true)]
    async fn nothing_runs_or_shows_until_the_user_has_finished() {
        let world = World::new();
        for reply in ["press tab\nDONE", "It is three.", "", OPEN] {
            let model = match reply {
                "" => ScriptedModel::new([Script::from(ModelError::other("no network"))]),
                OPEN => ScriptedModel::new(["DONE"]),
                reply => ScriptedModel::new([Script::from(reply)]),
            };
            world.desk.first.replace(Some(OPEN.into()).filter(|_| reply == OPEN));
            let mut mind = mind(&world, &model);
            mind.history.tell("hello");
            let sure = SetOnce::new();
            let mut work = std::pin::pin!(mind.answer(Some("hello"), false, &sure));
            assert!(timeout(Duration::from_secs(9), work.as_mut()).await.is_err());
            assert!(world.desk.lines.borrow().is_empty() && world.desk.news.borrow().is_empty());
            sure.set(()).unwrap();
            let problems = usize::from(work.await.problem().is_some());
            let (lines, news) = (world.desk.lines.take(), world.desk.news.take());
            assert_eq!(lines.len() + news.len() + problems, 1, "{lines:?} {news:?}");
        }
    }

    /// The model that answers so after two seconds.
    fn slow(reply: &str) -> Script {
        Script {
            before_first: Duration::from_secs(2),
            ..Script::from(reply)
        }
    }

    #[tokio::test(start_paused = true)]
    async fn what_a_request_begins_with_does_not_wait_for_the_model() {
        let world = World::new();
        world.desk.first.replace(Some(OPEN.into()));
        let model = ScriptedModel::new([slow("press cmd+l\nDONE Here.")]);
        let meanwhile = async {
            sleep(Duration::from_secs(1)).await;
            world.desk.lines.borrow().clone()
        };
        let words = "open Safari and go to the address";
        let (_, lines) = futures_util::future::join(answer(&world, &model, words, false), meanwhile).await;
        assert_eq!(lines, [OPEN]);
        assert_eq!(*world.desk.lines.borrow(), [OPEN, "press cmd+l"]);
        assert_eq!(
            (world.desk.turns.get(), model.turns()),
            (1, 1),
            "nothing acts between them"
        );
        assert_eq!(*world.desk.news.borrow(), [says("Here.")]);
        let told = model.prompt(0);
        assert!(
            told.starts_with(&format!(
                "{words}\n\n{LOOK}\n\n[Freefall note] The first line of your reply is"
            )),
            "{told}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_model_hears_what_came_of_what_the_request_began_with() {
        for (reply, came) in [
            ("press tab", format!("{OPEN} (ok)\npress tab (ok)")),
            (
                "press tab\nDONE Here.",
                format!("{OPEN} (error: gone)\npress tab (not run: the one before it did not finish)"),
            ),
            ("Here.", format!("{OPEN} (error: gone)\n\n{NOT_SHOWN}")),
        ] {
            let world = World::new();
            world.desk.first.replace(Some(OPEN.into()));
            if came.contains("gone") {
                world.desk.ends.borrow_mut().push_back(Ok(How::Failed("gone".into())));
            }
            let model = ScriptedModel::new([reply, "That is all."]);
            answer(&world, &model, "open Safari and look", true).await;
            assert_eq!(*world.desk.news.borrow(), [says("That is all.")], "{reply}");
            let told = model.prompt(1);
            assert!(
                told.starts_with(&format!("[what came of your commands]\n{came}\n\n[A ")),
                "{told}"
            );
        }
        // All that it wants is to see that.
        let world = World::new();
        world.desk.first.replace(Some(OPEN.into()));
        let model = ScriptedModel::new(["LOOK", "At **seven**."]);
        answer(&world, &model, "open Mail and tell me when it leaves", false).await;
        assert_eq!(
            model.prompt(1),
            format!("[what came of your commands]\n{OPEN} (ok)\n\n{LOOK}")
        );
        assert_eq!(*world.desk.news.borrow(), [says("At **seven**.")]);
    }

    /// Does it on a screen that shows something new 100 ms later, or nothing.
    async fn done(first: &str, changes: bool) -> (Vec<News>, Vec<String>, Duration) {
        let world = World::new();
        world.desk.posted.set(Some(Posted {
            at: 0.0,
            client_at: None,
        }));
        let model = ScriptedModel::new([first, "DONE It is dead."]);
        let start = Instant::now();
        let reacts = async {
            sleep(Duration::from_millis(100)).await;
            if changes {
                world.show_another();
            }
            pending::<()>().await;
        };
        tokio::select! {
            _ = answer(&world, &model, "download it", true) => {}
            () = reacts => unreachable!(),
        }
        let told = (1..model.turns()).map(|n| model.prompt(n)).collect();
        (world.desk.news.take(), told, start.elapsed())
    }

    #[tokio::test(start_paused = true)]
    async fn a_click_that_changed_nothing_is_not_done() {
        for line in ["click 10 20", "double 10 20", "press enter", "click 9 9\nclick 10 20"] {
            for words in ["", " Downloaded."] {
                let (news, told, took) = done(&format!("{line}\nDONE{words}"), false).await;
                assert_eq!(news, [says("It is dead.")], "{line}");
                assert!(
                    told[0].contains(&format!("{DID_NOTHING} {NOT_TOLD}\n\n{LOOK}")),
                    "{told:?}"
                );
                assert_eq!(took, Duration::from_secs(1));
            }
            // It is as soon as something shows.
            let (news, told, took) = done(&format!("{line}\nDONE Downloaded."), true).await;
            assert_eq!((news, told.len()), (vec![says("Downloaded.")], 0), "{line}");
            assert_eq!(took, Duration::from_millis(100));
        }
        // Of these nobody sees anything.
        for line in [
            "press cmd+c",
            "scroll 10 20 down",
            "type \"it\"",
            "click 9 9\npress cmd+c",
        ] {
            let (news, _, took) = done(&format!("{line}\nDONE Downloaded."), false).await;
            assert_eq!((news, took), (vec![says("Downloaded.")], Duration::ZERO), "{line}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn remembers_what_ran_before_it_had_written_anything() {
        let world = World::new();
        world.desk.first.replace(Some(OPEN.into()));
        let model = ScriptedModel::new([slow("press cmd+l\nDONE"), "SILENT".into()]);
        let mut mind = mind(&world, &model);
        mind.history.tell("open Safari and find a flight");
        let sure = SetOnce::new_with(Some(()));
        let work = mind.answer(Some("open Safari and find a flight"), true, &sure);
        assert!(timeout(Duration::from_secs(1), work).await.is_err());
        mind.break_off("not run: the user started talking over you", false);
        mind.history.tell("in Chrome");
        mind.answer(None, false, &sure).await;
        assert_eq!(
            model.prompt(1),
            format!("[what came of your commands]\n{OPEN} (ok)\n\nin Chrome\n\n{KNOWN}")
        );
    }

    /// The screenshot shows what was there before. A click where something was
    /// in it does not land in the window that has just come.
    #[tokio::test(start_paused = true)]
    async fn no_click_from_before_it_lands_in_what_opened() {
        let click = "click 100 100\nDONE";
        for (first, replies) in [
            (Some(OPEN), [Script::from(click), "click 9 9\nDONE".into()]),
            // The same when it is the model that opens it.
            (
                None,
                [Script::from(&*format!("{OPEN}\n{click}")), "click 9 9\nDONE".into()],
            ),
        ] {
            let world = World::new();
            world.desk.first.replace(first.map(String::from));
            world.desk.posted.set(Some(Posted {
                at: 0.0,
                client_at: None,
            }));
            let model = ScriptedModel::new(replies);
            let opens = async {
                sleep(Duration::from_millis(100)).await;
                world.push_screen(world.clock.now(), Some((90, 90)));
            };
            futures_util::future::join(answer(&world, &model, "open Safari and accept", true), opens).await;
            assert_eq!(*world.desk.lines.borrow(), [OPEN, "click 9 9"], "{first:?}");
            assert!(
                model
                    .prompt(1)
                    .contains("click 100 100 (not run: the screen changed after that screenshot.")
            );
            let looks = world.desk.notes.take();
            let looks = looks
                .iter()
                .filter(|note| note.starts_with("Looked(Look { first: Some(100)"));
            assert_eq!(looks.count(), 2, "before that click, and for the next one");
        }
        // It was there already, and nothing changes.
        let world = World::new();
        world.desk.first.replace(Some(OPEN.into()));
        let model = ScriptedModel::new([click]);
        answer(&world, &model, "open Safari and accept", true).await;
        assert_eq!(*world.desk.lines.borrow(), [OPEN, "click 100 100"]);
    }

    #[tokio::test(start_paused = true)]
    async fn silence_is_not_shown_and_a_problem_is_short() {
        let world = World::new();
        let model = ScriptedModel::new(["SILENT\n(They talk to somebody else.)"]);
        let ended = answer(&world, &model, "and then I told her", false).await;
        assert!(world.desk.news.borrow().is_empty() && ended.problem().is_none());
        let model = ScriptedModel::new([ModelError::other(format!("no\n  credit{}", ".".repeat(400)))]);
        let problem = answer(&world, &model, "hello", false).await.problem().unwrap();
        assert!(problem.what.starts_with("no credit..") && problem.what.len() == 300);
    }

    #[test]
    fn a_question_has_its_mark_outside_of_quotes() {
        for (words, is_one) in [
            ("Which Marta?", true),
            ("どれですか？", true),
            ("أي واحد؟", true),
            ("On it.\n¿Se lo mando a Marta (la de \"ventas\")?", true),
            ("Shall I write \"Are you coming?\"", true),
            ("**What time** shall I move it to? It is at nine now.", true),
            (
                "I see no tab \"Matilda\". Which one? There are «Audio» and «Podcast».",
                true,
            ),
            ("It is at example.com/?q=flights", false),
            ("Ana asks: «¿Vienes a la reunión?». The field is empty.", false),
            ("\"Shall we eat at two?\" and “How late?” are from Pablo.", false),
            ("", false),
        ] {
            assert_eq!(asks(words), is_one, "{words}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_long_answer_goes_on_a_card() {
        let world = World::new();
        let long = "A sentence with \"quotes\" that the bubble has no room for. ".repeat(4);
        for reply in [long.as_str(), "One.\nTwo."] {
            let model = ScriptedModel::new([reply]);
            answer(&world, &model, "tell me", false).await;
            let lines = world.desk.lines.take();
            assert_eq!(lines, [format!("answer {}", quote(reply.trim()))]);
        }
        assert!(world.desk.news.borrow().is_empty());
        // A client that cannot draw it shows the start.
        world
            .desk
            .ends
            .borrow_mut()
            .push_back(Ok(How::Skipped("not drawn".into())));
        answer(&world, &ScriptedModel::new([long.as_str()]), "tell me", false).await;
        assert_eq!(*world.desk.news.borrow(), [says(long.trim())]);
    }

    /// It opens a menu, closes it, and opens it again.
    #[tokio::test(start_paused = true)]
    async fn stops_when_it_goes_round_in_circles() {
        let world = World::new();
        let model = ScriptedModel::new(["click 1 1", "press escape"].into_iter().cycle().take(20));
        let mut mind = mind(&world, &model);
        mind.most_steps = usize::MAX;
        mind.history.tell("find it");
        let ended = mind.answer(None, true, &SetOnce::new_with(Some(()))).await;
        assert_eq!(ended.problem(), Some(Failure::because(STUCK)));
        assert_eq!(world.desk.lines.borrow().len(), 5);
        let warned = |n: usize| model.prompt(n).contains(AGAIN);
        assert_eq!([1, 2, 3, 4].map(warned), [false, false, true, true]);
    }

    #[tokio::test(start_paused = true)]
    async fn stops_after_many_replies_and_many_commands() {
        let world = World::new();
        let replies: Vec<String> = (1..20).map(|more| "press tab\n".repeat(MAX_COMMANDS + more)).collect();
        let model = ScriptedModel::new(replies.iter().map(String::as_str));
        let ended = answer(&world, &model, "go on", false).await;
        assert_eq!(ended.problem(), Some(Failure::because("Stopped after 3 steps.")));
        assert_eq!(model.turns(), STEPS);
        assert!(
            model
                .prompt(1)
                .contains("press tab (not run: at most 40 commands in one reply)")
        );
        assert_eq!(world.desk.lines.borrow().len(), STEPS * MAX_COMMANDS);
    }

    #[tokio::test(start_paused = true)]
    async fn remembers_what_was_broken_off() {
        let world = World::new();
        world.desk.takes.set(Duration::from_secs(5));
        let model = ScriptedModel::new(["task \"buy milk\"\npress tab\npress enter\nDONE", "SILENT"]);
        let mut mind = mind(&world, &model);
        mind.history.tell("fill in the form");
        let sure = SetOnce::new_with(Some(()));
        assert!(
            timeout(Duration::from_secs(1), mind.answer(None, false, &sure))
                .await
                .is_err()
        );
        assert!(!world.desk.is_acting(), "the turn was given back");
        mind.break_off("not run: the user stopped it", false);
        mind.answer(None, false, &sure).await;
        assert_eq!(
            model.prompt(1),
            format!(
                "[what came of your commands]\ntask \"buy milk\" (noted as task #1)\npress tab (broken off: it may be \
                 done, or a part of it)\npress enter (not run: the user stopped it)\n\n{NO_LOOK}"
            )
        );
        assert_eq!(*world.desk.lines.borrow(), ["press tab"]);
    }

    #[tokio::test(start_paused = true)]
    async fn what_waited_for_a_yes_was_not_run() {
        let world = World::new();
        world.desk.takes.set(Duration::from_secs(5));
        let model = ScriptedModel::new(["press tab\npress enter\nDONE", "SILENT"]);
        let mut mind = mind(&world, &model);
        let sure = SetOnce::new_with(Some(()));
        let _ = timeout(Duration::from_secs(7), mind.answer(None, false, &sure)).await;
        mind.break_off("not run: no", true);
        let order = Order {
            is_harmless: false,
            run: Box::pin(pending()),
        };
        let _ = timeout(Duration::from_secs(1), mind.carry_out(Some(order), None, false, &sure)).await;
        mind.break_off("not run: no", true);
        mind.answer(None, false, &sure).await;
        assert_eq!(
            model.prompt(1),
            format!(
                "[what came of your commands]\npress tab (ok)\npress enter (not run: no)\n\n[Freefall note] That \
                 was not run: no.\n\n{NO_LOOK}"
            )
        );
    }

    /// The model would do it again.
    #[tokio::test(start_paused = true)]
    async fn an_order_that_was_broken_off_may_be_done() {
        let world = World::new();
        let model = ScriptedModel::new(["SILENT"]);
        let mut mind = mind(&world, &model);
        let sure = SetOnce::new_with(Some(()));
        for seconds in [0, 5] {
            let next_song = Order {
                is_harmless: true,
                run: Box::pin(async move {
                    sleep(Duration::from_secs(seconds)).await;
                    Ordered::Done("press nexttrack (ok)".into())
                }),
            };
            let _ = timeout(
                Duration::from_secs(1),
                mind.carry_out(Some(next_song), None, false, &sure),
            )
            .await;
            mind.break_off("not run", false);
        }
        mind.break_off("not run", false);
        mind.answer(None, false, &sure).await;
        assert_eq!(
            model.prompt(0),
            format!(
                "Earlier in this conversation:\n\n[user]\n[Freefall note] That is done: press nexttrack \
                 (ok).\n\n[user]\n[Freefall note] That was broken off: it may be done, or a part of it.\n\n{NO_LOOK}"
            )
        );
    }
}
