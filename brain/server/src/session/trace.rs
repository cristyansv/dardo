//! What comes of an order of the user, noted while it is carried out. Whoever
//! works for it holds its [`Trace`], and when the last one lets go, the app
//! hears of it and the record gets a line. Nothing here changes what is done.

use std::cell::RefCell;
use std::mem::take;
use std::rc::{Rc, Weak};
use std::time::{Duration, SystemTime};

use freefall_data::{By, Did, End, Entry, MAX_SAID, Moment, Record, Times, counted, without_texts};
use freefall_kernel::clock::seconds;
use freefall_kernel::job::off_thread;
use freefall_kernel::{Frame, FrameRing, Look, SessionClock};
use freefall_lines::Command;
use freefall_picture::{Gray, VISIBLY};
use freefall_planner::{Ended, Journal, Posted};
use freefall_protocol::brain::Order;
use freefall_protocol::ev;
use freefall_text::text::len;
use serde_json::Value;
use tokio::task::spawn_local;

use super::refusal::Refusal;
use super::wire::Wire;
use super::workplace::acts_on_an_app;

/// The orders of one session.
pub struct Traces {
    record: Rc<Record>,
    /// To an app that shows them.
    wire: Option<Rc<Wire>>,
    clock: SessionClock,
    ring: Rc<FrameRing>,
    /// So long an app may take to show what a line did.
    reacts_within: Duration,
    /// Those that somebody works for.
    open: RefCell<Vec<Weak<Worker>>>,
}

/// One of them. It is empty when nobody wants to hear of it, and for whoever
/// works for nobody's order.
#[derive(Clone, Default)]
pub struct Trace(Option<Rc<Worker>>);

/// When something was said or typed, and how long each part took from then on.
#[derive(Debug, Clone)]
pub struct Came {
    /// On the clock of the session.
    at: f64,
    ms: Times,
    talk: Option<Talk>,
}

/// From when they began to talk until a model got their words.
#[derive(Debug, Clone)]
pub struct Talk {
    /// On the clock of the session.
    began: f64,
    ms: Option<i64>,
    /// What a model could see when they began, and what it saw with their
    /// words, until somebody compares the two.
    before: Option<Rc<Frame>>,
    after: Option<Rc<Frame>>,
    /// In millionths of the screen.
    changed: Option<i64>,
}

/// One of the [`Times`]. The first time counts.
pub type Part = fn(&mut Times) -> &mut Option<i64>;
pub const WORDS: Part = |ms| &mut ms.words;
pub const REQUEST: Part = |ms| &mut ms.request;
pub const LETTERS: Part = |ms| &mut ms.letters;
const ACTION: Part = |ms| &mut ms.action;

/// All that work for one order. When this goes, it is over.
struct Worker {
    traces: Rc<Traces>,
    draft: Rc<RefCell<Draft>>,
}

/// What is known of it so far. The app and the record get it when this goes:
/// somebody may still look whether its last line changed something.
struct Draft {
    /// `None`: it was off when they gave the order. Nothing of it is kept then,
    /// also when it is on by the end.
    record: Option<Rc<Record>>,
    wire: Option<Rc<Wire>>,
    at: Moment,
    came: Came,
    said: String,
    /// They may have said a password.
    is_secret: bool,
    by: By,
    app: Option<String>,
    did: Vec<Did>,
    /// The lines as they were written, for no longer than the order takes.
    written: Vec<String>,
    /// The last of them that the app did.
    last: Option<usize>,
    /// `None`: nobody said it yet.
    ended: Option<End>,
    why: Option<String>,
}

impl Came {
    pub fn at(at: f64) -> Came {
        Came {
            at,
            ms: Times::default(),
            talk: None,
        }
    }

    pub fn now(clock: SessionClock) -> Came {
        Came::at(clock.now())
    }

    /// They talked, and fell silent `at` this time.
    pub fn said(at: f64, talk: Option<Talk>) -> Came {
        Came { talk, ..Came::at(at) }
    }

    pub fn marks(&mut self, part: Part, now: f64) {
        let ms = self.until(now);
        part(&mut self.ms).get_or_insert(ms);
    }

