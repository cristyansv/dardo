//! The order that is under way in a conversation, for the record and for an app
//! that shows them.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use freefall_data::{By, End};
use freefall_live::{Answer, Eyes, News, Note, Ordered};
use freefall_speech::is_stop;

use super::trace::{Came, LETTERS, Part, Talk, Trace, WORDS};
use super::workplace::Workplace;

pub struct Spoken {
    place: Rc<Workplace>,
    /// Since they began to talk, until all is done. `None`: nobody wants a
    /// record.
    talk: RefCell<Option<Talk>>,
    /// They say something, and may go on. It is no order yet.
    came: RefCell<Option<Came>>,
    /// The order under way. It is empty when there is none.
    trace: RefCell<Trace>,
    /// Something was at work when they began to talk.
    was_busy: Cell<bool>,
}

impl Spoken {
    /// `trace`: what the conversation is for, when that is known.
    pub fn new(place: Rc<Workplace>, trace: Trace) -> Spoken {
        Spoken {
            place,
            talk: RefCell::default(),
            came: RefCell::default(),
            trace: trace.into(),
            was_busy: Cell::default(),
        }
    }

    pub fn was_busy(&self) -> bool {
        self.was_busy.get()
    }

    pub fn trace(&self) -> Trace {
        self.trace.borrow().clone()
    }

    /// For something that a model does now. A model that hears them may begin
    /// before anybody knows what they said, and one that was told how a job ended
    /// goes on by itself.
    pub fn works(&self) -> Trace {
        if self.trace.borrow().is_empty() {
            self.trace.replace(self.orders(""));
        }
        self.trace()
    }

    /// They said "cancel". It ends what was under way, and is an order of its own
    /// for what an app asks.
    pub fn cancels(&self, words: &str) -> Trace {
        self.trace.replace(self.orders(words));
        self.trace()
    }

    pub fn hears(&self, news: &News) {
        match news {
            News::Talking(true) => {
                self.was_busy.set(self.place.floor.is_busy());
                self.came.take();
                self.talk.replace(self.begins());
                if self.trace.borrow().is_wordless() {
                    self.ends(End::WentOn);
                }
            }
            News::Talking(false) => {
                self.came
                    .borrow_mut()
                    .get_or_insert_with(|| Came::now(self.place.clock));
            }
            News::Heard { complete: false, .. } => self.marks(WORDS),
            News::Heard {
                words, complete: true, ..
            } => self.wants(words),
            News::Through => {
                self.came.take();
                self.talk.take();
                self.ends(End::Done);
            }
            _ => {}
        }
    }

    pub fn notes(&self, note: Note<'_>) {
        let trace = self.trace();
        match note {
            Note::Silent(since) => {
                let talk = self.talk.borrow().clone();
                self.came.replace(Some(Came::said(self.place.clock.at(since), talk)));
            }
            Note::NotHeard(why) => {
                self.orders("").fails(why);
            }
            Note::Asks(shown) => self.times(|came, now| came.asks(shown, now)),
            Note::Writes => {
                self.marks(LETTERS);
                self.trace.borrow().compares();
            }
            // The line itself comes with what it did.
            Note::Names(_) => {}
            Note::Did(line) => trace.did_itself(line),
            Note::Refused { line, why } => trace.refused(line, why),
            Note::Looked(look) => trace.looked(look),
            Note::Answered(answer) => match answer {
                Answer::Asked(_) => self.ends(End::Asked),
                Answer::Given(words) if words.is_empty() && trace.did_nothing() => self.ends(End::Silent),
                Answer::Given(_) => self.ends(End::Done),
                Answer::GaveUp(failure) => self.fails(&failure.to_string()),
                _ => self.fails(&answer.problem().map_or("".into(), |problem| problem.to_string())),
            },
            Note::Ordered(Ordered::Done(_) | Ordered::Waits { .. } | Ordered::Nothing) => self.ends(End::Done),
            Note::Ordered(Ordered::Failed(why)) => self.fails(why),
            // A model reads them now.
            Note::Ordered(Ordered::Unknown { .. }) => {}
        }
    }

