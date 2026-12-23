//! What happens becomes what there is to show.

mod drawings;

use std::sync::Arc;
use std::time::{Duration, Instant};

use freefall_protocol::Label;
use freefall_protocol::brain::{DrawEvent, PlanUpdated};
use freefall_system::Point;
use tokio::sync::watch;

use crate::answer::plain;
use crate::board::Board;
use crate::bubble::{Bubble, Named, Voice};
use crate::choices::Choices;
use crate::keys::Keys;
use crate::mood::{Mood, Moods};
use crate::notice::Notice;
use crate::plan::{Plan, ToDo};
use crate::question::Question;
use crate::scene::{Does, Hint, Scene, Trip};
use crate::signs::signs;
use crate::touch::{Touch, Waits};
use crate::wait::Wait;
use crate::whats_new::{ToTry, WhatsNew};

/// Everything Freefall shows over the screen. Whoever runs the app tells it
/// what happens; an [`Overlay`](crate::Overlay) paints what follows.
pub struct Stage {
    scene: watch::Sender<Scene>,
    board: Board,
    label: Label,
    microphone: bool,
    rings: u64,
}

impl Stage {
    pub fn new(choices: Choices, now: Instant) -> (Stage, watch::Receiver<Scene>) {
        let (scene, seen) = watch::channel(Scene {
            choices,
            moods: Moods::new(now),
            question: None,
            notice: None,
            bubble: None,
            hint: None,
            plan: None,
            to_try: None,
            trip: None,
            voice: 0.0,
            rings: Arc::default(),
            marks: Arc::default(),
        });
        let stage = Stage {
            scene,
            board: Board::default(),
            label: Label::Listening,
            microphone: false,
            rings: 0,
        };
        (stage, seen)
    }

    pub fn choose(&mut self, choices: Choices) {
        self.change(|scene| scene.choices = choices);
    }

    /// What the agent does, as the brain says.
    pub fn label(&mut self, label: Label, now: Instant) {
        self.label = label;
        let microphone = self.microphone;
        self.change(|scene| {
            scene.moods.label(label, microphone, now);
            if let Some(plan) = &mut scene.plan {
                plan.label(label, now);
            }
        });
    }

    /// The parts of what the user asked for, all of them each time.
    pub fn plan(&mut self, plan: &PlanUpdated, now: Instant) {
        let steps = plan.steps.iter().enumerate().map(|(place, says)| ToDo {
            says: signs(&plain(says)),
            is_added: plan.added.contains(&place),
        });
        let steps: Arc<[ToDo]> = steps.collect();
        let (done, label) = (plan.done.min(steps.len()), self.label);
        self.change(|scene| match &mut scene.plan {
            plan if steps.is_empty() => *plan = None,
            Some(plan) if plan.is_same(done) => plan.go_on(steps, done, now),
            plan => *plan = Some(Plan::new(steps, done, label, now)),
        });
    }

    /// What is new, as long as the user can try it. It goes once they have tried
    /// all of it. `None`: they cannot now, or there is nothing.
    pub fn whats_new(&mut self, new: Option<&WhatsNew>, now: Instant) {
        self.change(|scene| match (&mut scene.to_try, new) {
            (Some(there), Some(new)) if there.is_same(new) => there.go_on(new, now),
            (there, Some(new)) => *there = Some(ToTry::new(new, now)),
            (Some(there), None) => there.wait(),
            (None, None) => {}
        });
    }

    /// Whether somebody hears the user. In Live it can open while they read.
    pub fn microphone(&mut self, open: bool, now: Instant) {
        if self.microphone != open {
            self.microphone = open;
            let label = if open { Label::Listening } else { self.label };
            self.change(|scene| scene.moods.label(label, open, now));
        }
    }

    /// Whether an open microphone hears by now. Until then the companion is
    /// awake and says nothing, or the user would talk to nobody.
    pub fn hears(&mut self, hears: bool, now: Instant) {
        self.change(|scene| scene.moods.hears(hears, now));
    }

    /// They do not want to be heard. Else it rests only because it cannot hear
    /// them now.
    pub fn mute(&mut self, is_muted: bool) {
        self.change(|scene| scene.moods.mute(is_muted));
    }

    /// There is no internet, and these words say it for a moment. `None`:
    /// there is.
    pub fn offline(&mut self, words: Option<&str>, now: Instant) {
        self.change(|scene| scene.moods.offline(words, now));
    }

    /// How loud the user speaks, from 0 to 1.
    pub fn level(&mut self, level: f64) {
        let level = level.clamp(0.0, 1.0);
        self.scene.send_if_modified(|scene| {
            let is_heard = (level - scene.voice).abs() > 0.01;
            if is_heard {
                scene.voice = level;
            }
            is_heard
        });
    }

    /// In a few words, which show for a while.
    pub fn error(&mut self, words: &str, now: Instant) {
        self.change(|scene| scene.moods.error(words, now));
    }

    /// A task has ended well.
    pub fn done(&mut self, now: Instant) {
        self.change(|scene| scene.moods.done(now));
    }

    /// What the agent says: all of it so far. Right after an error it is all of
    /// what went wrong.
    pub fn say(&mut self, text: &str, now: Instant) {
        self.speak(text, None, self.voice(now), now);
    }

