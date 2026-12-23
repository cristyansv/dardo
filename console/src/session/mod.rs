//! One session with the brain: it is shown the screen, and what it asks for
//! is done here, by the rules of the mode and of the app the user picked.
//!
//! It runs on one thread and never sleeps: a `wait` of the brain, a stop of
//! the user and the next picture are all heeded between two messages.

mod doing;
mod looking;
mod shown;
#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::mem;
use std::time::{Duration, Instant};

use freefall_picture::Picture;
use freefall_protocol::brain::{
    CommandResult, CommandResults, ConfirmReply, InputNack, InputTextAppend, Platform, SessionCreate,
};
use freefall_protocol::{BrainEvent, CAPABILITIES, ConfirmRequest, Label, Mode, NackScope, NotDone, WireCommand, ev};

use self::shown::Shown;
use crate::backend::Backends;
use crate::link::{Link, Over};
use crate::privacy::CaptureScope;
use crate::safety::{Decision, InputArbiter, UserEvent};

/// What the user agreed to.
#[derive(Debug, Clone)]
pub struct Terms {
    /// Which program this is, and its version.
    pub client: String,
    /// Whose names the keys have.
    pub platform: Platform,
    pub mode: Mode,
    pub scope: CaptureScope,
    /// The longest side of a picture.
    pub max_width: usize,
}

/// What the user did with the mouse and the keyboard since it was last asked.
/// An error, [`UNSEEN`], once nobody sees that any more.
pub type UserMonitor = Box<dyn FnMut() -> Result<Vec<UserEvent>, String>>;

/// Why the session ends then.
pub const UNSEEN: &str = "Freefall would not notice any more if you stopped it, so it ends here. Start it again.";

pub struct Client {
    terms: Terms,
    link: Link,
    backends: Backends,
    user: UserMonitor,
    arbiter: InputArbiter,
    shown: Shown,
    /// When the next picture is due.
    due: Instant,
    /// Something was done, and until then a change may still come of it.
    expects: Option<Instant>,
    /// The last picture the brain has.
    seen: Option<Picture>,
    /// The app had no window to show.
    hidden: bool,
    /// Lines that wait for their turn.
    queue: VecDeque<WireCommand>,
    /// When the `wait` that is the first of them is over.
    wake: Option<Instant>,
    /// The user stopped the task: lines on their way are not done any more.
    stopping: bool,
    words: Vec<String>,
}

impl Client {
    pub fn new(terms: Terms, link: Link, backends: Backends, user: UserMonitor) -> Client {
        link.wire.tell(ev::SESSION_CREATE, &terms.greeting());
        Client {
            due: link.now(),
            terms,
            link,
            backends,
            user,
            arbiter: InputArbiter::default(),
            shown: Shown::default(),
            expects: None,
            seen: None,
            hidden: false,
            queue: VecDeque::new(),
            wake: None,
            stopping: false,
            words: vec![],
        }
    }

    /// Something to do for the user, on the screen as it is now.
    pub fn ask(&mut self, text: &str) -> Result<(), String> {
        // The end of the task before it.
        while self.hear(Duration::ZERO)?.is_some() {}
        (self.user)()?;
        self.arbiter = InputArbiter::default();
        self.stopping = false;
        self.show()?;
        let text = InputTextAppend {
            text: text.into(),
            replay: None,
            spoken: None,
        };
        self.link.wire.tell(ev::INPUT_TEXT_APPEND, &text);
        Ok(())
    }

    /// Goes on with the session until the brain says something, and at most
    /// that long. An error ends the session.
    pub fn pump(&mut self, within: Duration) -> Result<Option<BrainEvent>, String> {
        self.heed_the_user()?;
        if self.due <= self.link.now() {
            self.show()?;
        }
        let first = self.wake.map_or(self.due, |wake| wake.min(self.due));
        self.hear(within.min(first.saturating_duration_since(self.link.now())))
    }

    /// What there is to tell the user since it was last asked: what was done,
    /// what was not and why, and what the agent says.
    pub fn words(&mut self) -> Vec<String> {
        mem::take(&mut self.words)
    }

    fn hear(&mut self, within: Duration) -> Result<Option<BrainEvent>, String> {
        loop {
            return match self.link.hear(within) {
                Ok(Some(text)) => {
                    // What it does not know is not for it.
                    let Ok(event) = BrainEvent::parse(&text) else { continue };
                    self.obey(&event)?;
                    Ok(Some(event))
                }
                // Only now: a stop the brain has sent comes before the next line.
                Ok(None) => {
                    self.work()?;
                    Ok(None)
                }
                Err(Over) => {
                    self.let_go();
                    Err(self.link.why_over())
                }
            };
        }
    }

