//! The conversation: who talks, what is under way, and what breaks it off.

use std::cell::Cell;
use std::future::pending;
use std::mem::{replace, take};
use std::pin::pin;
use std::rc::Rc;
use std::time::Duration;

use freefall_gate::{Question, is_an_answer, stops_nothing};
use freefall_kernel::job::unless;
use freefall_kernel::online::Online;
use freefall_kernel::phrases::Phrases;
use freefall_kernel::speech::Samples;
use freefall_kernel::{Conversation, Job, ModelError, Recognizer, SpeechError};
use freefall_speech::{is_cancel, is_mute, is_stop};
use freefall_text::tongue::Tongue;
use tokio::sync::SetOnce;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::sleep;

use crate::desk::{Desk, NOT_UNDERSTOOD, News, Note, Order};
use crate::ears::{Ears, Heard};
use crate::finder::Finder;
use crate::mind::{HELD_BACK, Mind};
use crate::plan::still_on_it;
use crate::request::needs_screen;
use crate::targets::Targets;
use crate::tools::Tools;

/// An order that does no harm runs when the user is still silent so long after
/// its words were understood. That is less than it takes to be sure that they
/// have finished.
const SOON: Duration = Duration::from_millis(80);

/// What the model is told of words that broke off its work.
const INTERRUPTED: &str = "[Freefall note] Those words interrupted what you were doing. What they ask for in them \
                           comes on top of that, so do both, unless they change it or take it back. When you write a \
                           plan now, put a + before each part that they just added: plan \"part\" \"+part\". If they \
                           were not for you, carry on.";
/// And when parts of its list are left. What they are comes before that.
const MORE: &str =
    "If these words add something, write plan again with all that is left, and a + before each part that they add.";

/// What a conversation is made of.
pub struct Parts {
    /// It was told the [`crate::instructions`].
    pub model: Box<dyn Conversation>,
    /// Whether it can be reached.
    pub online: Online,
    pub speech: Rc<dyn Recognizer>,
    /// Where all that they say goes.
    pub phrases: Phrases,
    /// The user has finished after this much of it.
    pub silence: Duration,
    /// An order that does no harm runs as soon as its words are understood.
    pub ultra_fast: bool,
    pub finder: Finder,
}

/// A live conversation. It ends when this is dropped.
pub struct Live {
    input: UnboundedSender<Input>,
    is_at_work: Rc<Cell<bool>>,
    _talk: Job<()>,
}

enum Input {
    Sound(Samples),
    Stop,
}

impl Live {
    /// Fails when there is no model to talk to.
    pub async fn start(mut parts: Parts) -> Result<Live, ModelError> {
        parts.model.ready().await?;
        let (input, inbox) = unbounded_channel();
        let (news, notes) = unbounded_channel();
        let (desk, eyes) = (parts.finder.desk.clone(), parts.finder.eyes.clone());
        let asked = desk.clone();
        let is_dictation = move |words: &str| asked.is_dictation(words);
        let tools = Tools::new(desk.clone(), Targets::new(parts.finder), news);
        let is_at_work = Rc::<Cell<bool>>::default();
        let talk = Talk {
            sounds: Sounds {
                inbox,
                ears: Ears::new(parts.speech, parts.phrases, parts.silence, is_dictation),
            },
            notes,
            user: User::new(desk.clone()),
            // As many replies as it takes: the user hears and sees what goes on.
            mind: Mind::new(parts.model, tools, eyes, parts.online, usize::MAX),
            soon: if parts.ultra_fast { Duration::ZERO } else { SOON },
            is_at_work: is_at_work.clone(),
            desk,
        };
        Ok(Live {
            input,
            is_at_work,
            _talk: Job::spawn(talk.go_on()),
        })
    }

    /// What the microphone hears next, at [`RATE`](freefall_protocol::media::RATE).
    pub fn hear(&self, samples: Samples) {
        self.send(Input::Sound(samples));
    }

    /// The user stopped everything: what is under way ends here.
    pub fn stop(&self) {
        self.send(Input::Stop);
    }

    /// Something is under way, waits or was asked.
    pub fn is_at_work(&self) -> bool {
        self.is_at_work.get()
    }

    fn send(&self, input: Input) {
        // The conversation listens for as long as this exists.
        let _ = self.input.send(input);
    }
}

enum Event {
    Heard(Heard),
    Stop,
    Note(String),
}

struct Sounds {
    inbox: UnboundedReceiver<Input>,
    ears: Ears,
}

impl Sounds {
    /// Nothing is lost when this is dropped before it is ready.
    async fn next(&mut self) -> Event {
        loop {
            match unless(self.inbox.recv(), self.ears.next()).await {
                Err(Some(Input::Sound(samples))) => self.ears.feed(&samples),
                Err(Some(Input::Stop)) => return Event::Stop,
                Err(None) => pending().await,
                Ok(heard) => return Event::Heard(heard),
            }
        }
    }
}

/// What the user asks for. It may take them more than one breath: until something
/// came of it, what they say next is a part of it.
struct Request {
    words: String,
    /// It is about what was under way, or was asked.
    goes_on: bool,
    /// They began it while the model was at work: what it is told then.
    interrupted: Option<&'static str>,
}

/// The user, as far as the microphone tells.
struct User {
    desk: Rc<dyn Desk>,
    talking: bool,
    /// They said something, or only made a noise, and nobody is through with
    /// that.
    waits: bool,
    /// Until now; they may go on.
    said: Result<String, SpeechError>,
    /// They had finished, and began to talk again before anything came of it.
    unanswered: Option<Request>,
    /// They began to talk while the model was at work: what it is told then.
    interrupted: Option<&'static str>,
    /// What they said is about what was under way, or was asked.
    goes_on: bool,
    /// The line that waited for them when they began to talk.
    asked: Option<Question>,
    /// What they said, or only a noise, is for that line and not for the model.
    answer: Option<String>,
}

impl User {
    fn new(desk: Rc<dyn Desk>) -> User {
        User {
            desk,
            talking: false,
            waits: false,
            said: Ok(String::new()),
            unanswered: None,
            interrupted: None,
            goes_on: false,
            asked: None,
            answer: None,
        }
    }

    /// `goes_on`: about what is under way, or was asked.
    fn talks(&mut self, goes_on: bool) {
        if !replace(&mut self.talking, true) {
            self.waits = true;
            (self.said, self.asked) = (Ok(String::new()), self.desk.question());
            if !goes_on {
                self.desk.begins();
            }
            self.desk.tell(News::Talking(true));
        }
    }

    /// It is for the model, and answers no question about a line.
    fn pauses(&mut self, said: Result<String, SpeechError>) {
        (self.said, self.answer) = (said, None);
        self.show_words(false);
    }

    /// `tongue`: what they are told in.
    fn finishes(&mut self, tongue: Tongue) {
        (self.talking, self.interrupted) = (false, None);
        self.desk.tell(News::Talking(false));
        let (asked, answer) = (self.asked.take(), self.answer.take());
        if let Some(words) = answer {
            self.desk.answer(&words, asked.as_ref());
            if !words.is_empty() {
                let still_waits = asked.is_some() && self.desk.question() == asked;
                let again = still_waits.then(|| News::Says(yes_or_no(&words, tongue)));
                self.desk.tell(News::Answered(words));
                again.into_iter().for_each(|again| self.desk.tell(again));
            }
            return;
        }
        self.show_words(true);
        if let Err(problem) = &self.said {
            let problem = problem.to_string();
            self.desk.note(Note::NotHeard(&problem));
            self.desk.tell(News::Says(problem));
        }
        // What the model hears is no yes to the line of a job, so it does not go
        // by itself any more. A stop ends all.
        let goes = self.desk.question().is_some_and(|line| line.by_itself);
        if goes && !is_stop(self.words()) {
            self.desk.answer(self.said.as_deref().unwrap_or(NOT_UNDERSTOOD), None);
        }
    }

    /// What they said so far is for nobody.
    fn takes_back(&mut self, tongue: Tongue) {
        (self.said, self.answer) = (Ok(String::new()), None);
        if self.talking {
            self.finishes(tongue);
        }
    }

    /// Nothing is under way any more.
    fn rests(&mut self) {
        if !self.talking && take(&mut self.waits) {
            self.desk.tell(News::Through);
        }
    }

    fn words(&self) -> &str {
        self.said.as_deref().unwrap_or_default()
    }

    /// All that they ask for, as far as anybody knows.
    fn request(&self) -> Request {
        match &self.unanswered {
            None => Request {
                words: self.words().into(),
                goes_on: self.goes_on,
                interrupted: self.interrupted,
            },
            Some(first) => Request {
                words: format!("{} {}", first.words, self.words()).trim_end().into(),
                ..*first
            },
        }
    }

    fn show_words(&self, complete: bool) {
        let (words, goes_on) = (self.words().to_owned(), self.goes_on);
        if !words.is_empty() {
            self.desk.tell(News::Heard {
                words,
                complete,
                goes_on,
            });
        }
    }

    /// Whether that may be all they say to what they were asked. A cough is no
    /// answer, and takes nothing back. Nor does a word that was not understood:
    /// "sí" alone can come out as "Step.".
    fn answers(&mut self, said: &Result<String, SpeechError>, is_answer: impl Fn(&str) -> bool) -> bool {
        let is_lost = |words: &str| {
            let waits = self.asked.as_ref().is_some_and(|line| !line.by_itself);
            waits && is_a_word_for_nobody(words) && self.desk.order(words).is_none()
        };
        let says = said.as_ref().ok();
        let says = says.filter(|words| words.is_empty() || is_answer(words) || is_lost(words));
        self.answer = says.filter(|_| self.asked.is_some()).cloned();
        self.answer.is_some()
    }
}

/// One alone that answers nothing and asks for nothing.
fn is_a_word_for_nobody(words: &str) -> bool {
    let is_one = words.split_whitespace().nth(1).is_none() && !words.contains(char::is_numeric);
    is_one && !is_an_answer(words) && !is_stop(words) && !is_mute(words)
}

/// What is asked still waits after that.
fn yes_or_no(words: &str, tongue: Tongue) -> String {
    let heard = tongue.quote(words.trim_matches(|c: char| !c.is_alphanumeric()));
    let (i_heard, which) = (["I heard", "He oído"], ["Yes or no?", "¿Sí o no?"]);
    format!("{} {heard}. {}", tongue.pick(i_heard), tongue.pick(which))
}

/// Something for the model to answer, unless it is an `order` that needs none.
struct Task {
    order: Option<Order>,
    /// Nobody asked for it when it is about a job that ended.
    request: Option<Request>,
    /// With the screen from the start.
    look: bool,
    /// Set when the user has finished talking. The model may begin before, to
    /// save time, but nothing it wants is done or shown.
    sure: SetOnce<()>,
}

impl Task {
    /// Nobody has to finish talking first. When an `order` does not do it, the
    /// model looks at what it left.
    fn at_once(order: Option<Order>) -> Task {
        Task {
            look: order.is_some(),
            order,
            request: None,
            sure: SetOnce::new_with(Some(())),
        }
    }
}

struct Talk {
    sounds: Sounds,
    /// How the things ended that the model had started.
    notes: UnboundedReceiver<String>,
    user: User,
    mind: Mind,
    /// How long they are silent after a harmless order before it runs.
    soon: Duration,
    /// For whoever types something beside the conversation.
    is_at_work: Rc<Cell<bool>>,
    desk: Rc<dyn Desk>,
}