    /// The same about keys: what is before them, what they are called, and what
    /// is after that. One sees the keys, and hears what they are called.
    pub fn say_keys(&mut self, text: [&str; 3], keys: Keys, now: Instant) {
        let named = Named::new(text, keys);
        self.speak(&text.concat(), Some(named), self.voice(now), now);
    }

    fn voice(&self, now: Instant) -> Voice {
        match self.scene.borrow().moods.at(now).mood {
            Mood::Error => Voice::Warns,
            _ => Voice::Said,
        }
    }

    /// The user's words, as they are heard: all of them so far.
    pub fn transcript(&mut self, text: &str, now: Instant) {
        let is_known = {
            let scene = self.scene.borrow();
            let heard = scene.bubble.as_ref().filter(|bubble| bubble.voice == Voice::Heard);
            heard.is_some_and(|heard| heard.is_same(text))
        };
        if !text.trim().is_empty() && !is_known {
            self.user_begins();
        }
        self.speak(text, None, Voice::Heard, now);
    }

    /// To talk, or to write what they want: nothing that there was to read
    /// stays. The app says it for what it hears of in another way.
    pub fn user_begins(&mut self) {
        self.board.drop_answers();
        self.show_board();
        self.change(Scene::hush);
    }

    /// What the agent writes into an app. The app has it before it is here.
    pub fn typing(&mut self, text: &str, now: Instant) {
        self.speak(text, None, Voice::Typed, now);
    }

    /// What the user can do next, or what the agent waits for, for as long as
    /// that is so. All else that there is to say comes before it. `at`: where
    /// the companion goes to say it. `None`: it stays by the pointer.
    pub fn hint(&mut self, text: Option<&str>, at: Option<Point>, now: Instant) {
        let hint = {
            let scene = self.scene.borrow();
            let before = scene.hint.as_ref();
            if before.map(|hint| (&*hint.bubble.text, hint.at)) == text.map(|text| (text, at)) {
                return;
            }
            let before = before.filter(|hint| hint.at == at).map(|hint| &hint.bubble);
            text.map(|text| Hint {
                bubble: Bubble::new(text, Voice::Hints, before, now),
                at,
            })
        };
        self.change(|scene| scene.hint = hint);
    }

    /// Whether the user still has something to read: an answer, or what went
    /// wrong.
    pub fn is_read(&self, now: Instant) -> bool {
        let scene = self.scene.borrow();
        scene.card(now).is_some() || scene.speech(now).is_some_and(Bubble::is_to_read)
    }

    fn speak(&mut self, text: &str, named: Option<Named>, voice: Voice, now: Instant) {
        self.change(|scene| {
            let mut new = Bubble::new(text.trim(), voice, scene.bubble.as_ref(), now);
            new.named = named;
            scene.bubble = (!new.text.is_empty()).then_some(new);
        });
    }

    /// May the agent do that? It waits so long for an answer:
    /// [`Stage::question_left`] says how long still.
    pub fn ask(&mut self, about: &str, lasts: Duration, now: Instant) {
        let question = Question::new(about, lasts, now);
        self.change(|scene| {
            scene.question = Some(question);
            scene.notice = None;
        });
    }

    /// The agent does that by itself after a while, and nobody has to answer.
    /// `stops`: how the user says no, in their language. The app does it when
    /// [`Stage::question_left`] says that nothing is left.
    pub fn notice(&mut self, about: &str, stops: &str, lasts: Duration, now: Instant) {
        let notice = Notice {
            about: about.to_owned(),
            stops: stops.to_owned(),
            wait: Wait::new(lasts, now),
        };
        self.change(|scene| {
            scene.notice = Some(notice);
            scene.question = None;
        });
    }

    /// The time of a notice or a question stands still for as long as somebody
    /// talks: they may be saying no.
    pub fn hold(&mut self, talks: bool, now: Instant) {
        self.scene.send_if_modified(|scene| {
            let was_held = scene.wait().is_some_and(Wait::is_held);
            if let Some(notice) = &mut scene.notice {
                notice.wait.hold(talks, now);
            }
            if let Some(question) = &mut scene.question {
                question.talk(talks, now);
            }
            scene.wait().is_some_and(Wait::is_held) != was_held
        });
    }

    /// Of a question, or of a notice. `None`: there is neither, or its time
    /// stands still. That changes with [`Stage::hold`], and for a question with
    /// [`Touch::Over`], too.
    pub fn question_left(&self, now: Instant) -> Option<Duration> {
        let scene = self.scene.borrow();
        let wait = scene.wait().filter(|wait| !wait.is_held())?;
        Some(match scene.notice {
            Some(_) => wait.left_to_talk(now),
            None => wait.left(now),
        })
    }

    /// What it means when nobody says anything until then: a notice goes, and a
    /// question does not.
    pub fn in_silence(&self) -> Touch {
        match self.scene.borrow().notice.is_some() {
            true => Touch::Yes,
            false => Touch::No,
        }
    }

    /// Whether something waits for the user, to say yes or to say no.
    pub fn waits(&self) -> bool {
        self.scene.borrow().wait().is_some()
    }

