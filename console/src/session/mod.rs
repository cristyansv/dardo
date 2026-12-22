//! One session with the brain: it is shown the screen, and what it asks for
//! is done here, by the rules of the mode and of the app the user picked.
//!
//! It runs on one thread and never sleeps: a `wait` of the brain, a stop of
//! the user and the next picture are all heeded between two messages.

mod doing;
mod shown;
#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::mem;
use std::time::{Duration, Instant};

use freefall_picture::Picture;
use freefall_protocol::brain::{
    AxElement, AxResult, CommandResult, CommandResults, ConfirmReply, FrameMeta, InputNack, InputTextAppend, Platform,
    SessionCreate,
};
use freefall_protocol::{AxQuery, BrainEvent, CAPABILITIES, ConfirmRequest, Label, Mode, NackScope, WireCommand, ev};

use self::shown::Shown;
use crate::backend::Backends;
use crate::link::{Link, Over};
use crate::plan::Mapping;
use crate::privacy::{CapturePlan, CaptureScope, element_table, plan_capture};
use crate::safety::{Decision, InputArbiter, UserEvent};

/// How often the brain sees the screen while it works.
const PICTURE_EVERY: Duration = Duration::from_secs(1);

/// How often there is a look at it after something was done, until something
/// changes, and for how long: the brain waits for that, and no longer.
const LOOK_AGAIN: Duration = Duration::from_millis(100);
const PATIENCE: Duration = Duration::from_millis(1500);

/// Of the JPEG, out of 100: that of the program for the Mac.
const QUALITY: u8 = 70;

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

/// A picture as it is sent, what it is of, and when it was taken.
struct Look {
    plan: CapturePlan,
    captured: f64,
    picture: Picture,
}