    /// A model gets this now, and sees `shown`.
    pub fn asks(&mut self, shown: Option<&Rc<Frame>>, now: f64) {
        if let (Some(talk), None) = (&mut self.talk, self.ms.request) {
            (talk.ms, talk.after) = (Some(whole(now - talk.began)), shown.cloned());
        }
        self.marks(REQUEST, now);
    }

    /// To be compared, but not before the model replies: until then its request
    /// may not be out.
    fn screens(&mut self) -> Option<(Rc<Frame>, Rc<Frame>)> {
        self.ms.letters?;
        let talk = self.talk.as_mut()?;
        talk.before.take().zip(talk.after.take())
    }

    fn until(&self, now: f64) -> i64 {
        whole(now - self.at)
    }
}

impl Talk {
    /// `before`: what a model could see `at` that time.
    pub fn begins(at: f64, before: Option<Rc<Frame>>) -> Talk {
        Talk {
            began: at,
            ms: None,
            before,
            after: None,
            changed: None,
        }
    }
}

/// One order in the words of both, unless they are so many that somebody only
/// talks in the room.
fn both(before: &str, more: &str) -> String {
    let all = format!("{before} {more}");
    if len(&all) <= MAX_SAID { all } else { more.into() }
}

/// In milliseconds.
fn whole(seconds: f64) -> i64 {
    (seconds * 1000.0).round().max(0.0) as i64
}

/// How much of the screen is another one, in millionths.
async fn changed(before: &Frame, after: &Frame) -> Option<i64> {
    if !before.same_size(after) {
        return None;
    }
    let (before, after) = (before.jpeg.clone(), after.jpeg.clone());
    off_thread(move || {
        // The app says so when nothing changed.
        if before == after {
            return Some(0);
        }
        let (before, after) = (Gray::from_jpeg(&before).ok()?, Gray::from_jpeg(&after).ok()?);
        let share = before.changed(&after, before.whole(), VISIBLY);
        Some((share * 1e6).round() as i64)
    })
    .await
}

impl Traces {
    /// `wire`: to an app that shows them. `ring`: where the screen shows what a
    /// line did.
    pub fn new(
        record: Rc<Record>,
        wire: Option<Rc<Wire>>,
        clock: SessionClock,
        ring: Rc<FrameRing>,
        reacts_within: Duration,
    ) -> Rc<Traces> {
        Rc::new(Traces {
            record,
            wire,
            clock,
            ring,
            reacts_within,
            open: RefCell::default(),
        })
    }

    /// Whether they want a record.
    pub fn is_on(&self) -> bool {
        self.record.is_on()
    }

    /// The user wants this now. `said`: in their words, when they are known.
    /// `app`: the one in front.
    pub fn begins(self: &Rc<Self>, said: &str, by: By, app: Option<String>, came: Came) -> Trace {
        let record = self.is_on().then(|| self.record.clone());
        if record.is_none() && self.wire.is_none() {
            return Trace::default();
        }
        let ago = seconds(self.clock.now() - came.at);
        let draft = Draft {
            record,
            wire: self.wire.clone(),
            at: (SystemTime::now() - ago).into(),
            came,
            said: said.into(),
            is_secret: false,
            by,
            app,
            did: vec![],
            written: vec![],
            last: None,
            ended: None,
            why: None,
        };
        let worker = Rc::new(Worker {
            traces: self.clone(),
            draft: Rc::new(draft.into()),
        });
        let mut open = self.open.borrow_mut();
        open.retain(|worker| worker.strong_count() > 0);
        open.push(Rc::downgrade(&worker));
        Trace(Some(worker))
    }

    /// Whoever works for the user stops, but for this one.
    pub fn stopped(&self, how: End, but: &Trace) {
        for worker in self.open.borrow().iter().filter_map(Weak::upgrade) {
            let trace = Trace(Some(worker));
            if !trace.is(but) {
                trace.ends(how);
            }
        }
    }
}

impl Trace {
    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    /// Nobody knows yet what they said.
    pub fn is_wordless(&self) -> bool {
        self.0
            .as_ref()
            .is_some_and(|worker| worker.draft.borrow().said.is_empty())
    }

    /// That is what they had said.
    pub fn says(&self, words: &str) {
        self.with(|draft, now| {
            draft.said = words.into();
            draft.came.marks(WORDS, now);
        });
    }