    /// By the user, or by nobody in time: a no to a question, and a yes to a
    /// notice. It is a no when nobody needs the answer any more.
    pub fn answered(&mut self, yes: bool, now: Instant) {
        if self.scene.borrow().wait().is_none() {
            return;
        }
        if !yes {
            self.cancel_preview(now);
        }
        // The brain says it too, a moment later.
        self.label = if yes { Label::Working } else { Label::Listening };
        let (label, microphone) = (self.label, self.microphone);
        self.change(|scene| {
            scene.question = None;
            scene.notice = None;
            scene.moods.label(label, microphone, now);
        });
    }

    /// The agent acts there.
    pub fn fly(&mut self, to: Point, now: Instant) {
        self.go(Some(to), Does::Act, Duration::ZERO, now);
    }

    /// It would act there, and it is being checked whether it may.
    pub fn preview(&mut self, to: Point, now: Instant) {
        self.go(Some(to), Does::Wait, Duration::ZERO, now);
    }

    /// It does not.
    pub fn cancel_preview(&mut self, now: Instant) {
        let is_preview = |trip: &Trip| trip.does == Does::Wait && trip.to.is_some();
        if self.scene.borrow().trip.as_ref().is_some_and(is_preview) {
            self.go(None, Does::Wait, Duration::ZERO, now);
        }
    }

    fn go(&mut self, to: Option<Point>, does: Does, stays: Duration, now: Instant) {
        let trip = Trip {
            since: now,
            to,
            does,
            stays,
        };
        self.change(|scene| scene.trip = Some(trip));
    }

    /// What the user did there. The rest of it, such as stopping the agent, is
    /// up to who runs the app.
    pub fn touched(&mut self, touch: &Touch, now: Instant) -> Option<DrawEvent> {
        self.board.forget_gone(now);
        let event = match touch {
            Touch::Dismiss(number) => self.board.dismiss(*number),
            Touch::DismissWindow(number) => self.board.dismiss_window_of(*number),
            Touch::Clear => return self.clear(now),
            Touch::DismissPlan => {
                self.change(Scene::close_plan);
                None
            }
            Touch::DismissWhatsNew => {
                self.change(Scene::close_whats_new);
                None
            }
            Touch::Yes | Touch::No => {
                self.answered(*touch == Touch::Yes, now);
                None
            }
            Touch::Over(on) => {
                let answer = match on {
                    Some(Waits::Answer(number)) => Some(*number),
                    _ => None,
                };
                self.board.point(answer, now);
                self.change(|scene| scene.point(*on, now));
                None
            }
            Touch::Stop | Touch::Copy(_) => None,
        };
        self.show_board();
        event
    }

    /// Wakes the painter only for what looks different.
    fn change(&self, change: impl FnOnce(&mut Scene)) {
        self.scene.send_if_modified(|scene| {
            let before = scene.clone();
            change(scene);
            *scene != before
        });
    }
}

#[cfg(test)]
mod tests {
    use freefall_system::testing::FakeDesk;
    use freefall_system::{Handle, Mapping, Rect};

    use super::*;
    use crate::keys::Cap;
    use crate::landing::Landing;
    use crate::list::Part;
    use crate::mood::Mood;
    use crate::scene::Says;
    use crate::testing::{line, to_do};

    const WINDOW: Rect = Rect::new(100.0, 50.0, 500.0, 250.0);
    pub const PICTURE: Mapping = Mapping {
        width: 1000,
        height: 500,
        display: 1,
        area: WINDOW,
    };
    const HERE: Point = Point::new(400.0, 300.0);

    pub struct World {
        pub stage: Stage,
        scene: watch::Receiver<Scene>,
        pub desk: FakeDesk,
        pub start: Instant,
    }

    impl World {
        pub fn new() -> World {
            let start = Instant::now();
            let (stage, scene) = Stage::new(Choices::default(), start);
            let desk = FakeDesk::new();
            desk.open_window(9, 50, WINDOW);
            World {
                stage,
                scene,
                desk,
                start,
            }
        }

        pub fn at(&self, ms: u64) -> Instant {
            self.start + Duration::from_millis(ms)
        }

        pub fn draw_at(&mut self, text: &str, ms: u64) -> Result<(), String> {
            let landing = Landing::find(&self.desk, &line(text), Some(PICTURE), None, None, |_: &Handle| {
                Vec::new()
            });
            self.stage.draw(landing, self.at(ms))
        }

        pub fn draw(&mut self, text: &str) -> Result<(), String> {
            self.draw_at(text, 0)
        }

        pub fn scene(&self) -> Scene {
            self.scene.borrow().clone()
        }

        /// What the drawings say, or their names.
        pub fn drawn(&self) -> Vec<String> {
            let marks = self.scene().marks;
            let say = |mark: &Arc<crate::board::Mark>| match &mark.drawing.name {
                Some(name) => format!("@{name}"),
                None => mark.drawing.words.clone(),
            };
            marks.iter().map(say).collect()
        }

        fn notice(&mut self, ms: u64) {
            let lasts = Duration::from_secs(3);
            let now = self.at(ms);
            self.stage
                .notice("Send “Hi” to Ana", "Say “cancel” to stop", lasts, now);
        }

        pub fn mood(&self, ms: u64) -> Mood {
            self.scene().moods.at(self.at(ms)).mood
        }
    }

