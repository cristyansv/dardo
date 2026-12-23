//! One app's session: what the app says, and what comes of it.

mod asked;
mod board;
mod calls;
mod client;
mod desk;
mod floor;
mod hands;
mod instant;
mod live;
mod memory;
mod planning;
mod refusal;
mod reported;
mod screen;
mod spoken;
mod talk;
mod terms;
#[cfg(test)]
pub mod testing;
#[cfg(test)]
mod tests;
mod tokens;
mod trace;
mod waiting;
mod wire;
mod workplace;

use std::convert::Infallible;
use std::future::pending;
use std::rc::Rc;

use freefall_data::{By, End};
use freefall_kernel::connection::Message;
use freefall_kernel::egress::hears_here;
use freefall_kernel::{Config, SessionClock};
use freefall_planner::Ids;
use freefall_protocol::brain::{
    ClientEvent, ClientState, Incoming, InputTextAppend, LiveStart, SessionCreate, Speaker, TaskId,
};
use freefall_protocol::media::{self, MediaKind};
use freefall_protocol::{Mode, NackScope, Origin, SessionCreated, ev};
use freefall_speech::{clean_transcript, early_enabled, is_cancel, is_stop};
use futures_util::future::join4;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use self::board::Ending;
use self::instant::Instant;
use self::live::LiveMode;
use self::planning::{Planning, Wanted};
use self::refusal::Refusal;
use self::talk::{About, Talk};
use self::terms::Terms;
use self::trace::{Came, Trace, WORDS};
use self::wire::Wire;
use self::workplace::Workplace;
use crate::secret::random_hex;
use crate::services::Services;

/// What the sessions of a brain share.
pub struct Shared {
    pub version: &'static str,
    pub config: Rc<Config>,
    pub services: Rc<dyn Services>,
    /// No task has the number of another one, not even of a session that is
    /// over.
    pub ids: Ids,
}

pub struct Session {
    place: Rc<Workplace>,
    planning: Rc<Planning>,
    live: Rc<LiveMode>,
    talk: Talk,
    wishes: UnboundedSender<Wish>,
}

/// Something to do for the user. A stop has to end before the next one
/// begins, so they wait for each other.
pub enum Wish {
    Text(InputTextAppend),
    /// What they said while they held the talk keys.
    Said(String),
    /// In that way.
    Stop(End),
    Rerun(TaskId),
    Close(TaskId, Ending),
    StartLive(LiveStart),
    StopLive,
}

impl Session {
    /// The app gets what is said to `out`, and [`Session::work`] what it
    /// wishes for.
    pub fn open(
        asked: SessionCreate,
        ours: bool,
        shared: &Shared,
        out: UnboundedSender<Message>,
    ) -> Result<(Session, UnboundedReceiver<Wish>), String> {
        let config = shared.config.clone();
        let terms = Terms::agree(asked, ours, &config)?;
        let clock = SessionClock::start();
        let wire = Rc::new(Wire::new(format!("s_{}", random_hex()?), clock, out));
        let created = SessionCreated {
            session: wire.session().into(),
            brain: format!("freefall/{}", shared.version),
            provider: Some(config.provider.clone()),
            decider: Some(config.decider.clone()),
            stt: Some(config.stt.clone()),
            voice_local: Some(hears_here(&config)),
        };
        wire.tell(ev::SESSION_CREATED, &created);
        wire.tell_label();
        let (wishes, inbox) = unbounded_channel();
        let spoken = wishes.clone();
        let said = Rc::new(move |words| {
            let _ = spoken.send(Wish::Said(words));
        });
        let (speech, early) = (shared.services.speech(), early_enabled(&config));
        let phrases = config.phrases.clone();
        let place = Workplace::new(config, shared.services.clone(), clock, terms, wire, shared.ids.clone());
        let place = Rc::new(place);
        let ordered = place.clone();
        let unread = Rc::new(move |ended, why: &str| {
            let came = Came::at(ordered.clock.at(ended));
            ordered.orders("", By::Voice, came).fails(why);
        });
        let talk = Talk::new(speech, phrases, early, place.client.clone(), said, unread);
        let planning = Rc::new(Planning::new(place.clone()));
        let session = Session {
            live: Rc::new(LiveMode::new(place.clone(), planning.clone())),
            talk,
            place,
            planning,
            wishes,
        };
        Ok((session, inbox))
    }

    /// What goes on for as long as the app is there.
    pub async fn work(&self, mut wishes: UnboundedReceiver<Wish>) -> Infallible {
        let fulfil = async {
            while let Some(wish) = wishes.recv().await {
                if let Err(refusal) = self.fulfil(wish).await {
                    self.place.error(refusal.code(), refusal.to_string());
                }
            }
        };
        let place = &self.place;
        let count = async {
            if place.terms.can("tokens") {
                tokens::tell(place.services.tokens(), &place.client.wire).await;
            }
        };
        join4(fulfil, place.board.follow(), self.planning.get_ready(), count).await;
        pending().await
    }