    /// How the next order is said when they say more before this one is over.
    /// While nothing was done for it, that is one order.
    pub fn with_more(&self, words: &str) -> String {
        let is_open = self.0.as_ref().filter(|_| self.did_nothing());
        is_open.map_or_else(|| words.into(), |worker| both(&worker.draft.borrow().said, words))
    }

    /// What they had said `before` it is done with it.
    pub fn takes_along(&self, before: &str) {
        self.with(|draft, _| draft.said = both(before, &draft.said));
    }

    pub fn marks(&self, part: Part) {
        self.times(|came, now| came.marks(part, now));
    }

    pub fn times(&self, change: impl FnOnce(&mut Came, f64)) {
        self.with(|draft, now| change(&mut draft.came, now));
    }

    /// Whoever works for it, when there is a record of it.
    fn recorded(&self) -> Option<&Rc<Worker>> {
        self.0.as_ref().filter(|worker| worker.draft.borrow().record.is_some())
    }

    /// Sees how much of the screen changed while they talked. Nobody waits for
    /// that but the record.
    pub fn compares(&self) {
        let Some(worker) = self.recorded() else { return };
        let draft = worker.draft.clone();
        let Some((before, after)) = draft.borrow_mut().came.screens() else {
            return;
        };
        spawn_local(async move {
            let changed = changed(&before, &after).await;
            if let Some(talk) = &mut draft.borrow_mut().came.talk {
                talk.changed = changed;
            }
        });
    }

    /// The user was asked about a line, for so many seconds.
    pub fn waited(&self, time: f64) {
        self.with(|draft, _| {
            let ms = &mut draft.came.ms;
            if ms.action.is_none() {
                *ms.waited.get_or_insert(0) += (time * 1000.0).round() as i64;
            }
        });
    }

    /// Something of it goes where a password belongs.
    pub fn hides_words(&self) {
        self.with(|draft, _| draft.is_secret = true);
    }

    /// A line had its turn.
    pub fn did(&self, cmd: &Command, line: &Ended) {
        self.with(|draft, now| {
            let at = line.posted.map_or(now, |posted| posted.at);
            let ms = draft.came.until(at);
            if line.posted.is_some() {
                draft.last = Some(draft.did.len());
                if cmd.acts() {
                    draft.came.marks(ACTION, at);
                }
            }
            let did = match line.ran() {
                true => Did::ran(&line.line, line.on.as_deref(), ms),
                false => Did::did_not_run(&line.line, &line.how.to_string(), ms),
            };
            draft.adds(&line.line, did);
        });
    }

    /// One that was nothing for the app.
    pub fn did_itself(&self, line: &str) {
        self.with(|draft, now| draft.adds(line, Did::ran(line, None, draft.came.until(now))));
    }

    /// One that never got its turn.
    pub fn refused(&self, line: &str, why: &str) {
        self.with(|draft, now| draft.adds(line, Did::did_not_run(line, why, draft.came.until(now))));
    }

    pub fn did_nothing(&self) -> bool {
        self.0
            .as_ref()
            .is_none_or(|worker| worker.draft.borrow().did.is_empty())
    }

    /// Somebody waited until the screen showed what the last line did.
    pub fn looked(&self, look: Look) {
        self.with(|draft, _| {
            if let Some(last) = draft.last {
                draft.did[last].looked(look);
            }
        });
    }

    /// Sees whether the last line changes something on the screen in the time
    /// that an app has for that. Only the record is worth that wait.
    fn watches(&self, posted: Posted) {
        let Some(worker) = self.recorded() else { return };
        let (traces, draft) = (worker.traces.clone(), worker.draft.clone());
        let Some(last) = draft.borrow().last else { return };
        spawn_local(async move {
            let since = seconds(traces.clock.now() - posted.at);
            let left = traces.reacts_within.saturating_sub(since);
            let ring = &traces.ring;
            let changed = ring.wait_change_after(posted.at, left, posted.client_at).await;
            // While the app keeps the screen back, nobody can tell.
            let is_seen = || {
                ring.find(|frame| frame.shows_after(posted.at, posted.client_at))
                    .is_some()
            };
            if changed.is_none() && is_seen() {
                draft.borrow_mut().did[last].changed_nothing();
            }
        });
    }