    #[test]
    fn it_flies_to_where_the_agent_acts() {
        let mut world = World::new();
        world.stage.preview(HERE, world.start);
        let trip = world.scene().trip.unwrap();
        assert_eq!((trip.to, trip.does), (Some(HERE), Does::Wait), "no click yet");
        world.stage.fly(HERE, world.at(100));
        let trip = world.scene().trip.unwrap();
        assert_eq!((trip.to, trip.does, trip.since), (Some(HERE), Does::Act, world.at(100)));
        assert_eq!(trip.stays, Duration::ZERO);
        world.stage.cancel_preview(world.at(200));
        assert_eq!(
            world.scene().trip.unwrap().to,
            Some(HERE),
            "it acted: there is nothing to take back"
        );
    }

    #[test]
    fn a_line_that_does_not_run_takes_it_back() {
        let ways: [fn(&mut World); 2] = [
            |world| world.stage.cancel_preview(world.at(10)),
            |world| world.stage.answered(false, world.at(10)),
        ];
        for end in ways {
            let mut world = World::new();
            world.stage.preview(HERE, world.start);
            world.stage.ask("Press Send", Duration::from_secs(3), world.start);
            end(&mut world);
            assert_eq!(world.scene().trip.and_then(|trip| trip.to), None);
        }
        let mut world = World::new();
        world.stage.cancel_preview(world.start);
        assert_eq!(world.scene().trip, None, "nothing to take back");
    }

    #[test]
    fn a_question_waits_for_an_answer() {
        let mut world = World::new();
        assert_eq!(world.stage.question_left(world.start), None);
        world.stage.label(Label::Asking, world.start);
        world.stage.ask("Press Send", Duration::from_secs(3), world.start);
        assert_eq!(world.stage.question_left(world.at(1000)), Some(Duration::from_secs(2)));
        let over = Touch::Over(Some(Waits::Question(world.start)));
        world.stage.touched(&over, world.at(1000));
        assert_eq!(
            world.stage.question_left(world.at(1000)),
            None,
            "it waits for the user now"
        );
        world.stage.touched(&Touch::Over(None), world.at(5000));
        assert_eq!(world.stage.question_left(world.at(5000)), Some(Duration::from_secs(2)));
        world.stage.error("No connection", world.at(5000));
        assert!(world.scene().question.is_some(), "what else happens does not answer it");
        world.stage.touched(&Touch::Yes, world.at(5500));
        assert!(world.scene().question.is_none());
        assert_eq!(world.mood(5500), Mood::Working, "at once, before the brain says so");
        world.stage.answered(false, world.at(6000));
        assert_eq!(world.mood(6000), Mood::Working, "an answer to nothing changes nothing");
    }

    #[test]
    fn a_no_ends_the_waiting() {
        for no in [Some(Touch::No), None] {
            let mut world = World::new();
            world.stage.label(Label::Asking, world.start);
            world.stage.ask("Press Send", Duration::from_secs(3), world.start);
            match no {
                Some(no) => assert_eq!(world.stage.touched(&no, world.at(100)), None),
                None => world.stage.answered(false, world.at(3000)),
            }
            assert_eq!((world.scene().question, world.mood(3000)), (None, Mood::Idle));
        }
    }

    #[test]
    fn listening_shows_only_with_the_microphone_open() {
        let mut world = World::new();
        world.stage.label(Label::Listening, world.start);
        assert_eq!(world.mood(0), Mood::Idle, "the brain rests, and nobody hears");
        world.stage.label(Label::Working, world.start);
        world.stage.microphone(true, world.start);
        assert_eq!(world.mood(0), Mood::Listening, "the user speaks now");
        world.stage.label(Label::Listening, world.start);
        assert_eq!(world.mood(0), Mood::Listening);
        world.stage.microphone(false, world.start);
        assert_eq!(world.mood(0), Mood::Idle);
        world.stage.label(Label::Thinking, world.start);
        world.stage.microphone(true, world.start);
        world.stage.microphone(false, world.start);
        assert_eq!(world.mood(0), Mood::Thinking, "back to what the agent does");
        world.stage.hears(false, world.start);
        world.stage.microphone(true, world.start);
        assert_eq!(world.mood(0), Mood::Waking, "the keys are not dead");
        world.stage.hears(true, world.start);
        assert_eq!(world.mood(0), Mood::Listening);
    }

    #[test]
    fn a_bubble_holds_the_last_words() {
        let mut world = World::new();
        let holds = |world: &World, text: &str, voice: Voice, ms: u64| {
            let bubble = world.scene().bubble.unwrap();
            assert_eq!((&*bubble.text, bubble.voice, bubble.up), (text, voice, world.at(ms)));
        };
        world.stage.transcript("open the ", world.at(10));
        holds(&world, "open the", Voice::Heard, 10);
        world.stage.say("Opening it", world.at(20));
        holds(&world, "Opening it", Voice::Said, 20);
        world.stage.typing("Hi Ana,\n", world.at(30));
        holds(&world, "Hi Ana,", Voice::Typed, 30);
        for nothing in ["  ", "**"] {
            world.stage.say(nothing, world.at(50));
            assert_eq!(world.scene().bubble, None, "nothing said");
        }
    }