    fn obey(&mut self, event: &BrainEvent) -> Result<(), String> {
        match event {
            BrainEvent::Commands(lines) => {
                self.queue.extend(lines.cmds.iter().cloned());
                self.work()?;
            }
            BrainEvent::Label(label) if Label::parse(&label.label).is_some_and(Label::is_rest) => self.rest(),
            BrainEvent::Say(say) => self.words.push(say.text.clone()),
            BrainEvent::ConfirmRequest(question) => self.decline(question),
            BrainEvent::AxQuery(query) => self.list(query)?,
            _ => {}
        }
        Ok(())
    }

    /// The task is over. The brain forgets its lines and what it held too.
    fn rest(&mut self) {
        self.queue.clear();
        self.wake = None;
        self.stopping = false;
        self.let_go();
    }

    /// Nobody can be asked here while the agent works.
    fn decline(&mut self, question: &ConfirmRequest) {
        let reply = ConfirmReply {
            confirm_id: question.confirm_id.clone(),
            approved: false,
        };
        self.link.wire.tell(ev::CONFIRM_REPLY, &reply);
        let words = format!(
            "not allowed without your yes, which this program cannot ask for: {}",
            question.summary
        );
        self.words.push(words);
    }

    /// Does the lines of the queue, up to a `wait` that is not over.
    fn work(&mut self) -> Result<(), String> {
        while !self.queue.is_empty() {
            // The user goes first.
            if self.heed_the_user()? != Decision::Ignore || self.must_wait() {
                break;
            }
            if let Some(line) = self.queue.pop_front() {
                let done = self.carry_out(&line);
                self.report(line.cmd_id, done);
            }
        }
        Ok(())
    }

    fn report(&self, cmd_id: String, done: Result<(), String>) {
        let result = CommandResult {
            cmd_id,
            ok: done.is_ok(),
            at: self.link.wire.clock.now(),
            error: done.err(),
            observed: None,
        };
        let results = vec![result];
        self.link.wire.tell(ev::COMMAND_RESULTS, &CommandResults { results });
    }

    /// Esc twice stops the agent in every mode. Where both would use the same
    /// mouse and keyboard, any other use of them does too.
    fn heed_the_user(&mut self) -> Result<Decision, String> {
        let mut all = Decision::Ignore;
        for event in (self.user)()? {
            let works = !self.queue.is_empty() || !self.backends.input.held().is_empty();
            let decision = self.arbiter.observe(event, works && self.terms.mode == Mode::Drive);
            match decision {
                Decision::Ignore => {}
                Decision::Interrupt => self.stop(NackScope::UserInput),
                Decision::StopAll => self.stop(NackScope::Escape),
            }
            all = all.max(decision);
        }
        Ok(all)
    }

    fn stop(&mut self, scope: NackScope) {
        let released = self.let_go();
        let left = mem::take(&mut self.queue);
        self.wake = None;
        self.stopping = true;
        let stopped = InputNack {
            scope,
            cmd_ids: left.iter().map(|line| line.cmd_id.clone()).collect(),
            released,
        };
        self.link.wire.tell(ev::INPUT_NACK, &stopped);
        for line in left {
            self.report(line.cmd_id, Err(NotDone::BadCommand.saying("interrupted by the user")));
        }
    }

    /// What the agent holds down goes up. Returns what it was.
    fn let_go(&mut self) -> Vec<String> {
        if self.terms.mode.posts_nothing() {
            return vec![];
        }
        self.backends.input.let_go().unwrap_or_else(|why| {
            self.words.push(format!("could not let go of what it held: {why}"));
            vec![]
        })
    }
}

/// However it ends, nothing stays down.
impl Drop for Client {
    fn drop(&mut self) {
        self.let_go();
    }
}

impl Terms {
    fn greeting(&self) -> SessionCreate {
        let mut modes = vec![Mode::DryRun];
        if self.mode != Mode::DryRun {
            modes.push(self.mode);
        }
        SessionCreate {
            client: Some(self.client.clone()),
            modes,
            mode: self.mode,
            target_app: self.scope.app().map(String::from),
            // Its elements are listed only for an app the user picked.
            capabilities: self.scope.app().map(|_| CAPABILITIES.map(String::from).into()),
            drive_consent: (self.mode == Mode::Drive).then_some(true),
            capture: None,
            confirmations: None,
            platform: Some(self.platform),
            app_notes: None,
            ultra_fast: None,
        }
    }
}