    /// They have finished, and that is what they said.
    fn wants(&self, words: &str) {
        // What it stops hears of it from the desk.
        if is_stop(words) {
            return self.ends(End::ByVoice);
        }
        if self.trace.borrow().is_wordless() {
            return self.trace.borrow().says(words);
        }
        let words = self.trace.borrow().with_more(words);
        self.ends(End::WentOn);
        self.trace.replace(self.orders(&words));
    }

    fn orders(&self, words: &str) -> Trace {
        let clock = self.place.clock;
        let mut came = self.came.take().unwrap_or_else(|| Came::now(clock));
        if !words.is_empty() {
            came.marks(WORDS, clock.now());
        }
        let trace = self.place.orders(words, By::Voice, came);
        // The model may have replied before they were through.
        trace.compares();
        trace
    }

    /// Nobody looks at the screen for it while the record is off.
    fn begins(&self) -> Option<Talk> {
        let (screen, clock) = (&self.place.screen, self.place.clock);
        let shown = || Eyes::new(screen.ring.clone(), screen.hold.clone(), clock).look();
        let is_kept = self.place.traces.is_on();
        is_kept.then(|| Talk::begins(clock.now(), shown()))
    }

    fn ends(&self, how: End) {
        self.trace.take().ends(how);
    }

    fn fails(&self, why: &str) {
        self.trace.take().fails(why);
    }

    fn marks(&self, part: Part) {
        self.times(|came, now| came.marks(part, now));
    }