    #[test]
    fn only_what_the_model_has_marked_stands_out() {
        let mut world = World::new();
        for (text, all) in [
            (" Done. ", &[][..]),
            ("**Done.**", &["Done"]),
            ("It is at **four**", &["four"]),
        ] {
            world.stage.say(text, world.start);
            let bubble = world.scene().bubble.unwrap();
            let parts = bubble.stressed.iter().map(|part| &bubble.text[part.letters.clone()]);
            assert_eq!(parts.collect::<Vec<_>>(), all, "{text}");
        }
    }

    #[test]
    fn keys_are_seen_and_what_they_are_called_is_heard() {
        let mut world = World::new();
        let keys = Keys::Twice(Cap {
            sign: Some('⌃'),
            name: "control".into(),
        });
        let text = ["Muted. Press ", "Control twice", " to unmute."];
        for (failed, voice) in [(false, Voice::Said), (true, Voice::Warns)] {
            if failed {
                world.stage.error("No connection", world.at(10));
            }
            world.stage.say_keys(text, keys.clone(), world.at(20));
            assert_eq!(world.scene().bubble.unwrap().voice, voice);
            let read = world.scene().read(world.at(20));
            assert_eq!(read.bubble.as_deref(), Some("Muted. Press Control twice to unmute."));
            assert_eq!(read.keys.as_ref(), Some(&keys));
        }
        world.stage.say("It is Tuesday.", world.at(30));
        assert_eq!(world.scene().read(world.at(30)).keys, None);
    }

    #[test]
    fn one_thing_at_a_time_is_by_the_companion() {
        let mut world = World::new();
        assert_eq!(world.scene().says(world.start), None);
        world.stage.error("No connection", world.start);
        let words = |world: &World| match world.scene().says(world.at(3700)) {
            Some(Says::Bubble(bubble)) => Some(bubble.text.clone()),
            Some(Says::Question(question)) => Some(question.about.clone()),
            Some(Says::Notice(notice)) => Some(notice.about.clone()),
            None => None,
        };
        assert_eq!(words(&world).as_deref(), Some("No connection"));
        world.stage.say("I cannot reach the brain. Is it on?", world.start);
        assert_eq!(words(&world).as_deref(), Some("I cannot reach the brain. Is it on?"));
        world.stage.ask("Press Send", Duration::from_secs(3), world.start);
        assert_eq!(words(&world).as_deref(), Some("Press Send"));
        world.notice(0);
        assert_eq!(words(&world).as_deref(), Some("Send “Hi” to Ana"));
        world.stage.ask("Press Send", Duration::from_secs(3), world.start);
        assert_eq!(
            words(&world).as_deref(),
            Some("Press Send"),
            "one takes the place of the other"
        );
    }

    #[test]
    fn a_notice_waits_only_for_who_talks() {
        let mut world = World::new();
        world.stage.hold(true, world.start);
        world.notice(0);
        // Whoever begins to talk at the end is heard a moment later.
        let left = |world: &World, ms: u64| world.stage.question_left(world.at(ms)).map(|left| left.as_millis());
        assert_eq!(left(&world, 1000), Some(2300));
        let over = Touch::Over(Some(Waits::Question(world.start)));
        world.stage.touched(&over, world.at(1000));
        assert_eq!(left(&world, 1000), Some(2300), "not for the pointer");
        world.stage.hold(true, world.at(1000));
        assert_eq!(left(&world, 4000), None);
        world.stage.hold(false, world.at(4000));
        assert_eq!(left(&world, 4000), Some(2300));
        assert_eq!(
            (left(&world, 6200), left(&world, 9000)),
            (Some(100), Some(0)),
            "the app does it now"
        );
        world.stage.answered(true, world.at(6000));
        assert_eq!(left(&world, 6000), None);
    }

    #[test]
    fn what_goes_by_itself_is_told_until_it_went() {
        for (yes, mood) in [(true, Mood::Working), (false, Mood::Idle)] {
            let mut world = World::new();
            world.stage.choose(Choices {
                companion: false,
                ..Choices::default()
            });
            world.stage.label(Label::Working, world.start);
            world.notice(0);
            let scene = world.scene();
            assert!(scene.shows_companion(), "a hidden one comes out to tell it");
            assert!(!scene.follows_pointer(Mood::Idle), "it stands still to be read");
            assert_eq!(scene.stops(), None, "it says how to stop it");
            world.stage.answered(yes, world.at(3000));
            assert_eq!((world.scene().notice, world.mood(3000)), (None, mood));
            assert!(!world.scene().shows_companion());
        }
    }

    /// What there is to read, by what it is.
    fn read(world: &World, ms: u64) -> Vec<String> {
        let now = world.at(ms);
        let scene = world.scene();
        let there = scene.marks.iter().filter(|mark| !mark.life.is_gone(now));
        let mut all: Vec<String> = there.map(|mark| mark.drawing.words.clone()).collect();
        if let Some(Says::Bubble(bubble)) = scene.says(now) {
            all.push(format!("{:?}: {}", bubble.voice, bubble.text));
        }
        all
    }