    /// The app is gone, or the brain ends.
    pub async fn close(&self) {
        self.live.stop();
        self.talk.cancel();
        self.place.floor.clear("the app is gone").await;
    }

    /// A text message from the app.
    pub fn read(&self, text: &str) {
        let done = Incoming::parse(text).and_then(|message| self.receive(message.event));
        self.note(done);
    }

    /// A screenshot, or what the microphone hears.
    pub fn take(&self, message: &[u8]) {
        let done = media::decode(message).and_then(|(kind, ts, seq, payload)| match kind {
            MediaKind::ScreenFrame => self.place.screen.show(ts, seq, payload),
            MediaKind::AudioIn => self.hear(payload),
            MediaKind::VoiceOut => Err("the voice of the agent goes to the app".into()),
        });
        self.note(done);
    }

    fn note(&self, done: Result<(), String>) {
        if let Err(why) = done {
            self.place.error("bad_event", why);
        }
    }

    fn hear(&self, sound: &[u8]) -> Result<(), String> {
        let (samples, rest) = sound.as_chunks::<2>();
        if !rest.is_empty() {
            self.talk.forget();
            return Err("invalid PCM16".into());
        }
        let samples = samples.iter().map(|sample| i16::from_le_bytes(*sample)).collect();
        if !self.live.hear(&samples) {
            self.talk.hear(&samples);
        }
        Ok(())
    }

    /// What the app reports counts at once: somebody may wait for it. What
    /// it wishes for waits its turn.
    fn receive(&self, event: ClientEvent) -> Result<(), String> {
        let place = &self.place;
        match event {
            ClientEvent::CommandResults(results) => place.client.ran(results),
            ClientEvent::ConfirmReply(reply) => place.client.confirmed(reply),
            ClientEvent::AxResult(list) => place.client.listed(list),
            ClientEvent::FrameMeta(details) => place.screen.describe(details),
            ClientEvent::DrawEvent(event) if place.client.closed(&event) => {}
            ClientEvent::DrawEvent(event) => self.planning.drawings_changed(&event),
            ClientEvent::MemorySet(memory) => self.planning.memory.set(&memory.text)?,
            ClientEvent::RecordSet(record) if place.terms.ours => place.services.record().keep(record.on),
            ClientEvent::RecordSet(_) => return Err("only the app of this program turns the record on".into()),
            ClientEvent::ClientState(state) => self.learn(state)?,
            // A client bound to one app sends that app's elements and no
            // others.
            ClientEvent::AxElements(table) if place.terms.target_app.is_some() => place.screen.list(table)?,
            ClientEvent::AxElements(_) => return Err("element tables need a client with a target app".into()),
            ClientEvent::InputAudioEnd(end) => self.talk.end(end.pointer),
            ClientEvent::SessionCreate(_) => return Err("this is a session already".into()),
            ClientEvent::InputTextAppend(text) => self.wish(Wish::Text(text)),
            ClientEvent::InputNack(stopped) => self.wish(Wish::Stop(match stopped.scope {
                NackScope::Escape => End::ByEsc,
                NackScope::UserInput => End::ByHand,
                NackScope::Permission => End::Stopped,
            })),
            ClientEvent::TaskActivate(task) => self.wish(Wish::Rerun(task.task_id)),
            ClientEvent::TaskDismiss(task) => self.wish(Wish::Close(task.task_id, Ending::Stopped)),
            ClientEvent::TaskFinish(task) => self.wish(Wish::Close(task.task_id, Ending::Done)),
            ClientEvent::LiveStart(live) => self.wish(Wish::StartLive(live)),
            ClientEvent::LiveStop => {
                self.talk.forget();
                self.wish(Wish::StopLive);
            }
        }
        Ok(())
    }

    fn wish(&self, wish: Wish) {
        // Nobody fulfils it any more once the session ends.
        let _ = self.wishes.send(wish);
    }

    fn learn(&self, state: ClientState) -> Result<(), String> {
        let terms = &self.place.terms;
        self.place.screen.held(state.frames_held.clone())?;
        if let Some(given) = state.drive_consent {
            terms.consent(given);
            if terms.mode() == Mode::Drive && terms.check(Mode::Drive).is_err() {
                terms.switch(Mode::DryRun)?;
                self.wish(Wish::Stop(End::Stopped));
            }
        }
        self.place.client.reported.update(self.place.clock.now(), state);
        Ok(())
    }

    async fn fulfil(&self, wish: Wish) -> Result<(), Refusal> {
        match wish {
            Wish::Text(text) => return self.answer(text).await,
            Wish::Said(words) => return self.answer_speech(&words).await,
            Wish::Stop(how) => self.stop(how).await,
            Wish::Rerun(task) => {
                let task = self.find(&task)?;
                if self.place.floor.is_busy() {
                    self.stop(End::ByHand).await;
                }
                let trace = self
                    .place
                    .orders(&self.planning.title(task), By::Again, Came::now(self.place.clock));
                let again = Wanted {
                    trace: trace.clone(),
                    ..Wanted::again(task)
                };
                trace.unless_begun(self.planning.start(again))?;
            }
            Wish::Close(task, how) => {
                let task = self.find(&task)?;
                if self.place.board.current() == Some(task) {
                    self.stop(End::ByHand).await;
                }
                self.place.board.close(task, how);
            }
            Wish::StartLive(live) => {
                self.talk.forget();
                self.live.start(live.provider, live.speak == Some(true));
            }
            Wish::StopLive => self.live.stop(),
        }
        Ok(())
    }