    /// Of what they say now, or of the order under way.
    fn times(&self, change: impl FnOnce(&mut Came, f64)) {
        match self.came.borrow_mut().as_mut() {
            Some(came) => change(came, self.place.clock.now()),
            None => self.trace.borrow().times(change),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use freefall_kernel::testing::ScriptedModel;
    use freefall_kernel::{Config, Frame, Look};
    use freefall_live::{Desk, Failure};
    use freefall_picture::Picture;
    use serde_json::json;
    use tokio::time::{Instant, sleep};

    use super::*;
    use crate::session::testing::{HEIGHT, WIDTH, World, came};

    /// A conversation, and a user who wants a record of it.
    async fn live() -> (World, Rc<dyn Desk>) {
        let config = Config {
            live_provider: "claude-code:m".into(),
            risk_threshold: 1.1,
            ..Config::default()
        };
        let model = ScriptedModel::new(["press tab\ndone \"did it\"\n"]);
        let world = World::with(json!({"mode": "drive", "capabilities": ["cancel"]}), model, config);
        world.services.record.keep(true);
        world.session.live.start(None, false);
        after(1000).await;
        let desk = world.services.finder.borrow().as_ref().unwrap().desk.clone();
        (world, desk)
    }

    fn after(ms: u64) -> impl Future<Output = ()> {
        sleep(Duration::from_millis(ms))
    }

    /// Nobody waits any more for what a line changes on the screen.
    fn all_is_seen() -> impl Future<Output = ()> {
        after(2000)
    }

    fn heard(words: &str, complete: bool) -> News {
        News::Heard {
            words: words.into(),
            complete,
            goes_on: false,
        }
    }

    fn given(words: &str) -> Answer {
        Answer::Given(words.into())
    }

    /// What they said, each time, and how it ended.
    fn ended(world: &World) -> Vec<(String, End)> {
        world
            .orders()
            .into_iter()
            .map(|order| (order.said, order.ended))
            .collect()
    }

    fn over<const N: usize>(expected: [(&str, End); N]) -> Vec<(String, End)> {
        expected.map(|(said, ended)| (said.into(), ended)).into()
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn an_order_begins_with_the_last_sound_of_it() {
        let (world, desk) = live().await;
        desk.tell(News::Talking(true));
        after(900).await;
        desk.note(Note::Silent(Instant::now() - Duration::from_millis(150)));
        after(200).await;
        desk.tell(heard("Check the", false));
        after(100).await;
        desk.tell(News::Talking(false));
        desk.tell(heard("Check the box", true));
        desk.note(Note::Asks(None));
        after(600).await;
        desk.note(Note::Writes);
        let turn = desk.take_turn().unwrap();
        turn.act("press tab").await.unwrap();
        drop(turn);
        after(300).await;
        let look = Look {
            first: Some(20),
            last: Some(20),
            look: 300,
            then: Some(0.0),
        };
        desk.note(Note::Looked(look));
        desk.note(Note::Asks(None));
        desk.note(Note::Did("wait 5"));
        desk.note(Note::Refused {
            line: "click @t9",
            why: "unknown ref t9",
        });
        desk.note(Note::Answered(&given("Checked.")));
        desk.tell(News::Through);
        all_is_seen().await;
        let orders = world.orders();
        assert_eq!(ended(&world), over([("Check the box", End::Done)]));
        let expected = ["press tab: ok", "wait 5: ok", "click @t9: unknown ref t9"];
        assert_eq!(
            (orders[0].by, came(&orders[0])),
            (By::Voice, expected.map(String::from).into())
        );
        assert_eq!(json!(orders[0].did)[0]["looks"], json!([look]));
        let ms = &orders[0].ms;
        assert_eq!((ms.words, ms.request, ms.letters), (Some(350), Some(450), Some(1050)));
        assert_eq!((ms.action, ms.end), (Some(1055), 1355));
    }

    /// It ends the one before it, and what it did beside that has its own place.
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_cancel_is_an_order_of_its_own() {
        let (world, desk) = live().await;
        desk.tell(heard("Check the box", true));
        let turn = desk.take_turn().unwrap();
        turn.act("press tab").await.unwrap();
        drop(turn);
        all_is_seen().await;
        desk.tell(News::Talking(true));
        desk.note(Note::Silent(Instant::now()));
        after(300).await;
        desk.tell(News::Talking(false));
        desk.tell(heard("Cancela", true));
        let cancel = desk.cancel("Cancela", false).unwrap();
        desk.stop().await;
        world.app.fails.borrow_mut().push_back("nothing_to_cancel");
        let ordered = cancel.run.await;
        desk.note(Note::Ordered(&ordered));
        desk.tell(News::Through);
        all_is_seen().await;
        let expected = [("Check the box", End::ByVoice), ("Cancela", End::Done)];
        assert_eq!(ended(&world), over(expected));
        let order = &world.orders()[1];
        assert_eq!(came(order), ["cancel any: error: nothing_to_cancel"]);
        assert_eq!((order.by, order.ms.words), (By::Voice, Some(300)));
    }

    /// White, but for its upper half.
    fn picture(width: usize, height: usize, upper: u8) -> Vec<u8> {
        let half = |level: u8| vec![level; width * height / 2 * 3];
        let rgb = [half(upper), half(255)].concat();
        Picture { width, height, rgb }.to_jpeg(80)
    }

    /// The app sends it.
    fn shows(world: &World, seq: u32, upper: u8) -> Rc<Frame> {
        let screen = &world.place.screen;
        screen.show(seq.into(), seq, &picture(WIDTH, HEIGHT, upper)).unwrap();
        screen.ring.newest().unwrap()
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn it_says_how_much_of_the_screen_changed_while_they_talked() {
        let (world, desk) = live().await;
        let (width, height) = (2 * WIDTH, 2 * HEIGHT);
        let large = Frame::new(picture(width, height, 0), width as u32, height as u32, 0.0).into();
        let black = shows(&world, 90, 0);
        for (n, (shown, replies, changed)) in [
            (&[Some(&black)][..], true, Some(500_000)),
            // They go on, and the model is asked again.
            (&[None, Some(&black)], true, Some(500_000)),
            (&[Some(&black), None], true, None),
            (&[Some(&large)], true, None),
            // Its request may not even be out.
            (&[Some(&black)], false, None),
        ]
        .into_iter()
        .enumerate()
        {
            shows(&world, 100 + n as u32, 255);
            desk.tell(News::Talking(true));
            for shown in shown {
                after(300).await;
                desk.note(Note::Silent(Instant::now()));
                after(100).await;
                desk.note(Note::Asks(*shown));
            }
            desk.tell(heard("Check the box", true));
            if replies {
                desk.note(Note::Writes);
            }
            // What the model sees later is about what it did.
            after(50).await;
            desk.note(Note::Asks(Some(&black)));
            desk.note(Note::Answered(&given("Checked.")));
            after(1).await;
            let order = world.orders().pop().unwrap();
            assert_eq!(
                (order.talk_ms, order.changed),
                (Some(400 * shown.len() as i64), changed),
                "{n}"
            );
        }
        // The same picture is not even opened.
        let white = shows(&world, 200, 255);
        desk.tell(News::Talking(true));
        desk.note(Note::Silent(Instant::now()));
        desk.note(Note::Asks(Some(&white)));
        // It replies before they are through.
        desk.note(Note::Writes);
        desk.tell(heard("Check the box", true));
        desk.note(Note::Answered(&given("Checked.")));
        after(1).await;
        // A job has ended, and the model goes on by itself.
        drop(desk.take_turn().unwrap());
        desk.note(Note::Asks(Some(&white)));
        desk.note(Note::Writes);
        desk.note(Note::Answered(&given("It is ready.")));
        let orders = world.orders().split_off(5);
        let talks = orders.iter().map(|order| (order.talk_ms, order.changed));
        assert_eq!(talks.collect::<Vec<_>>(), [(Some(0), Some(0)), (None, None)]);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn nobody_keeps_a_picture_while_the_record_is_off() {
        let (world, desk) = live().await;
        let screen = shows(&world, 90, 0);
        let kept = Rc::strong_count(&screen);
        for is_on in [false, true] {
            world.services.record.keep(is_on);
            desk.tell(News::Talking(true));
            assert_eq!(Rc::strong_count(&screen), kept + usize::from(is_on));
        }
        desk.tell(News::Through);
        assert_eq!(Rc::strong_count(&screen), kept, "nor when all is done");
        world.place.screen.held(Some("a password".into())).unwrap();
        desk.tell(News::Talking(true));
        assert_eq!(Rc::strong_count(&screen), kept, "nor while the app hides something");
    }

    /// The first two are one, and nothing was done until it was all there.
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn what_they_add_goes_on_with_an_order_until_something_is_done_for_it() {
        let (world, desk) = live().await;
        desk.tell(heard("Open Notes", true));
        desk.tell(News::Talking(true));
        desk.tell(News::Talking(false));
        assert!(world.orders().is_empty(), "it may be about something else");
        after(200).await;
        desk.tell(heard("and write hello", true));
        desk.note(Note::Did("wait 5"));
        desk.tell(heard("in a new one", true));
        desk.note(Note::Answered(&Answer::Asked("Where?".into())));
        desk.tell(heard("at the top", true));
        desk.note(Note::Answered(&Answer::Stuck));
        let expected = [
            ("Open Notes", End::WentOn),
            ("Open Notes and write hello", End::WentOn),
            ("in a new one", End::Asked),
            ("at the top", End::Failed),
        ];
        assert_eq!(ended(&world), over(expected));
        assert_eq!(
            world.orders()[1].ms.words,
            Some(200),
            "it counts from what they said last"
        );
        assert!(world.orders()[3].why.is_some());
    }

    /// The words of the user come from somebody else, and often later.
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_voice_model_may_act_before_anybody_knows_what_they_said() {
        let (world, desk) = live().await;
        desk.tell(News::Talking(true));
        desk.tell(News::Talking(false));
        after(500).await;
        desk.take_turn().unwrap().act("press tab").await.unwrap();
        after(200).await;
        desk.tell(heard("Check the box", true));
        desk.tell(News::Through);
        // It hears of a job that ended, and goes on by itself.
        desk.take_turn().unwrap().act("press space").await.unwrap();
        desk.tell(News::Talking(true));
        all_is_seen().await;
        assert_eq!(ended(&world), over([("Check the box", End::Done), ("", End::WentOn)]));
        let order = &world.orders()[0];
        assert_eq!((order.ms.action, order.ms.words), (Some(505), Some(705)));
        assert_eq!(came(order), ["press tab: ok"]);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_stop_is_no_order_and_ends_the_others() {
        let (world, desk) = live().await;
        desk.tell(heard("Tidy up", true));
        let _job = desk.delegate("tidy up").unwrap();
        desk.note(Note::Answered(&given("On it.")));
        desk.tell(heard("What time is it?", true));
        desk.tell(heard("Stop.", true));
        desk.stop().await;
        after(1).await;
        let mut ended = ended(&world);
        ended.sort_by_key(|(said, _)| said.clone());
        assert_eq!(
            ended,
            over([("Tidy up", End::ByVoice), ("What time is it?", End::ByVoice)])
        );
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_job_that_is_handed_over_is_a_part_of_the_order() {
        let (world, desk) = live().await;
        desk.tell(heard("Check the box", true));
        let job = desk.delegate("check the box").unwrap();
        desk.note(Note::Answered(&given("On it.")));
        assert!(world.orders().is_empty(), "somebody works for it");
        job.ended.await;
        after(1).await;
        assert_eq!(ended(&world), over([("Check the box", End::Done)]));
        assert_eq!(came(&world.orders()[0]), ["press tab: ok", "done (6 letters): ok"]);
    }

    /// The runner notes only what it had.
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_line_that_could_not_even_begin_says_why() {
        let (world, desk) = live().await;
        world.place.screen.held(Some("a password".into())).unwrap();
        desk.tell(heard("Check the box", true));
        let refusal = desk.take_turn().unwrap().act("press tab").await.unwrap_err();
        desk.note(Note::Answered(&given("")));
        let order = world.orders().remove(0);
        assert_eq!(
            (came(&order), order.ended),
            (vec![format!("press tab: {refusal}")], End::Done)
        );
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn what_was_for_somebody_else_and_what_nobody_heard_are_there_too() {
        let (world, desk) = live().await;
        desk.tell(heard("I will call you back, mum", true));
        desk.note(Note::Answered(&given("")));
        desk.note(Note::NotHeard("speech-to-text failed: HTTP 500"));
        let expected = [("I will call you back, mum", End::Silent), ("", End::Failed)];
        assert_eq!(ended(&world), over(expected));
        let why = world.orders().remove(1).why;
        assert_eq!(why.as_deref(), Some("speech-to-text failed: HTTP 500"));
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn what_a_model_gave_up_says_what_it_tried() {
        let (world, desk) = live().await;
        for (said, why) in [
            (
                "Copy the report",
                "It is gone. Tried: Open it: no app; Write (7 letters)",
            ),
            // The model may repeat it.
            ("My password is hunter2", "(53 letters)"),
        ] {
            desk.tell(heard(said, true));
            desk.note(Note::Did("task \"hunter2\""));
            let tried = ["It is gone.", "Open it: no app", "Write hunter2"].map(String::from);
            desk.note(Note::Answered(&Answer::GaveUp(Failure::read(&tried).unwrap())));
            let order = world.orders().pop().unwrap();
            assert_eq!((order.ended, order.why.as_deref()), (End::Failed, Some(why)));
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn an_order_that_needs_no_model_ends_with_its_line() {
        let (world, desk) = live().await;
        world.app.fails.borrow_mut().extend(["no_player", "no_player"]);
        for expected in [End::Failed, End::Failed, End::Done] {
            desk.tell(heard("next song", true));
            let ran = desk.order("next song").unwrap().run.await;
            desk.note(Note::Ordered(&ran));
            assert_eq!(world.orders().pop().unwrap().ended, expected, "{ran:?}");
        }
        let lines: Vec<_> = world.orders().iter().flat_map(came).collect();
        assert_eq!(lines[2], "press nexttrack: ok");
        assert!(lines[0].starts_with("press nexttrack: error: no_player"), "{lines:?}");
    }
}