    #[test]
    fn a_new_answer_takes_the_place_of_the_old_one() {
        let mut world = World::new();
        world.draw_at("answer \"It is Tuesday.\"", 0).unwrap();
        world.draw_at("answer \"It is here.\" @b keep", 1000).unwrap();
        assert_eq!(read(&world, 1000), ["It is here."]);
        // 3 seconds, 11 letters, and it fades.
        assert_eq!(read(&world, 5459), ["It is here."]);
        assert!(read(&world, 5460).is_empty(), "by itself");
        world.draw_at("answer \"It is Tuesday.\"", 6000).unwrap();
        let number = world.scene().marks[0].number;
        world
            .stage
            .touched(&Touch::Over(Some(Waits::Answer(number))), world.at(7000));
        assert_eq!(read(&world, 90_000), ["It is Tuesday."], "the pointer is on it");
        world.stage.touched(&Touch::Over(None), world.at(90_000));
        assert_eq!(read(&world, 93_000), ["It is Tuesday."]);
        assert!(read(&world, 93_800).is_empty());
    }

    #[test]
    fn nothing_to_read_stays_when_the_user_begins() {
        let ways: [fn(&mut World); 3] = [
            |world| world.stage.transcript("open Notes", world.at(500)),
            |world| world.stage.user_begins(),
            |world| {
                world.stage.clear(world.at(500));
            },
        ];
        for (n, begin) in ways.iter().enumerate() {
            for tell in [
                |world: &mut World| world.stage.say("It is Tuesday.", world.at(10)),
                |world: &mut World| world.stage.error("No connection", world.at(10)),
                |world: &mut World| world.stage.offline(Some("No internet"), world.at(10)),
            ] {
                let mut world = World::new();
                world.draw("answer \"It is Tuesday.\"").unwrap();
                tell(&mut world);
                assert_eq!(read(&world, 500).len(), 2);
                begin(&mut world);
                let heard: &[&str] = if n == 0 { &["Heard: open Notes"] } else { &[] };
                assert_eq!(read(&world, 500), heard);
                assert!(![Mood::Error, Mood::Offline].contains(&world.mood(500)));
            }
        }
    }

    #[test]
    fn what_to_do_next_shows_while_there_is_nothing_else_to_say() {
        let mut world = World::new();
        world.stage.hint(Some("Say “open Notes”"), None, world.start);
        let hint = ["Hints: Say “open Notes”"];
        assert_eq!(read(&world, 86_400_000), hint, "for as long as it takes");
        world.stage.error("No connection", world.at(100));
        assert_eq!(read(&world, 200), ["Warns: No connection"]);
        world.stage.transcript("open", world.at(300));
        assert_eq!(read(&world, 400), ["Heard: open"]);
        // 6 seconds after what they said.
        assert_eq!(read(&world, 6600), hint, "it is still so");

        world.scene.mark_unchanged();
        world.stage.hint(Some("Say “open Notes”"), None, world.at(7000));
        assert!(!world.scene.has_changed().unwrap(), "it does not come in again");
        world.stage.choose(Choices {
            companion: false,
            ..Choices::default()
        });
        assert!(read(&world, 7000).is_empty(), "a hidden one gives none");
        world.stage.choose(Choices::default());
        world.stage.hint(None, None, world.at(7000));
        assert!(read(&world, 7000).is_empty());
    }

    #[test]
    fn that_there_is_no_internet_is_said_when_there_is_no_more_to_say() {
        let mut world = World::new();
        world.stage.hint(Some("Say “open Notes”"), None, world.start);
        world.stage.offline(Some("No internet"), world.start);
        assert_eq!(read(&world, 3600), ["Warns: No internet"]);
        world.stage.say("It is Tuesday.", world.at(100));
        assert_eq!(read(&world, 3600), ["Said: It is Tuesday."]);
        assert_eq!(
            read(&world, 6000),
            ["Hints: Say “open Notes”"],
            "it was said for a moment"
        );
        assert!(world.scene().read(world.at(6000)).is_offline);
        world.stage.offline(None, world.at(7000));
        assert!(!world.scene().read(world.at(7000)).is_offline);
    }

    #[test]
    fn who_waits_for_the_internet_reads_that_only_there() {
        let mut world = World::new();
        let there = Point::new(900.0, 30.0);
        world.stage.hint(Some("No internet"), Some(there), world.start);
        world.stage.offline(Some("No internet"), world.start);
        assert_eq!(read(&world, 100), ["Hints: No internet"]);
        assert_eq!(
            world.scene().read(world.at(100)).goes_to,
            Some(there),
            "it does not come back"
        );
    }

    #[test]
    fn what_it_waits_for_is_said_where_that_is() {
        let mut world = World::new();
        let there = Point::new(900.0, 30.0);
        let goes_to = |world: &World, ms: u64| world.scene().read(world.at(ms)).goes_to;
        world.stage.hint(Some("Loading, 61%"), Some(there), world.start);
        assert_eq!(goes_to(&world, 1000), Some(there));
        world.stage.say("It is Tuesday.", world.at(1000));
        assert_eq!(goes_to(&world, 1000), None, "that is said by the pointer");
        assert_eq!(goes_to(&world, 9000), Some(there), "it is still so");

        world.scene.mark_unchanged();
        world.stage.hint(Some("Loading, 61%"), Some(there), world.at(9000));
        assert!(!world.scene.has_changed().unwrap(), "nothing is new");
        world.stage.hint(Some("Loading, 62%"), Some(there), world.at(9000));
        let hint = |world: &World| world.scene().hint.unwrap().bubble;
        assert_eq!(
            (hint(&world).up, hint(&world).known),
            (world.start, 10),
            "a number counts"
        );
        world.stage.hint(Some("Loading, 62%"), None, world.at(9500));
        assert_eq!(
            (hint(&world).up, goes_to(&world, 9500)),
            (world.at(9500), None),
            "it goes elsewhere"
        );
    }