    /// Everything that works for the user ends. Live goes on listening.
    async fn stop(&self, how: End) {
        self.place.traces.stopped(how, &Trace::default());
        self.talk.cancel();
        self.live.halt();
        self.place.halt("the user stopped it").await;
    }

    async fn answer(&self, input: InputTextAppend) -> Result<(), Refusal> {
        // The app may recognize speech that the brain could not.
        if input.spoken == Some(true) {
            return self.answer_speech(&input.text).await;
        }
        let came = Came::now(self.place.clock);
        // An old task the user repeats may be in a model's words.
        let (origin, by) = match input.replay {
            Some(true) => (Origin::Model, By::Again),
            _ => (Origin::User, By::Typed),
        };
        if by == By::Typed && self.goes_to_the_work(&input.text, &self.about(), by, &came).await {
            return Ok(());
        }
        let trace = match by == By::Again && self.place.terms.mode() == Mode::DryRun {
            // They only want to see what it would do.
            true => Trace::default(),
            false => self.place.orders(&input.text, by, came),
        };
        self.begin(Wanted::new(input.text, origin), trace).await
    }

    async fn begin(&self, wanted: Wanted, trace: Trace) -> Result<(), Refusal> {
        let wanted = Wanted {
            trace: trace.clone(),
            ..wanted
        };
        trace.unless_begun(self.planning.begin(wanted).await)
    }

    /// What somebody can mean who says or types something now.
    fn about(&self) -> About {
        About {
            question: self.place.client.question(),
            was_busy: self.place.floor.is_busy() || self.live.is_at_work(),
            ..About::default()
        }
    }

    /// Whether the user said that to what is under way: a stop, an answer to a
    /// line that waits for them, or a yes or a no to whoever is at work. `about`:
    /// what was there when they began.
    async fn goes_to_the_work(&self, words: &str, about: &About, by: By, came: &Came) -> bool {
        let seen = about.question.as_ref();
        if !is_stop(words) {
            return self.place.client.hears(words, seen) || self.planning.overhears(words);
        }
        // To a line that waited for them it was a no, and that is all.
        let is_for_an_app = is_cancel(words) && seen.is_none();
        let cancel = is_for_an_app.then(|| Instant::cancels(words, about.was_busy, &self.place));
        let is_spoken = by == By::Voice;
        self.stop(if is_spoken { End::ByVoice } else { End::ByHand }).await;
        if let Some(cancel) = cancel.flatten() {
            self.planning.cancel(cancel, self.place.orders(words, by, came.clone()));
        }
        true
    }

    async fn answer_speech(&self, words: &str) -> Result<(), Refusal> {
        const NOTHING: &str = "No speech heard";
        const NOT_STARTED: &str = "Speech recognized. Task did not start.";
        // An app that recognizes speech by itself does not say when it began.
        let about = self.talk.about().unwrap_or_else(|| self.about());
        let clock = self.place.clock;
        let mut came = Came::at(about.ended.map_or(clock.now(), |ended| clock.at(ended)));
        came.marks(WORDS, clock.now());
        let words = clean_transcript(words);
        let is_answer = !words.is_empty() && self.goes_to_the_work(&words, &about, By::Voice, &came).await;
        // What waited has heard it, so the app may count down again.
        self.place.client.wire.talks(Speaker::User, false);
        if words.is_empty() {
            self.place.orders("", By::Voice, came).fails(NOTHING);
            self.place.error(talk::CODE, NOTHING);
        } else if !is_answer {
            let trace = self.place.orders(&words, By::Voice, came);
            let wanted = Wanted {
                pointer: about.pointer,
                ..Wanted::new(words.clone(), Origin::User)
            };
            match self.begin(wanted, trace).await {
                Err(Refusal::Bad(why)) => {
                    crate::log(&format!("push to talk: {NOT_STARTED} {why}"));
                    let text = Instant::read(&words, None, false, &self.place);
                    let told = text.map_or(NOT_STARTED.into(), |text| {
                        text.give_back(&self.place, NOT_STARTED.into())
                    });
                    self.place.error(talk::CODE, &told);
                }
                begun => return begun,
            }
        }
        Ok(())
    }

    /// A task on the list.
    fn find(&self, task: &TaskId) -> Result<u64, String> {
        let id = match task {
            TaskId::Int(id) => u64::try_from(*id).ok(),
            TaskId::Str(id) => id.parse().ok(),
        };
        id.filter(|id| self.place.board.describe(*id).is_some())
            .ok_or("unknown task".into())
    }
}