    pub fn ends(&self, how: End) {
        self.with(|draft, _| {
            draft.ends(how);
        });
    }

    /// Who says only the start of the reason that is there adds nothing to it.
    pub fn fails(&self, why: &str) {
        self.with(|draft, _| {
            let is_known = draft.why.as_ref().is_some_and(|known| known.starts_with(why));
            if draft.ends(End::Failed) && !is_known {
                draft.why = Some(why.into());
            }
        });
    }

    /// Nobody works for it when it could not begin.
    pub fn unless_begun<T>(&self, begun: Result<T, Refusal>) -> Result<T, Refusal> {
        begun.inspect_err(|refusal| self.fails(&refusal.to_string()))
    }

    fn is(&self, other: &Trace) -> bool {
        matches!((&self.0, &other.0), (Some(one), Some(other)) if Rc::ptr_eq(one, other))
    }

    /// `f64`: now, on the clock of the session.
    fn with(&self, change: impl FnOnce(&mut Draft, f64)) {
        if let Some(worker) = &self.0 {
            change(&mut worker.draft.borrow_mut(), worker.traces.clock.now());
        }
    }
}

impl Draft {
    fn adds(&mut self, written: &str, did: Did) {
        self.written.push(written.into());
        self.did.push(did);
    }

    /// The last one to say it is right, but a stop stays one, and a failure is
    /// none that went well. The answer is whether this one counts.
    fn ends(&mut self, how: End) -> bool {
        let weight = |end: End| (end.is_stop(), end == End::Failed);
        let counts = self
            .ended
            .is_none_or(|before| !before.is_stop() && weight(how) >= weight(before));
        if counts {
            self.ended = Some(how);
        }
        counts
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let mut draft = self.draft.borrow_mut();
        draft.came.ms.end = draft.came.until(self.traces.clock.now());
    }
}

impl Drop for Draft {
    fn drop(&mut self) {
        let said = take(&mut self.said);
        let entry = Entry {
            at: self.at.clone(),
            said: if self.is_secret { counted(&said) } else { said },
            by: self.by,
            app: self.app.take(),
            did: take(&mut self.did),
            ended: self.ended.unwrap_or(End::Stopped),
            why: self.why.take().map(|why| without_texts(&why, &self.written)),
            ms: self.came.ms,
            talk_ms: self.came.talk.as_ref().and_then(|talk| talk.ms),
            changed: self.came.talk.as_ref().and_then(|talk| talk.changed),
        };
        if let Some(wire) = &self.wire {
            wire.tell(ev::ORDER_ENDED, &Order::from(entry.clone()));
        }
        if let Some(record) = &self.record {
            record.add(entry);
        }
    }
}

/// The journal of a run, whose lines are for this order.
pub struct Traced {
    journal: Rc<dyn Journal>,
    trace: Trace,
    /// The lines reach an app.
    acts: bool,
}

impl Traced {
    pub fn new(journal: Rc<dyn Journal>, trace: Trace, acts: bool) -> Traced {
        Traced { journal, trace, acts }
    }
}

impl Journal for Traced {
    fn note(&self, what: &'static str, details: Value) {
        self.journal.note(what, details);
    }

    fn asks(&self) {
        self.trace.marks(REQUEST);
    }

    fn writes(&self) {
        self.trace.marks(LETTERS);
    }

    fn rejected(&self, line: &str, why: &str) {
        self.trace.refused(line, why);
    }