    #[test]
    fn it_knows_whether_there_is_something_to_read() {
        let mut world = World::new();
        let is_read = |world: &World, ms: u64| world.stage.is_read(world.at(ms));
        world.stage.transcript("what day is it", world.start);
        world.stage.hint(Some("Say “open Notes”"), None, world.start);
        assert!(!is_read(&world, 100));
        world.stage.say("It is Tuesday.", world.at(200));
        // 14 letters take 196 ms to come, and 3840 to read.
        assert_eq!([200, 4235, 4236].map(|ms| is_read(&world, ms)), [true, true, false]);
        world.draw_at("answer \"It is Tuesday.\"", 6000).unwrap();
        assert_eq!([6000, 12_000].map(|ms| is_read(&world, ms)), [true, false]);
    }

    #[test]
    fn what_there_is_to_read_stays_while_they_only_could_speak() {
        let mut world = World::new();
        world.stage.error("No connection", world.start);
        world.stage.microphone(true, world.at(100));
        world.stage.label(Label::Listening, world.at(200));
        assert_eq!(read(&world, 500), ["Warns: No connection"]);
        world.stage.transcript("open Notes", world.at(500));
        assert_eq!(
            (read(&world, 500), world.mood(500)),
            (vec!["Heard: open Notes".into()], Mood::Listening)
        );
    }

    #[test]
    fn what_they_said_before_the_answer_takes_nothing_away() {
        let mut world = World::new();
        world.stage.transcript("what day is it", world.start);
        world.draw("answer \"It is Tuesday.\"").unwrap();
        world.stage.transcript("What day is it?", world.at(100));
        assert_eq!(read(&world, 500), ["It is Tuesday.", "Heard: What day is it?"]);
        world.stage.transcript(" ", world.at(200));
        world.stage.microphone(false, world.at(200));
        assert_eq!(read(&world, 500), ["It is Tuesday."]);
        world.stage.transcript("What", world.at(300));
        assert_eq!(read(&world, 500), ["Heard: What"]);
    }

    #[test]
    fn what_goes_wrong_is_no_answer() {
        let mut world = World::new();
        world.stage.say("It is Tuesday.", world.start);
        assert_eq!(read(&world, 100), ["Said: It is Tuesday."]);
        world.stage.error("No connection", world.at(200));
        world.stage.say("I cannot reach the brain. Is it on?", world.at(200));
        assert_eq!(read(&world, 300), ["Warns: I cannot reach the brain. Is it on?"]);
        world.stage.label(Label::Thinking, world.at(400));
        world.stage.say("It is Tuesday.", world.at(500));
        assert_eq!(read(&world, 600), ["Said: It is Tuesday."]);
    }

    #[test]
    fn what_went_wrong_waits_for_the_pointer_too() {
        for full in [None, Some("I cannot reach the brain. Is it on?")] {
            let mut world = World::new();
            world.stage.error("No connection", world.start);
            if let Some(full) = full {
                world.stage.say(full, world.start);
            }
            let over = Touch::Over(Some(Waits::Words(world.start)));
            world.stage.touched(&over, world.at(1000));
            assert_eq!(read(&world, 90_000).len(), 1, "{full:?}");
            world.stage.touched(&Touch::Over(None), world.at(90_000));
            assert_eq!(read(&world, 92_999).len(), 1);
            assert!(read(&world, 93_000).is_empty());
        }
    }

    #[test]
    fn a_question_has_its_own_way_to_stop() {
        let mut world = World::new();
        world.stage.label(Label::Working, world.start);
        assert_eq!(world.scene().stops(), Some(world.at(800)));
        world.stage.ask("Press Send", Duration::from_secs(3), world.start);
        assert_eq!(world.scene().stops(), None);
    }

    /// The parts of what the agent does, as one sees them then.
    fn list(world: &World, ms: u64) -> Option<(Vec<String>, usize)> {
        let scene = world.scene();
        let list = scene.list(world.at(ms))?;
        let done = list.steps.iter().filter(|step| step.part == Part::Done).count();
        Some((list.says().map(String::from).collect(), done))
    }

    fn plan(world: &mut World, done: usize, ms: u64) {
        let steps = ["Find **“the invoice”**", "Copy the total"];
        world.stage.plan(&to_do(&steps, done), world.at(ms));
    }