impl Talk {
    async fn go_on(mut self) {
        let mut next = None;
        loop {
            let event = match next.take() {
                Some(event) => event,
                None => self.rest().await,
            };
            if let Some(task) = self.react(event).await {
                self.is_at_work.set(true);
                next = self.answer(task).await;
            }
            self.is_at_work.set(self.goes_on());
        }
    }

    async fn rest(&mut self) -> Event {
        self.user.rests();
        let note = async {
            if self.user.talking {
                pending::<()>().await;
            }
            match self.notes.recv().await {
                Some(note) => Event::Note(note),
                None => pending().await,
            }
        };
        match unless(self.sounds.next(), unless(note, self.mind.rest(self.user.talking))).await {
            Err(event) | Ok(Err(event)) => event,
        }
    }

    /// Nothing is under way. The answer is what to do now.
    async fn react(&mut self, event: Event) -> Option<Task> {
        match event {
            Event::Heard(Heard::Talking) => self.user.talks(self.goes_on()),
            Event::Heard(Heard::Paused(said)) => {
                // A job asks. What the model asked itself comes first.
                let asks = self
                    .desk
                    .question()
                    .filter(|asks| self.user.asked.as_ref() == Some(asks));
                let is_answer = |words: &str| {
                    let is_for_it = asks
                        .as_ref()
                        .is_some_and(|line| line.reply(words, asks.as_ref()).is_some());
                    stops_nothing(words) || is_for_it && !is_stop(words) && !is_mute(words)
                };
                if !self.goes_on() && self.user.answers(&said, is_answer) {
                    return None;
                }
                self.user.goes_on = self.goes_on();
                self.desk.note(Note::Silent(self.sounds.ears.quiet_since));
                self.user.pauses(said);
                return self.words();
            }
            Event::Heard(Heard::Done) => {
                let (was_asked, was_busy) = (self.user.asked.is_some(), self.goes_on());
                self.user.finishes(self.mind.tongue);
                let words = self.user.words().to_owned();
                if is_stop(&words) {
                    // To a line that waited for them it was a no, and that is all.
                    let is_for_an_app = is_cancel(&words) && !was_asked;
                    let order = is_for_an_app.then(|| self.desk.cancel(&words, was_busy));
                    self.stop(&format!("[the user said] {words}\n"));
                    self.desk.stop().await;
                    let order = order.flatten()?;
                    self.mind.tools.serves_the_user(true);
                    return Some(Task::at_once(Some(order)));
                }
                self.gives_up();
                if is_mute(&words) {
                    self.desk.tell(News::Muted);
                }
            }
            Event::Stop => {
                self.sounds.ears.forget();
                self.user.takes_back(self.mind.tongue);
                self.stop("");
            }
            Event::Note(note) => {
                self.mind.tools.serves_the_user(false);
                self.mind.history.tell(format!("[Freefall note] {note}"));
                return Some(Task::at_once(None));
            }
        }
        None
    }

    /// Nothing comes of what they had asked for. They may come back to it.
    fn gives_up(&mut self) {
        if let Some(Request { words, .. }) = self.user.unanswered.take() {
            self.mind.history.tell(format!("[the user said] {words}"));
        }
    }

    /// The user stopped everything, and what was under way is broken off.
    fn stop(&mut self, said: &str) {
        self.gives_up();
        self.mind.let_go();
        // What ended before is still worth knowing, and no reason to go on.
        while let Ok(note) = self.notes.try_recv() {
            self.mind.history.tell(format!("[Freefall note] {note}"));
        }
        let note = format!("{said}[Freefall note] Everything was stopped.");
        self.mind.history.tell(note);
    }

    /// "The next one" can be about what is under way, waits or was asked.
    fn goes_on(&self) -> bool {
        let User {
            unanswered,
            interrupted,
            ..
        } = &self.user;
        unanswered.is_some() || interrupted.is_some() || self.mind.waits() || self.mind.asks
    }

    /// What the words so far ask for.
    fn words(&mut self) -> Option<Task> {
        let (said, request) = (self.user.words(), self.user.request());
        let waits = self.mind.waits();
        let is_for_it = !request.words.is_empty() || request.interrupted.is_some() || waits;
        if is_stop(said) || is_mute(said) || !is_for_it {
            return None;
        }
        let Request {
            words,
            goes_on,
            interrupted,
        } = &request;
        if self.desk.is_unfinished(words) {
            self.sounds.ears.wait();
        }
        // What needs no model does not wait with the rest.
        let order = if *goes_on && !waits {
            None
        } else {
            self.desk.order(words)
        };
        let history = &mut self.mind.history;
        history.suppose();
        if words.is_empty() {
            // The model decides whether to pick up what it was doing.
            history.tell("[Freefall note] A noise interrupted you; no words were heard.");
        } else {
            self.mind.tools.serves_the_user(true);
            self.mind.tongue.hears(words);
            history.tell(format!("[the user said] {words}"));
            interrupted.iter().for_each(|note| history.tell(*note));
            let left = self.mind.tools.left();
            if !left.is_empty() {
                history.tell(format!("[Freefall note] {} {MORE}", still_on_it(&left)));
            }
        }
        Some(Task {
            look: *goes_on || order.is_some() || needs_screen(words),
            order,
            request: Some(request),
            sure: SetOnce::new(),
        })
    }

    /// Until it is done, or something breaks it off: then that comes next.
    async fn answer(&mut self, task: Task) -> Option<Event> {
        let mut asks = false;
        let (gives_time, tongue) = (self.mind.gives_time.clone(), self.mind.tongue);
        // It may be set when the last answer was broken off.
        gives_time.set(false);
        // They began to talk while they had time to look. Nothing goes on until
        // it is known whether that was only a noise.
        let mut holds = false;
        let event = {
            let is_harmless = task.order.as_ref().is_some_and(|order| order.is_harmless);
            let mut soon = pin!(sleep(self.soon));
            let begins = |request: &&Request| task.order.is_none() && !request.goes_on;
            let words = task.request.as_ref().filter(begins);
            let words = words.map(|request| request.words.as_str());
            let mut work = pin!(self.mind.carry_out(task.order, words, task.look, &task.sure));
            loop {
                let says_it_all = async {
                    match is_harmless && !task.sure.initialized() {
                        true => soon.as_mut().await,
                        false => pending().await,
                    }
                };
                let result = async {
                    if holds {
                        pending::<()>().await;
                    }
                    work.as_mut().await
                };
                let next = unless(self.sounds.next(), unless(says_it_all, result)).await;
                let next = match next {
                    Ok(Ok(problem)) => {
                        problem.into_iter().for_each(|news| self.desk.tell(news));
                        break None;
                    }
                    Ok(Err(())) => {
                        self.sounds.ears.finish();
                        Event::Heard(Heard::Done)
                    }
                    Err(event) => event,
                };
                let goes_on = match &next {
                    Event::Heard(Heard::Done) => {
                        self.user.finishes(tongue);
                        // It is already when they only answered a question.
                        let _ = task.sure.set(());
                        true
                    }
                    Event::Heard(Heard::Talking) => {
                        self.user.talks(true);
                        holds = gives_time.get();
                        self.sounds.ears.is_patient = holds;
                        holds || self.user.asked.is_some()
                    }
                    Event::Heard(Heard::Paused(said)) => {
                        let was_noise = take(&mut holds) && said.as_ref().is_ok_and(String::is_empty);
                        // A no is for the model, too: it may be about the rest of it.
                        self.user.answers(said, stops_nothing) || was_noise
                    }
                    Event::Stop | Event::Note(_) => false,
                };
                if !goes_on {
                    asks = self.desk.question().is_some();
                    break Some(next);
                }
            }
        };
        self.sounds.ears.is_patient = false;
        let (sure, talks) = (task.sure.initialized(), matches!(event, Some(Event::Heard(_))));
        if !sure || talks && task.request.is_some() && self.mind.did_nothing() {
            // What they say next is a part of it.
            self.mind.take_back();
            if sure {
                self.user.unanswered = task.request;
            }
            return event;
        }
        self.user.unanswered = None;
        // It can be a job that asks.
        let was_waiting = asks && self.mind.was_acting();
        match event {
            None => {}
            Some(Event::Stop) => self.mind.break_off("not run: the user stopped it", was_waiting),
            Some(_) => {
                let (why, note) = match was_waiting {
                    true => (
                        "not run: the user was asked about it, and said something else",
                        HELD_BACK,
                    ),
                    false => ("not run: the user started talking over you", INTERRUPTED),
                };
                if was_waiting {
                    self.desk.tell(News::HeldBack);
                }
                // Nothing was under way while it only waited.
                if !self.mind.waits() {
                    self.user.interrupted = Some(note);
                }
                self.mind.break_off(why, was_waiting);
            }
        }
        self.mind.history.settle();
        event
    }
}

#[cfg(test)]
mod tests {
    use freefall_gate::Reply as Says;
    use freefall_kernel::online::OFFLINE;
    use freefall_kernel::testing::{Reply, ScriptedModel, ScriptedRecognizer};
    use tokio::task::LocalSet;

    use super::*;
    use crate::desk::Ordered;
    use crate::failure::Failure;
    use crate::history::LATE;
    use crate::mind::{SLOW, WAITED};
    use crate::plan::{Plan, plan};
    use crate::testing::{World, quiet, speech};

    const PRESS: &str = "press tab\nDONE All set.";

    struct Call {
        world: World,
        model: Rc<ScriptedModel>,
        phrases: Phrases,
        live: Live,
    }

    impl Call {
        /// A conversation in which the user says `words`, one after another,
        /// and the model answers `replies`.
        async fn start<R: Into<Reply>>(
            words: impl IntoIterator<Item = Result<String, SpeechError>>,
            replies: impl IntoIterator<Item = R>,
        ) -> Call {
            Call::with(ScriptedRecognizer::new(words), replies).await
        }

        async fn with<R: Into<Reply>>(speech: Rc<ScriptedRecognizer>, replies: impl IntoIterator<Item = R>) -> Call {
            Call::of(speech, replies, false).await
        }

        async fn of<R: Into<Reply>>(
            speech: Rc<ScriptedRecognizer>,
            replies: impl IntoIterator<Item = R>,
            ultra_fast: bool,
        ) -> Call {
            let world = World::new();
            let model = ScriptedModel::new(replies);
            let phrases = Phrases::default();
            let parts = Parts {
                model: Box::new(model.clone()),
                online: world.online.clone(),
                speech,
                phrases: phrases.clone(),
                silence: Duration::from_millis(500),
                ultra_fast,
                finder: world.finder(),
            };
            let live = Live::start(parts).await.unwrap();
            Call {
                world,
                model,
                phrases,
                live,
            }
        }

        /// Sound as it comes from a microphone, 20 ms at a time.
        async fn hear(&self, sound: Vec<i16>) {
            for chunk in sound.chunks(480) {
                self.live.hear(chunk.into());
                sleep(Duration::from_millis(20)).await;
            }
        }

        /// One thing said, and the silence after it. The screen is another one
        /// than the time before.
        async fn say(&self) {
            self.hear(speech(300)).await;
            self.world.show_another();
            self.hear(speech(300)).await;
            self.hear(quiet(700)).await;
        }

        /// For good, as far as anybody knows.
        async fn loses_internet(&self) {
            self.world.online.set(false);
            self.hear(quiet(2000)).await;
        }

        fn lines(&self) -> Vec<String> {
            self.world.desk.lines.borrow().clone()
        }

        fn news(&self) -> Vec<News> {
            self.world.desk.news.take()
        }
    }

    fn ok(words: &[&str]) -> Vec<Result<String, SpeechError>> {
        words.iter().map(|words| Ok(words.to_string())).collect()
    }

    fn heard(words: &str, complete: bool) -> News {
        News::Heard {
            words: words.into(),
            complete,
            goes_on: false,
        }
    }