/// What the user did with the mouse and the keyboard since it was last asked.
pub type UserMonitor = Box<dyn FnMut() -> Vec<UserEvent>>;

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
        link.wire.tell(ev::SESSION_CREATE, &terms.greeting(&backends));
        Client {
            terms,
            link,
            backends,
            user,
            arbiter: InputArbiter::default(),
            shown: Shown::default(),
            due: Instant::now(),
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
        let _ = (self.user)();
        self.arbiter = InputArbiter::default();
        self.stopping = false;
        self.show()?;
        let text = InputTextAppend {
            text: text.into(),
            replay: None,
            routine_only: None,
            spoken: None,
        };
        self.link.wire.tell(ev::INPUT_TEXT_APPEND, &text);
        Ok(())
    }

    /// Goes on with the session until the brain says something, and at most
    /// that long. An error ends the session.
    pub fn pump(&mut self, within: Duration) -> Result<Option<BrainEvent>, String> {
        self.heed_the_user();
        if self.due <= Instant::now() {
            self.show()?;
        }
        let first = self.wake.map_or(self.due, |wake| wake.min(self.due));
        self.hear(within.min(first.saturating_duration_since(Instant::now())))
    }

    /// What there is to tell the user since it was last asked: what was done,
    /// what was not and why, and what the agent says.
    pub fn words(&mut self) -> Vec<String> {
        mem::take(&mut self.words)
    }

    fn hear(&mut self, within: Duration) -> Result<Option<BrainEvent>, String> {
        match self.link.hear(within) {
            Ok(Some(text)) => {
                let event = BrainEvent::parse(&text)?;
                self.obey(&event)?;
                Ok(Some(event))
            }
            // Only now: a stop the brain has sent comes before the next line.
            Ok(None) => {
                self.work();
                Ok(None)
            }
            Err(Over) => {
                self.let_go();
                Err(self.link.why_over())
            }
        }
    }

    fn obey(&mut self, event: &BrainEvent) -> Result<(), String> {
        match event {
            BrainEvent::Commands(lines) => {
                self.queue.extend(lines.cmds.iter().cloned());
                self.work();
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
    fn work(&mut self) {
        while !self.queue.is_empty() {
            // The user goes first.
            if self.heed_the_user() != Decision::Ignore || self.must_wait() {
                return;
            }
            if let Some(line) = self.queue.pop_front() {
                let done = self.carry_out(&line);
                self.report(line.cmd_id, done);
            }
        }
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
    fn heed_the_user(&mut self) -> Decision {
        let mut all = Decision::Ignore;
        for event in (self.user)() {
            let works = !self.queue.is_empty() || !self.backends.input.held().is_empty();
            let decision = self.arbiter.observe(event, works && self.terms.mode == Mode::Drive);
            match decision {
                Decision::Ignore => {}
                Decision::Interrupt => self.stop(NackScope::UserInput),
                Decision::StopAll => self.stop(NackScope::Escape),
            }
            all = all.max(decision);
        }
        all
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
            self.report(line.cmd_id, Err("bad_command: interrupted by the user".into()));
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

    /// Shows the brain the screen, or the app it is bound to, as it is now.
    fn show(&mut self) -> Result<(), String> {
        let look = self.look()?;
        let is_new = look
            .as_ref()
            .is_some_and(|look| self.seen.as_ref() != Some(&look.picture));
        let waits = !is_new && self.expects.is_some_and(|end| Instant::now() < end);
        match look {
            // Nothing came of it yet.
            Some(_) if waits => {}
            Some(look) => self.send(look)?,
            None => self.say_it_is_hidden(),
        }
        if !waits {
            self.expects = None;
        }
        self.due = Instant::now() + if waits { LOOK_AGAIN } else { PICTURE_EVERY };
        Ok(())
    }

    fn send(&mut self, look: Look) -> Result<(), String> {
        self.hidden = false;
        let Look {
            plan,
            captured,
            picture,
        } = look;
        let [width, height] = [picture.width as u32, picture.height as u32];
        let mapping = Mapping {
            region: plan.region,
            frame: [width, height],
        };
        let number = self.shown.picture(mapping);
        let details = FrameMeta {
            seq: number.into(),
            width: Some(width),
            height: Some(height),
            display: Some(self.terms.scope.display()),
            scale: Some(f64::from(width) / plan.region[2]),
            changed_rect: None,
            region: plan.keep.is_some().then_some(plan.region),
            windows: plan.windows,
            captured: Some(captured),
        };
        self.link.wire.show(number, &picture.to_jpeg(QUALITY));
        self.link.wire.tell(ev::FRAME_META, &details);
        self.seen = Some(picture);
        if let Some(elements) = self.elements(mapping)?
            && let Some(news) = self.shown.table(elements)
        {
            self.link.wire.tell(ev::AX_ELEMENTS, &news);
        }
        Ok(())
    }

    fn say_it_is_hidden(&mut self) {
        if !mem::replace(&mut self.hidden, true) {
            let app = self.terms.scope.app().unwrap_or("the app");
            self.words
                .push(format!("nothing to show: {app} has no visible window on its display"));
        }
    }

    /// Something was done: the brain waits to see what comes of it.
    fn expect_a_change(&mut self) {
        self.due = Instant::now() + LOOK_AGAIN;
        self.expects = Some(Instant::now() + PATIENCE);
    }

    /// `None`: nothing of the app it is bound to is on the screen.
    fn look(&mut self) -> Result<Option<Look>, String> {
        let Terms { scope, max_width, .. } = &self.terms;
        let Backends { capture, probe, .. } = &mut self.backends;
        scope.check(probe.as_ref())?;
        // The user may have moved a display since the last one.
        capture.refresh();
        let display = scope.display();
        let bounds = capture.display_bounds(display).ok_or("the display is gone")?;
        let Some(plan) = plan_capture(scope, bounds, &capture.windows()) else {
            return Ok(None);
        };
        // Whatever was done before this moment is in the picture, and nothing
        // is done until it is taken.
        let captured = self.link.wire.clock.now();
        let Some(frame) = capture.grab(display, &plan)? else {
            return Ok(None);
        };
        if frame.owner != scope.binding() {
            return Err("a picture was not of the app you picked, so it was not sent".into());
        }
        scope.check(probe.as_ref())?;
        Ok(Some(Look {
            plan,
            captured,
            picture: frame.picture.shrunk(*max_width),
        }))
    }

    /// The elements of the app it is bound to, and of no other, in the pixels
    /// of a picture; whether there are more.
    fn elements(&mut self, picture: Mapping) -> Result<Option<(Vec<AxElement>, bool)>, String> {
        let Some(target) = self.terms.scope.binding() else {
            return Ok(None);
        };
        let tree = self.backends.ax.tree(target, &picture)?;
        Ok(Some(element_table(&tree, target, picture.frame)))
    }

    fn list(&mut self, query: &AxQuery) -> Result<(), String> {
        let picture = self.shown.last();
        let elements = match picture {
            Some(picture) => self.elements(picture)?,
            None => None,
        };
        let list = AxResult {
            query_id: query.query_id.clone(),
            app: self.terms.scope.app().map(String::from),
            frame: picture.filter(|_| elements.is_some()).map(|picture| picture.frame),
            elements: elements.map(|(rows, _)| rows).unwrap_or_default(),
            windows: None,
        };
        self.link.wire.tell(ev::AX_RESULT, &list);
        Ok(())
    }
}

/// However it ends, nothing stays down.
impl Drop for Client {
    fn drop(&mut self) {
        self.let_go();
    }
}

impl Terms {
    fn greeting(&self, backends: &Backends) -> SessionCreate {
        let mut displays = backends.capture.displays();
        // The brain takes the first for the one it works on until a picture
        // says which it is.
        if let Some(at) = displays.iter().position(|display| display.id == self.scope.display()) {
            displays[..=at].rotate_right(1);
        }
        let mut modes = vec![Mode::DryRun];
        if self.mode != Mode::DryRun {
            modes.push(self.mode);
        }
        let hands = match self.mode.posts_nothing() {
            true => "dry-run",
            false => backends.input.name(),
        };
        SessionCreate {
            client: Some(self.client.clone()),
            displays: Some(displays),
            modes,
            mode: self.mode,
            input_backend: Some(hands.into()),
            target_app: self.scope.app().map(String::from),
            // Its elements are listed only for an app the user picked.
            capabilities: self.scope.app().map(|_| CAPABILITIES.map(String::from).into()),
            drive_consent: (self.mode == Mode::Drive).then_some(true),
            capture: None,
            confirmations: None,
            platform: Some(self.platform),
            app_notes: None,
            owner_nonce: None,
            owner_proof: None,
        }
    }
}