    #[test]
    fn the_user_sees_what_the_agent_goes_through() {
        let mut world = World::new();
        world.stage.label(Label::Working, world.start);
        plan(&mut world, 0, 0);
        let steps = ["Find “the invoice”", "Copy the total"].map(String::from).to_vec();
        assert_eq!(list(&world, 90_000), Some((steps.clone(), 0)), "in plain words");
        plan(&mut world, 7, 90_000);
        assert_eq!(list(&world, 90_000), Some((steps, 2)), "no more than there are");
        assert_eq!(list(&world, 94_800), None, "all of it is done");
        world.stage.plan(&to_do(&[], 0), world.at(95_000));
        assert_eq!(world.scene().plan, None, "there is nothing to do");
    }

    #[test]
    fn what_is_left_of_the_list_waits_for_the_user_until_they_clear_it() {
        let says: [fn(&mut World); 2] = [
            |world| world.stage.transcript("the blue one", world.at(500)),
            |world| world.stage.user_begins(),
        ];
        for say in says {
            let mut world = World::new();
            world.stage.label(Label::Working, world.start);
            plan(&mut world, 1, 0);
            world.stage.label(Label::Listening, world.at(100));
            say(&mut world);
            assert!(list(&world, 50_000).is_some());
            world.stage.label(Label::Working, world.at(50_000));
            assert!(list(&world, 90_000).is_some(), "the agent goes on with it");
            world.stage.clear(world.at(90_000));
            assert_eq!(list(&world, 90_000), None);
            plan(&mut world, 0, 90_100);
            assert!(list(&world, 90_100).is_some(), "that is another list");
        }
    }

    #[test]
    fn the_user_can_close_the_list_and_keep_it() {
        let mut world = World::new();
        world.stage.label(Label::Working, world.start);
        plan(&mut world, 0, 0);
        world.stage.touched(&Touch::Over(Some(Waits::List)), world.at(100));
        plan(&mut world, 2, 200);
        assert!(list(&world, 90_000).is_some(), "the pointer is on it");
        world.stage.touched(&Touch::Over(None), world.at(90_000));
        assert!(list(&world, 93_800).is_none());

        for close in ["clear", "the X"] {
            plan(&mut world, 0, 100_000);
            assert!(list(&world, 100_000).is_some());
            match close {
                "clear" => world.draw_at("clear", 100_100).unwrap(),
                _ => drop(world.stage.touched(&Touch::DismissPlan, world.at(100_100))),
            }
            plan(&mut world, 1, 100_200);
            assert_eq!(list(&world, 100_300), None, "{close}");
        }
    }

    #[test]
    fn what_is_new_has_time() {
        fn seen(world: &World, ms: u64) -> Option<(String, usize)> {
            let (says, done) = list(world, ms)?;
            Some((says[0].clone(), done))
        }
        fn new(tried: bool) -> WhatsNew {
            WhatsNew {
                title: "New: tabs have numbers".into(),
                tries: vec![("Say “one”".into(), tried), ("Say “two”".into(), false)],
            }
        }
        let title = || new(false).title;

        let mut world = World::new();
        world.stage.whats_new(Some(&new(false)), world.start);
        assert_eq!(seen(&world, 0), Some((title(), 0)));
        world.stage.label(Label::Working, world.at(1000));
        plan(&mut world, 1, 1000);
        let at_work = Some(("Find “the invoice”".to_owned(), 1));
        assert_eq!(seen(&world, 1000), at_work, "first what the agent does");
        world.stage.whats_new(Some(&new(true)), world.at(2000));
        assert_eq!(seen(&world, 2000), at_work);
        plan(&mut world, 2, 3000);
        assert_eq!(seen(&world, 9000), Some((title(), 1)), "and then what is new");

        world.stage.transcript("open Notes", world.at(10_000));
        world.stage.user_begins();
        assert!(seen(&world, 10_000).is_some(), "that has nothing to do with it");
        world.stage.whats_new(None, world.at(11_000));
        assert_eq!(seen(&world, 11_000), None, "nobody hears them");
        world.stage.whats_new(Some(&new(true)), world.at(12_000));
        assert!(seen(&world, 12_000).is_some());

        for close in ["clear", "the X"] {
            let mut world = World::new();
            world.stage.whats_new(Some(&new(false)), world.start);
            match close {
                "clear" => world.draw_at("clear", 100).unwrap(),
                _ => drop(world.stage.touched(&Touch::DismissWhatsNew, world.at(100))),
            }
            world.stage.whats_new(Some(&new(true)), world.at(200));
            assert_eq!(seen(&world, 200), None, "{close}");
        }
    }

    #[test]
    fn nobody_is_woken_for_nothing() {
        let mut world = World::new();
        world.scene.mark_unchanged();
        world.stage.choose(Choices::default());
        world.stage.level(0.0);
        world.stage.level(0.004);
        world.stage.label(Label::Listening, world.start);
        world.stage.microphone(false, world.start);
        world.stage.cancel_preview(world.start);
        world.stage.answered(false, world.start);
        assert!(!world.scene.has_changed().unwrap());
        world.stage.level(0.4);
        assert!(world.scene.has_changed().unwrap());
        assert_eq!(world.scene().voice, 0.4);
        world.stage.level(7.0);
        assert_eq!(world.scene().voice, 1.0);
        world.stage.label(Label::Working, world.start);
        plan(&mut world, 1, 0);
        world.scene.mark_unchanged();
        plan(&mut world, 1, 1000);
        assert!(!world.scene.has_changed().unwrap());
    }
}