    fn says(words: &str) -> News {
        News::Says(words.into())
    }

    #[tokio::test(start_paused = true)]
    async fn an_order_is_done_as_soon_as_the_user_has_finished() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["go to the next one"]), [PRESS]).await;
                call.hear(speech(600)).await;
                call.hear(quiet(300)).await;
                // The model has answered already.
                assert_eq!((call.model.turns(), call.lines().len()), (1, 0));
                assert_eq!(call.news(), [News::Talking(true), heard("go to the next one", false)]);
                call.hear(quiet(220)).await;
                assert_eq!(call.lines(), ["press tab"]);
                assert_eq!(
                    call.news(),
                    [
                        News::Talking(false),
                        heard("go to the next one", true),
                        says("All set.")
                    ]
                );
                assert_eq!(call.model.turns(), 1);
                assert!(
                    call.model
                        .prompt(0)
                        .starts_with("[the user said] go to the next one\n\n[A screenshot")
                );
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_order_that_says_it_all_needs_no_model() {
        LocalSet::new()
            .run_until(async {
                let said = ok(&["next song", "louder", "louder", "and what plays now"]);
                let call = Call::start(said, ["A song."]).await;
                let done = |line: &str| Ordered::Done(format!("{line} (ok)"));
                let no = Ordered::Failed("Another app has the keys.".into());
                let orders = [done("press nexttrack"), done("press volumeup"), no.clone()];
                call.world.desk.orders.borrow_mut().extend(orders);
                call.hear(speech(600)).await;
                call.hear(quiet(400)).await;
                assert_eq!(call.world.desk.ordered.take(), [""; 0], "they may go on");
                call.hear(quiet(300)).await;
                assert_eq!(call.world.desk.ordered.take(), ["next song"]);
                call.say().await;
                call.say().await;
                assert_eq!(call.news().last(), Some(&says("Another app has the keys.")));
                assert_eq!(call.model.turns(), 0);
                call.say().await;
                let told = call.model.prompt(0);
                for note in [
                    "[the user said] next song\n\n[user]\n[Freefall note] That is done: press nexttrack (ok).",
                    "[Freefall note] That did not work: Another app has the keys.",
                ] {
                    assert!(told.contains(note), "{told}");
                }
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn tells_when_they_fell_silent_and_what_came_of_an_order() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["next song"]), [""; 0]).await;
                let done = Ordered::Done("press nexttrack (ok)".into());
                call.world.desk.orders.borrow_mut().push_back(done);
                call.say().await;
                assert_eq!(
                    call.world.desk.notes.take(),
                    ["silent for 120 ms", "Ordered(Done(\"press nexttrack (ok)\"))"]
                );
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn whoever_records_it_gets_what_was_understood() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["next song", "what plays"]), ["A song."]).await;
                let mut phrases = call.phrases.follow();
                call.world.desk.is_harmless.set(true);
                let done = Ordered::Done("press nexttrack (ok)".into());
                call.world.desk.orders.borrow_mut().push_back(done);
                call.say().await;
                call.say().await;
                for words in ["next song", "what plays"] {
                    assert_eq!(phrases.try_recv().unwrap().words.unwrap(), words);
                }
                assert!(phrases.try_recv().is_err());
            })
            .await;
    }

    /// After how many milliseconds of silence an order is carried out.
    async fn waits_for(ultra_fast: bool, is_harmless: bool) -> u32 {
        let call = Call::of(ScriptedRecognizer::new(ok(&["louder"])), ["SILENT"; 0], ultra_fast).await;
        call.world.desk.is_harmless.set(is_harmless);
        let done = Ordered::Done("press volumeup (ok)".into());
        call.world.desk.orders.borrow_mut().push_back(done);
        call.hear(speech(600)).await;
        let mut waited = 0;
        while call.world.desk.ordered.borrow().is_empty() {
            call.hear(quiet(20)).await;
            waited += 20;
        }
        waited
    }

    #[tokio::test(start_paused = true)]
    async fn ultra_fast_a_harmless_order_waits_for_none_of_it() {
        let waited = async {
            [
                waits_for(false, true).await,
                waits_for(true, true).await,
                waits_for(true, false).await,
            ]
        };
        assert_eq!(LocalSet::new().run_until(waited).await, [200, 120, 500]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_harmless_order_waits_for_less_silence() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["louder", "but only a bit"]), ["SILENT"]).await;
                call.world.desk.is_harmless.set(true);
                let done = Ordered::Done("press volumeup (ok)".into());
                call.world.desk.orders.borrow_mut().push_back(done);
                call.hear(speech(600)).await;
                call.hear(quiet(180)).await;
                assert_eq!(call.world.desk.ordered.take(), [""; 0]);
                call.hear(quiet(60)).await;
                assert_eq!(call.world.desk.ordered.take(), ["louder"]);
                let news = [
                    News::Talking(true),
                    heard("louder", false),
                    News::Talking(false),
                    heard("louder", true),
                ];
                assert_eq!(call.news(), news);
                call.say().await;
                let told = call.model.prompt(0);
                assert!(
                    told.contains("[the user said] but only a bit\n\n[No screenshot"),
                    "{told}"
                );
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn what_a_request_begins_with_runs_once_they_have_finished() {
        LocalSet::new()
            .run_until(async {
                let said = ok(&["open Safari and find a flight", "open Safari and find a hotel"]);
                let slow = Reply {
                    before_first: Duration::from_secs(3),
                    ..Reply::from("press cmd+l\nDONE")
                };
                let call = Call::start(said, [slow, Reply::from("DONE")]).await;
                call.world.desk.first.replace(Some("open \"Safari\"".into()));
                call.hear(speech(600)).await;
                call.hear(quiet(400)).await;
                assert_eq!((call.model.turns(), call.lines().len()), (1, 0), "they may go on");
                call.hear(quiet(200)).await;
                assert_eq!(call.lines(), ["open \"Safari\""]);
                // Now it goes on from that, and what is to be done is for the model.
                call.say().await;
                assert_eq!(call.lines(), ["open \"Safari\""]);
                let told = call.model.prompt(1);
                assert!(
                    told.starts_with("[what came of your commands]\nopen \"Safari\" (ok)\n\n[the user said] open"),
                    "{told}"
                );
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn it_tells_when_it_is_through_with_what_they_said() {
        LocalSet::new()
            .run_until(async {
                for (words, replies) in [
                    ("they talk to somebody else", ["SILENT"]),
                    ("go to the next one", [PRESS]),
                    ("next song", ["DONE"]),
                    ("stop", ["DONE"]),
                    // Only a noise.
                    ("", ["DONE"]),
                ] {
                    let call = Call::start(ok(&[words]), replies).await;
                    let through = &call.world.desk.through;
                    call.hear(speech(600)).await;
                    call.hear(quiet(400)).await;
                    assert_eq!(through.get(), 0, "{words}: they may go on");
                    call.hear(quiet(600)).await;
                    assert_eq!(through.get(), 1, "{words}");
                    call.hear(quiet(5000)).await;
                    assert_eq!(through.get(), 1, "{words}: once");
                }
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn it_is_not_through_while_it_works_or_they_talk_on() {
        LocalSet::new()
            .run_until(async {
                let words = ok(&["fill in the form", "wait, not that one"]);
                let call = Call::start(words, [PRESS, "All right."]).await;
                let desk = &call.world.desk;
                desk.takes.set(Duration::from_secs(9));
                call.say().await;
                assert!(desk.is_acting() && desk.through.get() == 0);
                call.hear(speech(600)).await;
                assert!(!desk.is_acting() && desk.through.get() == 0);
                call.hear(quiet(700)).await;
                assert_eq!(desk.through.get(), 1, "with both");
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn what_only_sounds_like_an_order_is_for_the_model() {
        LocalSet::new()
            .run_until(async {
                let unknown = |tried: Option<&str>| Ordered::Unknown {
                    why: "nothing by that name".into(),
                    tried: tried.map(String::from),
                };
                let said = ok(&["open the internet", "the Ana tab", "next song no, the one before"]);
                let call = Call::start(said, ["DONE", "DONE Which of the two?", "DONE It plays."]).await;
                // It chooses among what there is.
                let tried = "tab \"Ana\" (error: no_tab: Mail: \"Anna\", \"Hannah\")";
                for (n, tried, told) in [
                    (0, None, "[the user said] open the internet\n\n[A screenshot".into()),
                    (
                        1,
                        Some(tried),
                        format!(
                            "[the user said] the Ana tab\n\n[Freefall note] That did not work: {tried}\n\n[A screenshot"
                        ),
                    ),
                ] {
                    call.world.desk.orders.borrow_mut().push_back(unknown(tried));
                    call.say().await;
                    let prompt = call.model.prompt(n);
                    assert!(prompt.starts_with(&told), "{prompt}");
                }
                // It asked, so what they say now is an answer.
                call.world.desk.orders.borrow_mut().push_back(unknown(None));
                call.say().await;
                assert_eq!(call.world.desk.orders.borrow().len(), 1);
                assert_eq!(call.model.turns(), 3);
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn words_after_a_pause_change_the_order() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["delete", "delete no, copy the text"]), [PRESS, "Copied."]).await;
                call.hear(speech(600)).await;
                call.hear(quiet(400)).await;
                assert_eq!(call.model.turns(), 1);
                call.say().await;
                assert!(call.lines().is_empty(), "what was said first never ran");
                assert_eq!(call.model.turns(), 2);
                let told = call.model.prompt(1);
                assert!(told.starts_with("[Freefall note] The user was still talking"), "{told}");
                assert!(told.contains("nothing has run for it"), "{told}");
                assert!(
                    told.contains("[the user said] delete no, copy the text\n\n[A screenshot"),
                    "{told}"
                );
                assert_eq!(call.news().last(), Some(&says("Copied.")));
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_dictation_of_fifty_seconds_is_one_request() {
        LocalSet::new()
            .run_until(async {
                let parts = ok(&["type one two three", "one two three four five", "three four five six"]);
                let call = Call::start(parts, [PRESS]).await;
                call.hear(speech(50_000)).await;
                assert_eq!((call.model.turns(), call.news()), (0, vec![News::Talking(true)]));
                call.hear(quiet(700)).await;
                let told = call.model.prompt(0);
                assert!(
                    told.starts_with("[the user said] type one two three four five six\n\n"),
                    "{told}"
                );
                assert_eq!((call.model.turns(), call.lines()), (1, vec!["press tab".to_owned()]));
            })
            .await;
    }

    /// It is one of its own, and complete. But the voice goes on, so the model
    /// is asked only when it stops: "delete it" may be "delete it tomorrow".
    #[tokio::test(start_paused = true)]
    async fn any_other_talk_is_a_request_after_twenty_seconds() {
        LocalSet::new()
            .run_until(async {
                let speech_to_text = ScriptedRecognizer::new(ok(&["open the mail", "and close it"]));
                speech_to_text.delay.set(Duration::from_millis(500));
                let call = Call::with(speech_to_text, [PRESS]).await;
                call.hear(speech(20_400)).await;
                assert_eq!(call.news(), [News::Talking(true)]);
                call.hear(speech(200)).await;
                assert_eq!(
                    call.news(),
                    [
                        heard("open the mail", false),
                        News::Talking(false),
                        heard("open the mail", true),
                        News::Talking(true)
                    ]
                );
                call.hear(speech(5000)).await;
                assert_eq!(call.model.turns(), 0);
                call.hear(quiet(1200)).await;
                let told = call.model.prompt(0);
                assert!(told.contains("[the user said] open the mail and close it\n"), "{told}");
                assert_eq!(call.lines(), ["press tab"]);
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn who_looks_for_a_word_in_the_middle_is_not_cut_off() {
        LocalSet::new()
            .run_until(async {
                let (start, all) = ("go to the", "go to the next one");
                let call = Call::start(ok(&[start, all, start]), [PRESS, PRESS, PRESS]).await;
                call.hear(speech(600)).await;
                call.hear(quiet(1500)).await;
                assert_eq!(call.news(), [News::Talking(true), heard(start, false)]);
                call.say().await;
                assert_eq!(call.lines(), ["press tab"]);
                assert!(
                    call.model
                        .prompt(1)
                        .contains(&format!("[the user said] {all}\n\n[A screenshot"))
                );
                // They do not find it.
                call.hear(speech(600)).await;
                call.hear(quiet(1900)).await;
                assert_eq!(call.lines().len(), 1);
                call.hear(quiet(200)).await;
                assert_eq!(call.lines().len(), 2);
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn talking_stops_the_work_and_the_model_hears_of_it() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(
                    ok(&["fill in the form", "wait, not that one", "fine"]),
                    ["press tab\npress enter\nDONE", "All right.", "SILENT"],
                )
                .await;
                call.world.desk.takes.set(Duration::from_secs(9));
                call.say().await;
                assert!(call.world.desk.is_acting());
                call.hear(speech(200)).await;
                assert!(!call.world.desk.is_acting(), "it stops while they talk, not after");
                call.hear(speech(400)).await;
                call.hear(quiet(700)).await;
                let told = call.model.prompt(1);
                assert!(told.contains("press tab (broken off: it may be done"), "{told}");
                assert!(told.contains("press enter (not run: the user started talking over you)"));
                assert!(told.contains("[the user said] wait, not that one\n\n[Freefall note] Those words interrupted"));
                assert!(told.contains("[The screen still looks"), "{told}");
                // Nothing was under way the next time.
                call.say().await;
                assert!(
                    call.model
                        .prompt(2)
                        .starts_with("[the user said] fine\n\n[No screenshot")
                );
            })
            .await;
    }

    /// What it was at is no list, until something waits for it.
    #[tokio::test(start_paused = true)]
    async fn what_they_ask_for_while_it_works_waits_on_a_list() {
        LocalSet::new()
            .run_until(async {
                let replies = [
                    "press tab\npress enter\nDONE",
                    "plan \"Write to Ana\" \"+Book the court\"\npress enter\ntick",
                ];
                let call = Call::start(ok(&["write to Ana", "and book the court"]), replies).await;
                call.world.desk.takes.set(Duration::from_secs(9));
                call.say().await;
                assert!(call.world.desk.is_acting());
                call.say().await;
                let list = News::Plan(plan(&["Write to Ana", "+Book the court"], 0));
                assert_eq!(call.news().last(), Some(&list));
            })
            .await;
    }

    /// A model that takes three seconds to write its first letter.
    fn slow(reply: &str) -> Reply {
        Reply {
            before_first: Duration::from_secs(3),
            ..Reply::from(reply)
        }
    }

    #[tokio::test(start_paused = true)]
    async fn who_goes_on_before_anything_came_of_it_asks_for_one_thing() {
        LocalSet::new()
            .run_until(async {
                let said = ok(&["go to the tab", "with the trains.", "And scroll down", "fine"]);
                let call = Call::start(said, [slow(PRESS), slow(PRESS), PRESS.into(), PRESS.into()]).await;
                for _ in 0..3 {
                    call.say().await;
                }
                for (turn, words) in [
                    (0, "go to the tab"),
                    (1, "go to the tab with the trains."),
                    (2, "go to the tab with the trains. And scroll down"),
                ] {
                    let told = call.model.prompt(turn);
                    assert!(told.contains(&format!("[the user said] {words}\n\n[")), "{told}");
                    assert_eq!(told.matches("[the user said]").count(), 1, "{told}");
                    assert!(!told.contains("interrupted"), "{told}");
                }
                assert_eq!(call.lines(), ["press tab"], "once");
                // The app hears each part, and that it goes on.
                let news = call.news();
                let more = News::Heard {
                    words: "with the trains.".into(),
                    complete: true,
                    goes_on: true,
                };
                assert!(news.contains(&more), "{news:?}");
                assert_eq!(call.world.desk.begins.get(), 1);
                // What they say when it is done is another request.
                call.say().await;
                let told = call.model.prompt(call.model.turns() - 1);
                assert!(told.contains("[the user said] fine\n\n["), "{told}");
                assert!(!told.contains("trains"), "{told}");
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn the_rest_of_a_request_can_make_an_order_of_it() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["go to tab", "two"]), [slow(PRESS)]).await;
                call.say().await;
                let went = Ordered::Done("tab 2 (ok)".into());
                call.world.desk.orders.borrow_mut().push_back(went);
                call.say().await;
                assert_eq!(call.world.desk.ordered.take(), ["go to tab two"]);
                assert_eq!((call.lines(), call.model.turns()), (vec![], 1));
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_noise_before_anything_came_of_it_changes_nothing() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["open the mail", "(cough)"]), [slow(PRESS), PRESS.into()]).await;
                call.say().await;
                call.say().await;
                let told = call.model.prompt(1);
                assert!(told.contains("[the user said] open the mail\n\n["), "{told}");
                assert!(!told.contains("noise"), "{told}");
                assert_eq!(call.lines(), ["press tab"]);
            })
            .await;
    }

    /// They may come back to it.
    #[tokio::test(start_paused = true)]
    async fn what_nothing_came_of_is_known_when_they_give_it_up() {
        let (first, last) = ("[the user said] open the mail\n\n", "[the user said] do it after all\n");
        for (gives_up, between) in [
            (
                "stop",
                "[the user said] stop\n[Freefall note] Everything was stopped.\n\n",
            ),
            ("mute yourself", ""),
        ] {
            LocalSet::new()
                .run_until(async {
                    let said = ok(&["open the mail", gives_up, "do it after all"]);
                    let call = Call::start(said, [slow(PRESS), PRESS.into()]).await;
                    for _ in 0..3 {
                        call.say().await;
                    }
                    let told = call.model.prompt(1);
                    assert!(told.contains(&format!("{first}{between}{last}")), "{told}");
                })
                .await;
        }
    }

    /// Then the model knows what it was doing, and that they talked over it.
    #[tokio::test(start_paused = true)]
    async fn what_was_begun_is_not_asked_for_again() {
        LocalSet::new()
            .run_until(async {
                let two = "press tab\npress enter\nDONE";
                let call = Call::start(ok(&["fill it in", "and close it"]), [two, "SILENT"]).await;
                call.world.desk.takes.set(Duration::from_secs(9));
                call.say().await;
                call.say().await;
                let told = call.model.prompt(1);
                assert!(
                    told.contains("[the user said] and close it\n\n[Freefall note] Those words"),
                    "{told}"
                );
                assert!(!told.contains("[the user said] fill it in"), "{told}");
            })
            .await;
    }

    /// It is still an answer, and no order.
    #[tokio::test(start_paused = true)]
    async fn an_answer_goes_on_as_one_too() {
        LocalSet::new()
            .run_until(async {
                let said = ok(&["write to Marta", "the one", "from work"]);
                let call = Call::start(said, [Reply::from("DONE Which one?"), slow("SILENT"), "SILENT".into()]).await;
                for _ in 0..3 {
                    call.say().await;
                }
                let told = call.model.prompt(2);
                assert!(
                    told.contains("[the user said] the one from work\n\n[A screenshot"),
                    "{told}"
                );
                assert_eq!(call.world.desk.begins.get(), 1);
            })
            .await;
    }

    /// A line waits for the user's yes: what comes of what they say then.
    async fn asked_and_said(said: &[&str], sounds: &[Vec<i16>]) -> Call {
        let call = Call::start(
            ok(&["write to Ana"]).into_iter().chain(ok(said)),
            [PRESS, "DONE All right."],
        );
        let call = call.await;
        call.world.desk.ask("may I?");
        call.say().await;
        assert!(call.world.desk.is_acting() && call.model.turns() == 1);
        for sound in sounds {
            call.hear(sound.clone()).await;
        }
        call
    }

    #[tokio::test(start_paused = true)]
    async fn a_spoken_yes_lets_the_line_run_and_the_work_goes_on() {
        LocalSet::new()
            .run_until(async {
                let answer = [speech(400), quiet(400)];
                for yes in ["Sí, envíalo.", "Sigue."] {
                    let call = asked_and_said(&[yes], &answer).await;
                    assert_eq!(call.world.desk.answers.take(), [], "they may go on");
                    call.hear(quiet(200)).await;
                    assert_eq!(call.world.desk.answers.take(), [Says::Yes], "{yes}");
                    assert!(!call.world.desk.is_acting());
                    assert_eq!(call.model.turns(), 1, "the model has nothing to answer");
                    assert_eq!(call.news().last(), Some(&says("All set.")));
                }
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn thanks_are_neither_a_yes_nor_a_no() {
        LocalSet::new()
            .run_until(async {
                let call = asked_and_said(&["Gracias.", "yes"], &[speech(400), quiet(700)]).await;
                assert_eq!(call.world.desk.answers.take(), []);
                assert!(call.world.desk.is_acting(), "it goes on waiting");
                call.say().await;
                assert_eq!(call.world.desk.answers.take(), [Says::Yes]);
                assert_eq!(call.model.turns(), 1);
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn what_they_add_comes_with_what_is_left_of_the_list() {
        LocalSet::new()
            .run_until(async {
                let said = [
                    "pay it, and show me the cards",
                    "make it dark as well",
                    "stop",
                    "is it dark?",
                ];
                let replies = [
                    "plan \"Open the cards\" \"Pay it\"\nclick 1 1\ntick",
                    "With which one?",
                    "click 2 2",
                    "With which one?",
                    "DONE It is.",
                ];
                let call = Call::start(ok(&said), replies).await;
                let says = async || {
                    call.say().await;
                    // It looks at what came of it.
                    sleep(Duration::from_secs(5)).await;
                };
                says().await;
                assert!(!call.model.prompt(0).contains("the list"));
                says().await;
                let note = format!("[Freefall note] Still on the list: \"Pay it\". {MORE}");
                let told = call.model.prompt(2);
                let all = format!("[the user said] make it dark as well\n\n{note}\n\n[");
                assert!(told.starts_with(&all), "{told}");
                call.news();
                call.say().await;
                let gone = News::Plan(Plan::default());
                assert_eq!(call.news().last(), Some(&gone), "it stops with all the rest");
                call.say().await;
                let told = call.model.prompt(4);
                assert!(told.contains("is it dark?") && !told.contains("the list"), "{told}");
            })
            .await;
    }

    /// "Sí" alone can be heard as "Step.", "¿Qué?" or "Siguiente.".
    #[tokio::test(start_paused = true)]
    async fn a_word_that_is_no_answer_takes_no_question_back() {
        LocalSet::new()
            .run_until(async {
                let once = [speech(400), quiet(700)];
                for (heard, told) in [
                    ("Step.", "I heard “Step”. Yes or no?"),
                    ("¿Qué?", "I heard “Qué”. Yes or no?"),
                ] {
                    let call = asked_and_said(&[heard, "yes"], &once).await;
                    assert_eq!(call.news().last(), Some(&says(told)));
                    let desk = &call.world.desk;
                    assert_eq!((desk.answers.take(), desk.is_acting()), (vec![], true), "{heard}");
                    assert_eq!(call.model.turns(), 1, "nobody else has to understand it");
                    call.say().await;
                    assert_eq!(desk.answers.take(), [Says::Yes], "{heard}");
                    assert_eq!(call.news().last(), Some(&says("All set.")));
                }
            })
            .await;
    }

    /// Whatever it is about: they want something else.
    #[tokio::test(start_paused = true)]
    async fn a_word_that_asks_for_something_takes_the_question_back() {
        LocalSet::new()
            .run_until(async {
                for (heard, is_order) in [
                    ("Louder.", true),
                    ("200.", false),
                    ("No.", false),
                    ("The other.", false),
                ] {
                    let said = ok(&["write to Ana", heard]);
                    let call = Call::start(said, [PRESS, "DONE All right."]).await;
                    let desk = &call.world.desk;
                    desk.ask("may I?");
                    call.say().await;
                    if is_order {
                        desk.orders
                            .borrow_mut()
                            .push_back(Ordered::Done("press volumeup (ok)".into()));
                    }
                    call.say().await;
                    let told = call.model.prompt(1);
                    assert!(
                        told.contains(&format!("[the user said] {heard}\n")) && told.contains(HELD_BACK),
                        "{told}"
                    );
                    assert_eq!(desk.answers.take(), [], "{heard}");
                }
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn anything_but_a_yes_takes_the_question_back() {
        LocalSet::new()
            .run_until(async {
                let once = [speech(400), quiet(700)];
                let twice = [speech(400), quiet(400), speech(600), quiet(700)];
                for (said, sounds) in [
                    (&["no, wait"][..], &once[..]),
                    (&["yes", "yes, but change the date"], &twice),
                ] {
                    let call = asked_and_said(said, sounds).await;
                    assert_eq!(call.world.desk.answers.take(), [], "{said:?}");
                    let told = call.model.prompt(1);
                    let words = format!("[the user said] {}\n", said.last().unwrap());
                    let line = "press tab (not run: the user was asked about it, and said something else)";
                    assert!(told.contains(line) && told.contains(&words), "{told}");
                    assert!(told.contains(HELD_BACK), "{told}");
                    let news = call.news();
                    let held_back = news.iter().position(|news| *news == News::HeldBack);
                    let goes_on = |news: &News| matches!(news, News::Heard { goes_on: true, .. });
                    let heard = news.iter().position(goes_on);
                    assert!(held_back.is_some() && held_back < heard, "{news:?}");
                }
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_yes_that_was_stopped_is_none() {
        LocalSet::new()
            .run_until(async {
                let call = asked_and_said(&["yes", "fine"], &[speech(400), quiet(300)]).await;
                call.live.stop();
                call.hear(quiet(700)).await;
                assert_eq!(call.world.desk.answers.take(), []);
                call.say().await;
                assert!(call.model.prompt(1).contains("[the user said] fine"));
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_yes_is_for_what_they_were_asked_when_they_began_to_talk() {
        LocalSet::new()
            .run_until(async {
                let said = ok(&["write to Ana", "yes", "yes"]);
                let call = Call::start(said, ["press tab\npress enter\nDONE"]).await;
                let desk = &call.world.desk;
                desk.takes.set(Duration::from_millis(100));
                desk.ask("may I press tab?");
                call.say().await;
                assert_eq!(call.lines(), ["press tab"]);
                call.hear(speech(400)).await;
                // They click on it, too, and the next line asks something else.
                desk.asks.take();
                call.hear(quiet(40)).await;
                assert_eq!(call.lines(), ["press tab", "press enter"]);
                desk.ask("may I press enter?");
                call.hear(quiet(700)).await;
                assert_eq!(desk.answers.take(), []);
                assert!(desk.is_acting(), "it goes on waiting");
                call.say().await;
                assert_eq!(desk.answers.take(), [Says::Yes]);
                assert_eq!(call.model.turns(), 1);
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn what_they_add_to_a_yes_is_not_lost_once_the_line_has_run() {
        LocalSet::new()
            .run_until(async {
                let words = "yes, but change the date";
                let call = asked_and_said(&["yes", words], &[speech(400), quiet(200)]).await;
                // They clicked on it, too.
                call.world.desk.asks.take();
                call.hear(quiet(100)).await;
                assert!(!call.world.desk.is_acting());
                call.news();
                call.say().await;
                assert!(call.model.prompt(1).contains(&format!("[the user said] {words}")));
                assert!(call.news().contains(&News::Heard {
                    words: words.into(),
                    complete: true,
                    goes_on: false,
                }));
            })
            .await;
    }

    /// Live has nothing to do itself then. A line that goes by itself stops at
    /// anything but a yes, and the job hears what it was.
    #[tokio::test(start_paused = true)]
    async fn a_job_that_was_handed_over_hears_what_they_say_to_its_line() {
        for (says, waits, goes) in [
            ("yes", Some(Says::Yes), Some(Says::Yes)),
            ("no", Some(Says::No), Some(Says::No)),
            ("no, wait", Some(Says::No), Some(Says::No)),
            ("go on", Some(Says::Yes), Some(Says::Yes)),
            ("", None, None),
            ("thanks", None, None),
            // Nobody knows whether it was a no.
            ("step", None, Some(Says::Else("step".into()))),
            // It stops the job, and everything else.
            ("cancel", None, None),
            ("save it first", None, Some(Says::Else("save it first".into()))),
        ] {
            for (goes_by_itself, answers) in [(false, waits), (true, goes)] {
                LocalSet::new()
                    .run_until(async {
                        let call = Call::start(ok(&["write to Ana", says]), ["delegate \"write\"\nDONE", "DONE"]).await;
                        let desk = &call.world.desk;
                        desk.jobs_take.set(Duration::from_secs(60));
                        call.say().await;
                        match goes_by_itself {
                            true => desk.announce("I press enter"),
                            false => desk.ask("may I press enter?"),
                        }
                        call.say().await;
                        let is_answer = answers.is_some() || ["thanks", "step"].contains(&says);
                        assert_eq!(desk.answers.take().pop(), answers, "{says}");
                        let told = call.news().contains(&News::Answered(says.into()));
                        assert_eq!(told, is_answer, "{says}: the user reads what was heard");
                        assert_eq!(desk.stops.get(), usize::from(says == "cancel"), "{says}");
                        let is_for_the_model = says == "save it first" && !is_answer;
                        assert_eq!(call.model.turns(), 1 + usize::from(is_for_the_model), "{says}");
                    })
                    .await;
            }
        }
    }

    /// The model hears it as well when it asked something itself, when it was
    /// at work, and when they had begun before the line was there. It had no
    /// line of its own that waited.
    #[tokio::test(start_paused = true)]
    async fn what_they_say_to_the_model_stops_the_line_of_a_job() {
        for (reply, takes, began) in [
            ("DONE It is on its way. Which song next?", 0, false),
            ("task \"call Ana\"\nDONE", 5, false),
            ("DONE", 0, true),
        ] {
            LocalSet::new()
                .run_until(async {
                    let said = ok(&["write to Ana", "and a task for that", "the second one", "no"]);
                    let reply = Reply {
                        deltas: reply.split_inclusive('\n').map(Into::into).collect(),
                        between: Duration::from_secs(takes),
                        ..Reply::default()
                    };
                    let replies = ["delegate \"write\"\nDONE".into(), reply, "DONE".into(), "DONE".into()];
                    let call = Call::start(said, replies).await;
                    let desk = &call.world.desk;
                    desk.jobs_take.set(Duration::from_secs(60));
                    call.say().await;
                    call.say().await;
                    if began {
                        call.hear(speech(300)).await;
                    }
                    desk.announce("I press enter");
                    call.say().await;
                    let words = "the second one";
                    assert_eq!(desk.answers.take(), [Says::Else(words.into())], "{takes} {began}");
                    let told = call.model.prompt(2);
                    assert!(told.contains("[the user said] the second one"), "{told}");
                    assert!(!told.contains(HELD_BACK) && !told.contains("not run"), "{told}");
                    assert!(!call.news().contains(&News::HeldBack));
                    // No question of theirs is left, so this is only for it.
                    call.say().await;
                    assert_eq!((desk.answers.take(), call.model.turns()), (vec![], 4));
                })
                .await;
        }
    }

    /// Nobody knows what they said, so it may have been a no.
    #[tokio::test(start_paused = true)]
    async fn what_nobody_understood_is_no_yes_to_the_line_of_a_job() {
        LocalSet::new()
            .run_until(async {
                let said = [Ok("write to Ana".to_owned()), Err(SpeechError::Network)];
                let call = Call::start(said, ["delegate \"write\"\nDONE"]).await;
                let desk = &call.world.desk;
                desk.jobs_take.set(Duration::from_secs(60));
                call.say().await;
                desk.announce("I press enter");
                call.say().await;
                assert_eq!(desk.answers.take(), [Says::Else(NOT_UNDERSTOOD.into())]);
            })
            .await;
    }

    /// They want nobody to listen, and that is no yes.
    #[tokio::test(start_paused = true)]
    async fn mute_stops_the_line_of_a_job_too() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["write to Ana", "mute"]), ["delegate \"write\"\nDONE"]).await;
                let desk = &call.world.desk;
                desk.jobs_take.set(Duration::from_secs(60));
                call.say().await;
                desk.announce("I press enter");
                call.say().await;
                assert_eq!(desk.answers.take(), [Says::Else("mute".into())]);
                assert!(call.news().contains(&News::Muted));
            })
            .await;
    }

    /// Such as one that they typed.
    #[tokio::test(start_paused = true)]
    async fn a_yes_after_a_stop_stops_nothing() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["stop", "yes"]), [""; 0]).await;
                let desk = &call.world.desk;
                call.say().await;
                desk.ask("may I press enter?");
                call.say().await;
                assert_eq!((desk.answers.take(), desk.stops.get()), (vec![Says::Yes], 1));
            })
            .await;
    }

    /// Whether it is for the model or for the job, only they know. What waits
    /// for a yes goes on waiting.
    #[tokio::test(start_paused = true)]
    async fn an_answer_to_the_model_is_none_to_the_line_of_a_job() {
        for (says, by_itself, answers) in [
            ("yes", false, &[][..]),
            ("yes", true, &[]),
            ("no", false, &[]),
            ("no", true, &[Says::No]),
        ] {
            LocalSet::new()
                .run_until(async {
                    let replies = ["delegate \"write\"\nDONE I am on it. Shall I open the notes?", "DONE"];
                    let call = Call::start(ok(&["write to Ana", says]), replies).await;
                    let desk = &call.world.desk;
                    desk.jobs_take.set(Duration::from_secs(60));
                    call.say().await;
                    match by_itself {
                        true => desk.announce("I press enter"),
                        false => desk.ask("may I press enter?"),
                    }
                    call.say().await;
                    assert_eq!(desk.answers.take(), answers, "{says} {by_itself}");
                    let told = call.model.prompt(1);
                    assert!(told.contains(&format!("[the user said] {says}")), "{told}");
                })
                .await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_cough_is_no_answer() {
        LocalSet::new()
            .run_until(async {
                let sounds = [speech(400), quiet(700)];
                let call = asked_and_said(&["(cough)", "yes"], &sounds).await;
                assert!(call.world.desk.is_acting() && call.world.desk.question().is_some());
                call.say().await;
                assert_eq!(call.world.desk.answers.take(), [Says::Yes]);
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn says_what_is_about_the_words_before() {
        LocalSet::new()
            .run_until(async {
                let said = ok(&["send it to Marta", "the one from work", "open the mail", "wait", "fine"]);
                let replies = ["Which Marta?", "DONE Sent.", PRESS, "DONE", "SILENT"];
                let call = Call::start(said, replies).await;
                for (words, goes_on) in [
                    ("send it to Marta", false),
                    ("the one from work", true),
                    ("open the mail", false),
                    // That was under way.
                    ("wait", true),
                    ("fine", false),
                ] {
                    let takes = if words == "open the mail" { 9 } else { 0 };
                    call.world.desk.takes.set(Duration::from_secs(takes));
                    call.say().await;
                    let told = News::Heard {
                        words: words.into(),
                        complete: true,
                        goes_on,
                    };
                    assert!(call.news().contains(&told), "{words}");
                }
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_to_its_question_comes_with_the_screen() {
        LocalSet::new()
            .run_until(async {
                let (no, yes) = ("[No screenshot", "[A screenshot");
                for (then, stops, sees) in [
                    ("DONE Sent.", false, [no, yes, no]),
                    // It was for somebody else.
                    ("SILENT", false, [no, yes, no]),
                    ("SILENT", true, [no, no, no]),
                ] {
                    let said = ok(&["yesterday was fine", "the one from work", "fine"]);
                    let call = Call::start(said, ["Which Marta?", then, "SILENT"]).await;
                    for sees in sees {
                        call.say().await;
                        let told = call.model.prompt(call.model.turns() - 1);
                        assert!(told.contains(sees), "{then} {stops}: {told}");
                        if stops {
                            call.live.stop();
                        }
                    }
                }
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn what_they_say_is_new_when_nothing_is_under_way_and_nothing_was_asked() {
        LocalSet::new()
            .run_until(async {
                const WHICH: &str = "open \"Notes\"\nDONE Which note?";
                let said = ["open notes", "the first", "no, wait", "open notes", "stop", "undo that"];
                let call = Call::start(ok(&said), [WHICH, PRESS, PRESS, WHICH, PRESS]).await;
                let desk = &call.world.desk;
                call.say().await;
                assert_eq!(desk.begins.take(), 1);
                desk.takes.set(Duration::from_secs(9));
                call.say().await;
                assert_eq!(desk.begins.take(), 0, "they answer");
                call.say().await;
                assert_eq!(desk.begins.take(), 0, "it is at work");
                sleep(Duration::from_secs(9)).await;
                desk.takes.set(Duration::ZERO);
                call.say().await;
                assert_eq!(desk.begins.take(), 1);
                call.say().await;
                assert_eq!(desk.begins.take(), 0, "until they have said it, it can be an answer");
                call.say().await;
                assert_eq!(desk.begins.take(), 1, "nothing was asked any more");
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_noise_matters_only_when_it_stopped_something() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["(cough)", "type hello", "[noise]"]), [PRESS, PRESS]).await;
                call.say().await;
                assert_eq!(call.model.turns(), 0);
                assert_eq!(call.news(), [News::Talking(true), News::Talking(false)]);
                call.world.desk.takes.set(Duration::from_secs(9));
                call.say().await;
                call.say().await;
                assert_eq!(call.model.turns(), 2);
                assert!(call.model.prompt(1).contains("[Freefall note] A noise interrupted you"));
            })
            .await;
    }

    const TOUR: &str = "show 3000\npress control+tab\nshow 3000\npress control+tab\nDONE";

    #[tokio::test(start_paused = true)]
    async fn a_cough_takes_no_time_from_them_to_look() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["go through my tabs", "(cough)"]), [TOUR]).await;
                call.say().await;
                call.news();
                call.hear(quiet(1000)).await;
                call.say().await;
                assert_eq!(call.news(), [News::Talking(true), News::Talking(false)]);
                assert_eq!(call.lines(), [""; 0]);
                call.hear(quiet(600)).await;
                assert_eq!(call.lines(), ["press control+tab"], "after three seconds");
                call.hear(quiet(2800)).await;
                assert_eq!(call.lines().len(), 1);
                call.hear(quiet(200)).await;
                assert_eq!((call.lines().len(), call.model.turns()), (2, 1));
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_cough_that_begins_like_a_word_is_still_one() {
        LocalSet::new()
            .run_until(async {
                let said = ok(&[
                    "go through my tabs",
                    "What?",
                    "(cough)",
                    "Back.",
                    "open",
                    "open the mail",
                ]);
                let call = Call::start(said, [TOUR, "SILENT", PRESS, PRESS]).await;
                let two_bursts = [speech(300), quiet(300), speech(300), quiet(700)].concat();
                call.say().await;
                call.hear(two_bursts.clone()).await;
                assert_eq!(call.model.turns(), 1);
                call.hear(quiet(1300)).await;
                assert_eq!(call.lines(), ["press control+tab"], "in its time");
                call.say().await;
                assert!(
                    call.model
                        .prompt(1)
                        .contains("[the user said] Back.\n\n[Freefall note] Those words")
                );
                // Nobody looks at anything now, and the model begins at the
                // first word again.
                call.hear(two_bursts).await;
                let told = call.model.prompt(2);
                assert!(
                    told.contains("[the user said] open") && !told.contains("mail"),
                    "{told}"
                );
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_cough_ends_what_comes_after_their_time_to_look() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["go through my tabs", "(cough)"]), [TOUR, "SILENT"]).await;
                call.world.desk.takes.set(Duration::from_secs(9));
                call.say().await;
                call.hear(quiet(3000)).await;
                assert_eq!(call.lines(), ["press control+tab"], "it is under way");
                call.say().await;
                let told = call.model.prompt(1);
                assert!(told.contains("press control+tab (broken off: "), "{told}");
                assert!(told.contains("[Freefall note] A noise interrupted you"), "{told}");
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn nothing_goes_on_from_the_moment_they_talk() {
        LocalSet::new()
            .run_until(async {
                let said = ok(&["go through my tabs", "no, only the first one", "(cough)"]);
                let call = Call::start(said, [TOUR, PRESS, "SILENT"]).await;
                call.say().await;
                call.hear(quiet(2400)).await;
                call.world.desk.takes.set(Duration::from_secs(9));
                call.hear(speech(900)).await;
                assert_eq!(call.lines(), [""; 0], "their time was over by then");
                call.hear(quiet(700)).await;
                let told = call.model.prompt(1);
                assert!(told.contains("show 3000 (broken off: "), "{told}");
                assert!(told.contains("press control+tab (not run: the user started talking over you)"));
                assert!(told.contains("[the user said] no, only the first one\n\n[Freefall note] Those words"));
                assert_eq!(call.lines(), ["press tab"]);
                // What it does now is no time to look, and a noise ends it.
                call.say().await;
                assert!(call.model.prompt(2).contains("[Freefall note] A noise interrupted you"));
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_stop_while_they_look_is_the_end_of_it() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["go through my tabs", "stop"]), [TOUR]).await;
                call.say().await;
                call.hear(quiet(2400)).await;
                call.say().await;
                sleep(Duration::from_secs(9)).await;
                assert_eq!((call.lines(), call.model.turns()), (vec![], 1));
                assert_eq!(call.world.desk.stops.get(), 1);
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn what_they_say_without_internet_is_one_request_once_it_is_back() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["open the mail", "and answer Ana"]), [PRESS]).await;
                call.loses_internet().await;
                call.hear(speech(600)).await;
                call.hear(quiet(400)).await;
                assert_eq!(call.news().pop(), Some(heard("open the mail", false)), "they may go on");
                call.hear(quiet(200)).await;
                assert_eq!(call.news().pop(), Some(says(OFFLINE[0])));
                call.hear(quiet(60_000)).await;
                call.say().await;
                let news = call.news();
                assert!(!news.contains(&says(OFFLINE[0])), "once is enough");
                let more = News::Heard {
                    words: "and answer Ana".into(),
                    complete: true,
                    goes_on: true,
                };
                assert!(news.contains(&more), "{news:?}");
                call.hear(quiet(60_000)).await;
                assert_eq!((call.model.turns(), call.world.desk.through.get()), (0, 0));
                call.world.online.set(true);
                call.hear(quiet(40)).await;
                let both =
                    format!("[the user said] open the mail\n\n[user]\n[the user said] and answer Ana\n\n{WAITED}");
                let told = call.model.prompt(0);
                assert!(told.contains(&both), "{told}");
                assert_eq!((call.model.turns(), call.lines()), (1, vec!["press tab".to_owned()]));
                assert_eq!(call.world.desk.through.get(), 1, "with both");
            })
            .await;
    }

    /// It comes back while they still talk.
    #[tokio::test(start_paused = true)]
    async fn nothing_begins_over_their_words_when_the_internet_is_back() {
        for (more, both) in [("and answer Ana", true), ("(cough)", false)] {
            LocalSet::new()
                .run_until(async {
                    let call = Call::start(ok(&["open the mail", more]), [PRESS]).await;
                    call.loses_internet().await;
                    call.say().await;
                    call.hear(speech(300)).await;
                    call.world.online.set(true);
                    call.hear(speech(600)).await;
                    assert_eq!(call.model.turns(), 0, "{more}");
                    call.hear(quiet(700)).await;
                    assert_eq!((call.model.turns(), call.lines().len()), (1, 1), "{more}");
                    let told = call.model.prompt(0);
                    assert!(told.contains("[the user said] open the mail"), "{told}");
                    assert_eq!(told.contains("[the user said] and answer Ana"), both, "{told}");
                    assert!(told.contains(WAITED) && !told.contains("interrupted"), "{told}");
                })
                .await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn only_a_stop_ends_what_waits_for_the_internet() {
        for (then, turns) in [
            (Some(Ok("(cough)")), 1),
            // Nobody knows what they said then.
            (Some(Err(SpeechError::Status(500))), 1),
            (Some(Ok("stop")), 0),
            // With a key.
            (None, 0),
        ] {
            LocalSet::new()
                .run_until(async {
                    let words = then.clone().map(|words| words.map(String::from));
                    let said = ok(&["delete the last mail"]).into_iter().chain(words);
                    let call = Call::start(said, [PRESS, "SILENT"]).await;
                    call.loses_internet().await;
                    call.say().await;
                    match then {
                        Some(_) => call.say().await,
                        None => call.live.stop(),
                    }
                    call.hear(quiet(60_000)).await;
                    call.world.online.set(true);
                    call.hear(quiet(1000)).await;
                    assert_eq!((call.model.turns(), call.lines().len()), (turns, turns), "{then:?}");
                    // That was all of it.
                    call.say().await;
                    assert_eq!(call.model.turns(), turns, "{then:?}: only a noise");
                })
                .await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn what_needs_no_model_is_done_while_a_request_waits() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["open the mail", "louder", "next song"]), [PRESS]).await;
                call.loses_internet().await;
                call.say().await;
                call.news();
                let desk = &call.world.desk;
                let done = Ordered::Done("press volumeup (ok)".into());
                let failed = Ordered::Failed("Another app has the keys.".into());
                desk.orders.borrow_mut().extend([done, failed]);
                call.say().await;
                assert_eq!(desk.ordered.take(), ["louder"]);
                assert!(!call.news().contains(&says(OFFLINE[0])), "it is done");
                call.say().await;
                assert_eq!(desk.ordered.take(), ["next song"]);
                assert_eq!(call.news().pop(), Some(says("Another app has the keys.")));
                assert_eq!((call.model.turns(), desk.through.get()), (0, 0));
                call.world.online.set(true);
                call.hear(quiet(40)).await;
                let told = call.model.prompt(0);
                for part in [
                    "[the user said] open the mail",
                    "[Freefall note] That is done: press volumeup (ok).",
                    "[Freefall note] That did not work: Another app has the keys.",
                ] {
                    assert!(told.contains(part), "{told}");
                }
                assert_eq!((call.model.turns(), call.lines()), (1, vec!["press tab".to_owned()]));
            })
            .await;
    }

    /// The first letter of this reply comes after so many seconds.
    fn late(seconds: u64, reply: &str) -> Reply {
        Reply {
            before_first: Duration::from_secs(seconds),
            ..Reply::from(reply)
        }
    }

    #[tokio::test(start_paused = true)]
    async fn who_waits_long_for_the_model_hears_that_they_were_heard() {
        for (words, told) in [("open the mail", SLOW[0]), ("abre el correo", SLOW[1])] {
            LocalSet::new()
                .run_until(async {
                    let call = Call::start(ok(&[words]), [late(9, "press tab"), late(9, "DONE All set.")]).await;
                    call.say().await;
                    call.hear(quiet(5700)).await;
                    let news = call.news();
                    assert!(!news.iter().any(|news| matches!(news, News::Says(_))), "{news:?}");
                    call.hear(quiet(200)).await;
                    assert_eq!(call.news(), [says(told)]);
                    call.hear(quiet(3000)).await;
                    assert_eq!((call.news(), call.lines()), (vec![], vec!["press tab".to_owned()]));
                    // In the middle of it, too.
                    call.hear(quiet(12_000)).await;
                    assert_eq!(call.news(), [says(told), says("All set.")]);
                })
                .await;
        }
    }

    /// It has to start first.
    #[tokio::test(start_paused = true)]
    async fn a_model_that_is_not_there_yet_is_a_slow_one() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["open the mail"]), [PRESS]).await;
                let there = tokio::time::Instant::now() + Duration::from_secs(10);
                call.model.starts.set(Some(there));
                call.say().await;
                call.hear(quiet(6000)).await;
                assert_eq!(call.news().pop(), Some(says(SLOW[0])));
                call.hear(quiet(3000)).await;
                assert_eq!(call.lines(), ["press tab"]);
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn what_they_say_to_a_slow_model_is_one_request_with_the_rest() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(
                    ok(&["open the mail", "and answer Ana"]),
                    [late(60, PRESS), PRESS.into()],
                )
                .await;
                call.say().await;
                call.hear(quiet(7000)).await;
                call.say().await;
                let told = call.model.prompt(1);
                let both =
                    format!("{LATE}\n\n[the user said] open the mail\n\n[the user said] and answer Ana\n\n{WAITED}");
                assert!(told.contains(&both), "{told}");
                assert_eq!((call.model.turns(), call.lines()), (2, vec!["press tab".to_owned()]));
                assert_eq!(call.world.desk.through.get(), 1, "with both");
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_noise_breaks_no_slow_reply_off() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["open the mail", "(cough)"]), [late(10, PRESS)]).await;
                call.say().await;
                call.hear(quiet(7000)).await;
                call.say().await;
                call.hear(quiet(3000)).await;
                assert_eq!((call.model.turns(), call.lines()), (1, vec!["press tab".to_owned()]));
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn what_needs_no_model_waits_for_no_slow_one() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["open the mail", "louder"]), [late(60, PRESS), PRESS.into()]).await;
                call.say().await;
                call.hear(quiet(7000)).await;
                let desk = &call.world.desk;
                desk.orders
                    .borrow_mut()
                    .push_back(Ordered::Done("press volumeup (ok)".into()));
                call.say().await;
                assert_eq!(desk.ordered.take(), ["louder"]);
                let told = call.model.prompt(1);
                for part in [
                    "[the user said] open the mail",
                    "[Freefall note] That is done: press volumeup (ok).",
                    WAITED,
                ] {
                    assert!(told.contains(part), "{told}");
                }
                assert_eq!((call.model.turns(), call.lines()), (2, vec!["press tab".to_owned()]));
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_stop_ends_what_waits_for_a_slow_model() {
        for by_voice in [true, false] {
            LocalSet::new()
                .run_until(async {
                    let said = ok(&["delete the last mail", if by_voice { "stop" } else { "fine" }, "fine"]);
                    let call = Call::start(said, [late(60, PRESS), "SILENT".into(), "SILENT".into()]).await;
                    call.say().await;
                    call.hear(quiet(7000)).await;
                    match by_voice {
                        true => call.say().await,
                        false => call.live.stop(),
                    }
                    call.hear(quiet(60_000)).await;
                    assert_eq!((call.model.turns(), call.lines()), (1, vec![]), "{by_voice}");
                    call.say().await;
                    let told = call.model.prompt(1);
                    let stopped = told.find("Everything was stopped.").expect(told.as_str());
                    assert!(
                        told.find("[the user said] delete the last mail").unwrap() < stopped,
                        "{told}"
                    );
                    assert!(!told.contains(WAITED), "{told}");
                })
                .await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_spoken_stop_stops_everything_without_the_model() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["type hello", "stop", "how late is it"]), [PRESS, "Three."]).await;
                call.world.desk.takes.set(Duration::from_secs(9));
                call.say().await;
                call.say().await;
                assert_eq!((call.world.desk.stops.get(), call.model.turns()), (1, 1));
                call.say().await;
                let told = call.model.prompt(1);
                assert!(
                    told.contains("[the user said] stop\n[Freefall note] Everything was stopped."),
                    "{told}"
                );
                assert!(told.contains("[the user said] how late is it"), "{told}");
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_cancel_is_for_what_an_app_asks_too() {
        LocalSet::new()
            .run_until(async {
                let said = ok(&["Cancela.", "cancel that", "para", "stop", "how late is it"]);
                let call = Call::start(said, ["Three."]).await;
                let desk = &call.world.desk;
                let went = Ordered::Done("cancel what is asked (ok)".into());
                desk.orders.borrow_mut().extend([went, Ordered::Nothing]);
                for _ in 0..4 {
                    call.say().await;
                }
                assert_eq!(
                    desk.cancels.take(),
                    [("Cancela.".into(), false), ("cancel that".into(), false)]
                );
                assert_eq!(desk.ordered.take(), ["Cancela.", "cancel that"]);
                assert_eq!((desk.stops.get(), call.model.turns()), (4, 0));
                assert_eq!(desk.rooms.get(), 2, "whoever acts by then stops for it");
                let is_told = |news: &News| matches!(news, News::Says(_) | News::Failed(_) | News::Answers { .. });
                assert!(!call.news().iter().any(is_told), "the screen shows it");
                call.say().await;
                let told = call.model.prompt(0);
                let notes = "[the user said] Cancela.\n[Freefall note] Everything was stopped.\n\n[user]\n\
                             [Freefall note] That is done: cancel what is asked (ok).\n\n[user]\n\
                             [the user said] cancel that\n[Freefall note] Everything was stopped.\n\n[user]\n\
                             [the user said] para";
                assert!(told.contains(notes), "{told}");
            })
            .await;
    }

    /// Then only what loses nothing goes with it.
    #[tokio::test(start_paused = true)]
    async fn a_cancel_may_be_for_the_work_alone() {
        let slow = Reply {
            before_first: Duration::from_secs(30),
            ..Reply::from("DONE")
        };
        for (reply, takes, is_online, was_busy) in [
            (Reply::from(PRESS), 9, true, true),
            (slow, 0, true, true),
            ("DONE Which one?".into(), 0, true, true),
            (PRESS.into(), 0, false, true),
            (PRESS.into(), 0, true, false),
        ] {
            LocalSet::new()
                .run_until(async {
                    let call = Call::start(ok(&["go on with it", "cancel"]), [reply]).await;
                    let desk = &call.world.desk;
                    desk.takes.set(Duration::from_secs(takes));
                    call.world.online.set(is_online);
                    call.say().await;
                    let case = (call.model.turns(), takes, is_online);
                    assert_eq!(call.live.is_at_work(), was_busy, "for whoever types it: {case:?}");
                    call.say().await;
                    assert_eq!(desk.cancels.take(), [("cancel".into(), was_busy)], "{case:?}");
                    assert!(desk.stops.get() == 1 && !call.live.is_at_work());
                })
                .await;
        }
    }

    /// It is an answer to that line, whoever wrote it.
    #[tokio::test(start_paused = true)]
    async fn a_line_that_waits_for_them_gets_a_cancel_alone() {
        LocalSet::new()
            .run_until(async {
                let call = asked_and_said(&["cancel", "cancela"], &[speech(600), quiet(700)]).await;
                let desk = &call.world.desk;
                assert_eq!((desk.cancels.take(), desk.stops.get()), (vec![], 1));
                desk.asks.take();
                call.say().await;
                assert_eq!(desk.cancels.take(), [("cancela".into(), false)]);
            })
            .await;
        for by_itself in [true, false] {
            LocalSet::new()
                .run_until(async {
                    let said = ok(&["write to Ana", "cancela"]);
                    let call = Call::start(said, ["delegate \"write\"\nDONE"]).await;
                    let desk = &call.world.desk;
                    desk.jobs_take.set(Duration::from_secs(60));
                    call.say().await;
                    match by_itself {
                        true => desk.announce("I press enter"),
                        false => desk.ask("may I press enter?"),
                    }
                    call.hear(speech(300)).await;
                    // It has gone before they are through.
                    desk.asks.take();
                    call.hear(speech(300)).await;
                    call.hear(quiet(700)).await;
                    assert_eq!((desk.cancels.take(), desk.stops.get()), (vec![], 1), "{by_itself}");
                })
                .await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_model_looks_at_what_stays_after_a_cancel() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["cancel"]), ["press escape\nDONE"]).await;
                let stays = Ordered::Unknown {
                    why: "it is still open".into(),
                    tried: Some("cancel what is asked (error: not_closed)".into()),
                };
                call.world.desk.orders.borrow_mut().push_back(stays);
                call.say().await;
                assert_eq!(call.lines(), ["press escape"]);
                let told = call.model.prompt(0);
                let notes = "[the user said] cancel\n[Freefall note] Everything was stopped.\n\n[user]\n\
                             [Freefall note] That did not work: cancel what is asked (error: not_closed)\n\n\
                             [A screenshot";
                assert!(told.contains(notes), "{told}");
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn who_wants_nobody_to_listen_needs_no_model() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["type hello", "Deja de escuchar."]), [PRESS, PRESS]).await;
                call.world.desk.takes.set(Duration::from_secs(9));
                call.say().await;
                call.news();
                call.say().await;
                let words = "Deja de escuchar.";
                let news = [
                    News::Talking(true),
                    heard(words, false),
                    News::Talking(false),
                    heard(words, true),
                    News::Muted,
                ];
                let told = call.news();
                let bare = |news: &News| match news {
                    News::Heard { words, complete, .. } => heard(words, *complete),
                    other => other.clone(),
                };
                assert_eq!(told.iter().map(bare).collect::<Vec<_>>(), news);
                assert_eq!((call.model.turns(), call.world.desk.stops.get()), (1, 0));
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_stop_from_outside_ends_the_work_and_not_the_conversation() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["type hello", "go on"]), ["press tab\npress enter\nDONE", PRESS]).await;
                call.world.desk.takes.set(Duration::from_secs(9));
                call.say().await;
                call.news();
                call.live.stop();
                sleep(Duration::from_secs(30)).await;
                assert_eq!((call.lines().len(), call.model.turns(), call.news()), (1, 1, vec![]));
                assert_eq!(call.world.desk.stops.get(), 0, "whoever stopped it knows");
                call.say().await;
                let told = call.model.prompt(1);
                assert!(told.contains("press tab (broken off: it may be done"), "{told}");
                assert!(told.contains("press enter (not run: the user stopped it)"), "{told}");
                assert_eq!(call.lines().len(), 2);
            })
            .await;
    }

    /// It remembers what they asked for, and would do it with the next words.
    #[tokio::test(start_paused = true)]
    async fn a_model_that_only_thought_hears_of_a_stop_too() {
        LocalSet::new()
            .run_until(async {
                let slow = Reply {
                    before_first: Duration::from_secs(3),
                    ..Reply::from(PRESS)
                };
                let words = ok(&["delete the last mail", "what time is it"]);
                let call = Call::start(words, [slow, "SILENT".into()]).await;
                call.say().await;
                assert_eq!((call.model.turns(), call.lines().len()), (1, 0));
                call.live.stop();
                call.say().await;
                let told = call.model.prompt(1);
                assert!(
                    told.contains("[Freefall note] Everything was stopped.\n\n[the user said] what time is it"),
                    "{told}"
                );
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_stop_from_outside_ends_what_was_just_said() {
        LocalSet::new()
            .run_until(async {
                // Nobody can tell yet that it was the last word. Or the words are
                // not understood yet, and the user may go on or has finished. Or
                // the model thinks about them already.
                for (delay, silence, turns) in [(0, 40, 0), (1500, 200, 0), (1500, 900, 0), (0, 200, 1)] {
                    let recognizer = ScriptedRecognizer::saying(["type hello"]);
                    recognizer.delay.set(Duration::from_millis(delay));
                    let call = Call::with(recognizer, [PRESS]).await;
                    call.hear(speech(600)).await;
                    call.hear(quiet(silence)).await;
                    call.live.stop();
                    call.hear(quiet(3000)).await;
                    assert_eq!((call.lines(), call.model.turns()), (vec![], turns), "{silence}");
                    assert_eq!(call.news().last(), Some(&News::Talking(false)), "{silence}");
                }
            })
            .await;
    }

    /// The rest of it could mean something else: "do not", and then "delete it".
    #[tokio::test(start_paused = true)]
    async fn a_sentence_that_was_stopped_is_for_nobody_to_its_end() {
        LocalSet::new()
            .run_until(async {
                let recognizer = ScriptedRecognizer::saying(["fill in the form", "thanks"]);
                let call = Call::with(recognizer.clone(), [PRESS, "SILENT"]).await;
                call.say().await;
                call.hear(speech(300)).await;
                call.live.stop();
                for goes_on in [200, 700] {
                    call.hear(speech(300)).await;
                    call.hear(quiet(goes_on)).await;
                }
                assert_eq!((call.model.turns(), recognizer.heard.borrow().len()), (1, 1));
                call.say().await;
                let told = call.model.prompt(1);
                assert!(
                    told.contains("Everything was stopped.\n\n[the user said] thanks\n\n[No"),
                    "{told}"
                );
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn how_a_job_ended_is_no_reason_to_go_on_after_a_stop() {
        LocalSet::new()
            .run_until(async {
                // The job ends while the user still talks, or because of the stop.
                for (takes, before) in [(1, true), (60, false)] {
                    for by_voice in [true, false] {
                        let said: &[&str] = if by_voice { &["stop"] } else { &[] };
                        let words = ok(&[&["tidy the desktop"], said, &["thanks"]].concat());
                        let call = Call::start(words, ["delegate \"tidy up\"\nDONE On it.", "SILENT"]).await;
                        call.world.desk.jobs_take.set(Duration::from_secs(takes));
                        call.say().await;
                        call.hear(speech(1500)).await;
                        if !by_voice {
                            call.live.stop();
                            call.world.desk.stop().await;
                        }
                        call.hear(quiet(3000)).await;
                        assert_eq!(call.model.turns(), 1, "{takes} {by_voice}");
                        call.say().await;
                        let told = call.model.prompt(1);
                        assert!(told.contains("[Freefall note] Everything was stopped."), "{told}");
                        assert_eq!(told.contains("Delegated task #1 ended: done"), before, "{told}");
                    }
                }
            })
            .await;
    }

    /// The job is from before. Its note comes when that is done, and the model
    /// hands over what is left of it.
    #[tokio::test(start_paused = true)]
    async fn what_they_ask_for_now_does_not_wait_for_a_job() {
        for (order, replies) in [
            (None, &["press tab\nDONE It is off."][..]),
            (Some(Ordered::Done("press tab (ok)".into())), &[]),
        ] {
            LocalSet::new()
                .run_until(async {
                    let (first, rest) = (["delegate \"look in the mail\"\nDONE"], ["delegate \"the rest\"\nDONE"]);
                    let said = ok(&["look in the mail", "turn off the wifi"]);
                    let call = Call::start(said, [&first, replies, &rest].concat()).await;
                    let desk = &call.world.desk;
                    desk.jobs_take.set(Duration::from_secs(60));
                    call.say().await;
                    assert!(desk.is_acting() && desk.rooms.get() == 0);
                    desk.orders.borrow_mut().extend(order.clone());
                    call.say().await;
                    assert_eq!(desk.rooms.get(), 1, "{replies:?}");
                    let (lines, ordered) = (call.lines().len(), desk.ordered.borrow().len());
                    assert_eq!((lines, ordered), if order.is_some() { (0, 1) } else { (1, 0) });
                    let note = call.model.prompt(replies.len() + 1);
                    assert!(note.contains("Delegated task #1 ended: stopped"), "{note}");
                    assert_eq!(*desk.tasks.borrow(), ["look in the mail", "the rest"]);
                    assert!(desk.is_acting(), "the rest of it is at work");
                })
                .await;
        }
    }

    /// It would go on changing what the model looks at.
    #[tokio::test(start_paused = true)]
    async fn a_job_has_stopped_when_the_model_looks_again() {
        LocalSet::new()
            .run_until(async {
                let slow = |text: &str| Reply {
                    before_first: Duration::from_secs(2),
                    ..text.into()
                };
                let click = "click 100 50\nDONE It is off.";
                let replies = ["delegate \"look in the mail\"\nDONE".into(), slow(click), slow(click)];
                let call = Call::start(ok(&["look in the mail", "turn off the wifi"]), replies).await;
                let desk = &call.world.desk;
                desk.jobs_take.set(Duration::from_secs(60));
                call.say().await;
                call.say().await;
                call.world.push_screen(3.0, Some((80, 30)));
                sleep(Duration::from_secs(2)).await;
                let told = call.model.prompt(2);
                assert!(told.contains("the screen changed after that screenshot"), "{told}");
                assert_eq!((desk.rooms.get(), call.lines().len()), (1, 0));
                sleep(Duration::from_secs(2)).await;
                assert_eq!(call.lines(), ["click 100 50"]);
            })
            .await;
    }

    /// They asked for both at once.
    #[tokio::test(start_paused = true)]
    async fn a_line_does_not_stop_the_job_that_was_handed_over_with_it() {
        for replies in [
            &["delegate \"look in the mail\"\npress tab", "DONE"][..],
            &["delegate \"look in the mail\"\nclick 100 50", "press tab", "DONE"],
        ] {
            LocalSet::new()
                .run_until(async {
                    let call = Call::start(ok(&["look in the mail, and press tab"]), replies.to_vec()).await;
                    let desk = &call.world.desk;
                    desk.jobs_take.set(Duration::from_secs(60));
                    call.say().await;
                    assert_eq!(call.model.turns(), replies.len());
                    assert!(call.model.prompt(replies.len() - 1).contains("press tab (busy"));
                    assert!(desk.is_acting() && desk.rooms.get() == 0 && call.lines().is_empty());
                })
                .await;
        }
    }

    /// The user asked for something else, or for nothing.
    #[tokio::test(start_paused = true)]
    async fn what_the_model_does_after_a_note_stops_nobody() {
        LocalSet::new()
            .run_until(async {
                let replies = ["delegate \"tidy up\"\nDONE", "press tab", "DONE", "press tab\nDONE"];
                let call = Call::start(ok(&["tidy up", "", "press tab"]), replies).await;
                let desk = &call.world.desk;
                desk.jobs_take.set(Duration::from_secs(1));
                call.say().await;
                // It ends while they make a noise, and then another program acts.
                call.hear(speech(1500)).await;
                let program = desk.take_turn().unwrap();
                call.hear(quiet(700)).await;
                assert!(call.model.prompt(1).contains("Delegated task #1 ended: done"));
                assert_eq!((desk.rooms.get(), call.lines().len()), (0, 0));
                call.hear(speech(600)).await;
                call.hear(quiet(600)).await;
                assert_eq!((desk.rooms.get(), call.lines().len()), (1, 0));
                drop(program);
                call.hear(quiet(100)).await;
                assert_eq!(call.lines(), ["press tab"]);
            })
            .await;
    }

    /// Words have a place beside the job, and the last one never comes to its line.
    #[tokio::test(start_paused = true)]
    async fn what_does_nothing_on_the_screen_stops_no_job() {
        let long = "It is ten past nine, and the letter from Ana that you were waiting for has come this morning.";
        for (reply, shown) in [
            (format!("DONE {long}"), Some(long)),
            (format!("answer \"{long}\"\ncircle 100 50 30\nclear"), None),
            ("unlearn \"Figma\"\npress tab".into(), None),
        ] {
            LocalSet::new()
                .run_until(async {
                    let replies = ["delegate \"look in the mail\"\nDONE", &reply, "DONE"];
                    let call = Call::start(ok(&["look in the mail", "what is new"]), replies).await;
                    let desk = &call.world.desk;
                    desk.jobs_take.set(Duration::from_secs(60));
                    call.say().await;
                    call.news();
                    call.say().await;
                    assert!(desk.is_acting() && desk.rooms.get() == 0, "{reply}");
                    assert_eq!(call.news().contains(&says(long)), shown.is_some(), "{reply}");
                })
                .await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn tells_how_a_delegated_job_ended_when_nobody_talks() {
        LocalSet::new()
            .run_until(async {
                let delegate = "delegate \"tidy up\"\nDONE On it.";
                let call = Call::start(ok(&["tidy the desktop"]), [delegate, "It is tidy now."]).await;
                call.say().await;
                assert_eq!(call.model.turns(), 2);
                assert!(
                    call.model
                        .prompt(1)
                        .contains("[Freefall note] Delegated task #1 ended: done: tidy up")
                );
                assert_eq!(call.news()[4..], [says("On it."), says("It is tidy now.")]);
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_model_that_does_not_answer_is_a_failure_and_the_next_one_works() {
        LocalSet::new()
            .run_until(async {
                let replies = [Reply::from(ModelError::other("no network")), "Hi!".into()];
                let call = Call::start(ok(&["hello", "hello"]), replies).await;
                call.say().await;
                let failure = Failure::because("no network");
                assert_eq!(call.news().last(), Some(&News::Failed(failure)));
                call.say().await;
                assert_eq!(call.news().last(), Some(&says("Hi!")));
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_transcription_is_told_and_the_next_one_works() {
        LocalSet::new()
            .run_until(async {
                let words = [Err(SpeechError::Status(500)), Ok("hello".into())];
                let call = Call::start(words, ["Hi!"]).await;
                call.say().await;
                assert_eq!(call.news().last(), Some(&says("speech-to-text failed: HTTP 500")));
                assert_eq!(
                    call.world.desk.notes.borrow()[1],
                    "NotHeard(\"speech-to-text failed: HTTP 500\")"
                );
                call.say().await;
                assert_eq!(call.news().last(), Some(&says("Hi!")));
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn ends_with_its_handle() {
        LocalSet::new()
            .run_until(async {
                let call = Call::start(ok(&["type hello"]), [PRESS]).await;
                call.world.desk.takes.set(Duration::from_secs(9));
                call.say().await;
                assert!(call.world.desk.is_acting());
                drop(call.live);
                sleep(Duration::from_millis(1)).await;
                assert!(!call.world.desk.is_acting());
            })
            .await;
    }
}