    fn ended(&self, cmd: &Command, line: &Ended) {
        self.trace.did(cmd, line);
        if let Some(posted) = line.posted.filter(|_| self.acts && line.ran() && acts_on_an_app(cmd)) {
            self.trace.watches(posted);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::iter::from_fn;

    use freefall_kernel::Frame;
    use freefall_kernel::connection::Message;
    use freefall_lines::Grammar;
    use freefall_planner::How;
    use tempfile::TempDir;
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
    use tokio::time::sleep;

    use super::*;
    use crate::session::testing::{came, event};

    struct World {
        traces: Rc<Traces>,
        record: Rc<Record>,
        app: RefCell<UnboundedReceiver<Message>>,
        _home: TempDir,
    }

    impl World {
        /// The user wants a record.
        fn new() -> World {
            let home = tempfile::tempdir().unwrap();
            let record = Rc::new(Record::in_folder(home.path()));
            record.keep(true);
            let (out, app) = unbounded_channel();
            let clock = SessionClock::start();
            let wire = Rc::new(Wire::new("s_1".into(), clock, out));
            World {
                traces: Traces::new(record.clone(), Some(wire), clock, Rc::new(FrameRing::new(8)), REACTS),
                record,
                app: app.into(),
                _home: home,
            }
        }

        fn begins(&self, said: &str) -> Trace {
            let came = Came::now(self.traces.clock);
            self.traces.begins(said, By::Typed, Some("Mail".into()), came)
        }

        /// The app did it now.
        fn runs(&self, trace: &Trace, line: &str) {
            let cmd = Grammar::default().read(line).unwrap().unwrap();
            let posted = Some(Posted {
                at: self.traces.clock.now(),
                client_at: None,
            });
            let ended = Ended {
                line: line.into(),
                on: None,
                how: How::Ran,
                posted,
            };
            Traced::new(Rc::new(()), trace.clone(), true).ended(&cmd, &ended);
        }

        fn shows(&self, changed: bool) {
            let mut frame = Frame::new([0], 100, 100, self.traces.clock.now());
            frame.changed = changed;
            self.traces.ring.push(frame);
        }

        /// The orders that the app was told of since the last time.
        fn told(&self) -> Vec<Order> {
            let mut app = self.app.borrow_mut();
            let told = from_fn(|| app.try_recv().ok()).map(|message| {
                let (kind, order) = event(message);
                assert_eq!(kind, "order.ended");
                serde_json::from_value(order).unwrap()
            });
            told.collect()
        }

        /// The only order there is.
        fn order(&self) -> Entry {
            let mut orders = self.record.all().unwrap();
            assert_eq!(orders.len(), 1);
            orders.remove(0)
        }
    }

    const REACTS: Duration = Duration::from_millis(1500);

    fn after(ms: u64) -> impl Future<Output = ()> {
        sleep(Duration::from_millis(ms))
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn an_order_is_written_down_once_nobody_works_for_it() {
        let world = World::new();
        let trace = world.begins("next tab");
        after(300).await;
        trace.marks(REQUEST);
        after(600).await;
        trace.marks(LETTERS);
        trace.marks(LETTERS);
        after(100).await;
        world.runs(&trace, "press control+tab");
        let job = trace.clone();
        trace.ends(End::Done);
        drop(trace);
        after(50).await;
        world.shows(true);
        after(2950).await;
        assert!(world.record.all().unwrap().is_empty(), "somebody works for it");
        drop(job);
        after(1).await;
        let entry = world.order();
        assert_eq!(
            (&*entry.said, entry.by, entry.ended),
            ("next tab", By::Typed, End::Done)
        );
        assert_eq!(entry.app.as_deref(), Some("Mail"));
        let expected = Times {
            words: None,
            request: Some(300),
            letters: Some(900),
            action: Some(1000),
            waited: None,
            end: 4000,
        };
        assert_eq!(entry.ms, expected);
        assert_eq!(came(&entry), ["press control+tab: ok"]);
        assert_eq!(world.told(), [Order::from(entry)], "the app hears the same");
    }

    /// Nobody waits for that: the order is over, and its last line may still
    /// change something.
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_line_that_changes_nothing_on_the_screen_says_so() {
        for (line, changes, expected) in [
            ("click 1 2", Some(true), "click 1 2: ok"),
            ("click 1 2", Some(false), "click 1 2: nothing changed"),
            // The app keeps the screen back.
            ("click 1 2", None, "click 1 2: ok"),
            // Nobody sees that.
            ("press volumeup", Some(false), "press volumeup: ok"),
        ] {
            let world = World::new();
            world.shows(true);
            after(100).await;
            let trace = world.begins("do it");
            world.runs(&trace, line);
            drop(trace);
            after(400).await;
            if let Some(changed) = changes {
                world.shows(changed);
            }
            after(1200).await;
            let order = world.order();
            assert_eq!(came(&order), [expected], "{changes:?}");
            assert_eq!(order.ms.end, 0, "it was over then");
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn how_it_ended_is_what_the_last_one_said_unless_it_went_wrong() {
        for (ends, expected) in [
            (&[][..], End::Stopped),
            (&[End::Silent, End::Done], End::Done),
            (&[End::Done, End::Failed], End::Failed),
            (&[End::Failed, End::Done], End::Failed),
            (&[End::Failed, End::ByEsc], End::ByEsc),
            (&[End::ByEsc, End::Failed], End::ByEsc),
            (&[End::ByVoice, End::Stopped], End::ByVoice),
        ] {
            let world = World::new();
            let trace = world.begins("do it");
            for &end in ends {
                match end {
                    End::Failed => trace.fails("no network"),
                    end => trace.ends(end),
                }
            }
            drop(trace);
            let entry = world.order();
            assert_eq!(entry.ended, expected, "{ends:?}");
            let failed = ends.contains(&End::Failed) && ends[0] != End::ByEsc;
            assert_eq!(entry.why.is_some(), failed, "{ends:?}");
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_stop_is_for_all_that_somebody_works_for() {
        let world = World::new();
        drop(world.begins("over"));
        let [one, other, stops] = ["one", "other", "stop them"].map(|said| world.begins(said));
        world.traces.stopped(End::ByVoice, &stops);
        world.traces.stopped(End::ByEsc, &Trace::default());
        for trace in [one, other, stops] {
            trace.ends(End::Done);
        }
        let ends = [End::Stopped, End::ByVoice, End::ByVoice, End::ByEsc];
        let ended: Vec<_> = world.record.all().unwrap().iter().map(|entry| entry.ended).collect();
        assert_eq!(ended, ends);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn only_the_wait_before_the_first_action_counts() {
        let world = World::new();
        let trace = world.begins("send it");
        after(4000).await;
        trace.waited(3.5);
        world.runs(&trace, "press return");
        trace.waited(20.0);
        drop(trace);
        after(50).await;
        world.shows(true);
        after(1).await;
        let ms = world.order().ms;
        assert_eq!((ms.action, ms.waited), (Some(4000), Some(3500)));
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn words_that_can_be_a_password_are_only_counted() {
        let world = World::new();
        let trace = world.begins("log me in with hunter2");
        trace.hides_words();
        trace.fails("“hunter2” is wrong");
        drop(trace);
        let entry = world.order();
        assert_eq!(
            (&*entry.said, entry.why.as_deref()),
            ("(22 letters)", Some("(18 letters)"))
        );
    }

    /// Nobody waits then until the screen shows what its last line did.
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn while_the_record_is_off_the_app_hears_of_it_and_nothing_is_kept() {
        let world = World::new();
        world.record.keep(false);
        world.shows(true);
        let trace = world.begins("log me in with hunter2");
        // They want one from now on.
        world.record.keep(true);
        trace.hides_words();
        world.runs(&trace, "type \"hunter2\"");
        trace.looked(Look {
            first: None,
            last: None,
            look: 5,
            then: None,
        });
        trace.ends(End::Done);
        drop(trace);
        let told = world.told();
        let [order] = &told[..] else { panic!("{told:?}") };
        assert_eq!((&*order.said, order.ended), ("(22 letters)", End::Done));
        assert_eq!((&*order.did[0].line, &*order.did[0].how), ("type (7 letters)", "ok"));
        after(3000).await;
        assert!(world.record.all().unwrap().is_empty() && world.told().is_empty());
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn nothing_is_noted_when_nobody_wants_to_hear_of_it() {
        let world = World::new();
        world.record.keep(false);
        let traces = &world.traces;
        let alone = Traces::new(world.record.clone(), None, traces.clock, traces.ring.clone(), REACTS);
        let trace = alone.begins("do it", By::Typed, None, Came::now(traces.clock));
        assert!(trace.is_empty());
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn what_they_add_before_anything_was_done_is_one_order() {
        let world = World::new();
        let trace = world.begins("Open Notes");
        assert_eq!(trace.with_more("and write hello"), "Open Notes and write hello");
        let long = "a".repeat(MAX_SAID);
        assert_eq!(trace.with_more(&long), long, "somebody talks in the room");
        world.runs(&trace, "open \"Notes\"");
        assert_eq!(trace.with_more("and write hello"), "and write hello");
        assert_eq!(Trace::default().with_more("next tab"), "next tab");
    }
}
