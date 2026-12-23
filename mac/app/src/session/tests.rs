//! A session between a brain and a Mac that only pretend.

use std::cell::Cell;

use freefall_eyes::{Hold, Shot};
use freefall_hands::testing::{FakeFrames, FakePoster, FakeWorkspace};
use freefall_hands::{Focus, Input, Place, Refusal, Runner, To};
use freefall_kernel::connection::Connection;
use freefall_kernel::job::Job;
use freefall_lines::Button;
use freefall_protocol::brain::{
    self, ClientEvent, ClientState, CommandResult, ConfirmReply, Incoming, InkShape, InputAudioEnd, InputNack,
    InputTextAppend, LiveStart, Unread, encode_brain,
};
use freefall_protocol::{NackScope, NotDone, Say};
use freefall_system::testing::{FakeDesk, FakeElement};
use freefall_system::{Attribute, Display, Element as _, Handle, OwnWindows, Point, Process};
use serde_json::{Value, json};
use tokio::task::yield_now;
use tokio::time::timeout;

use super::*;
use crate::settings::Settings;
use crate::tasks::Step;

const EDITOR: i32 = 10;
const CHAT: i32 = 11;
const TERMINAL: i32 = 12;
/// The pictures have half the pixels of the screen: pixel 10 is at 21.
const SCREEN: Rect = Rect::new(0.0, 0.0, 400.0, 200.0);

struct World {
    session: Rc<Session>,
    brain: Connection,
    eyes: UnboundedSender<Seen>,
    told: UnboundedReceiver<Told>,
    desk: Arc<FakeDesk>,
    hands: Rc<Hands>,
    sent: FakePoster,
    workspace: FakeWorkspace,
    frames: FakeFrames,
    busy: Rc<Cell<bool>>,
    work: Job<()>,
}

/// An event the brain hears, but for the reports, which come all the time.
fn is_news(event: &ClientEvent) -> bool {
    !matches!(event, ClientEvent::ClientState(_))
}

/// The longest line rests for longer.
async fn soon<T>(what: impl Future<Output = T>) -> T {
    timeout(Duration::from_secs(8), what).await.expect("in time")
}

impl World {
    fn new(change: impl FnOnce(&mut Settings)) -> World {
        let mut settings = Settings {
            mode: Mode::Drive,
            drive: true,
            ..Settings::default()
        };
        change(&mut settings);
        let desk = Arc::new(FakeDesk::new());
        desk.add_display(Display {
            id: 1,
            area: SCREEN,
            scale: 2.0,
        });
        desk.open_app(CHAT, "Chat", "org.example.chat");
        desk.open_app(EDITOR, "Editor", "org.example.editor");
        desk.open_window(1, EDITOR, SCREEN);
        let (sent, workspace) = (FakePoster::default(), FakeWorkspace::default());
        let frames = FakeFrames::default();
        let hands = {
            let (desk, sent, workspace) = (desk.clone(), sent.clone(), workspace.clone());
            let (own, frames) = (OwnWindows::default(), Box::new(frames.clone()));
            let make = move || Runner::new(desk, own, Box::new(sent), Box::new(workspace), frames);
            Rc::new(Hands::start(make).unwrap())
        };
        let (app, brain) = Connection::pair();
        let busy = Rc::new(Cell::new(false));
        let devices = Devices {
            desk: desk.clone(),
            hands: hands.clone(),
            heed: Box::new({
                let busy = busy.clone();
                move |is_busy| busy.set(is_busy)
            }),
        };
        let (session, told) = Session::open(Plan::of(&settings), app.told, devices);
        let session = Rc::new(session);
        let (eyes, seen) = unbounded_channel();
        let work = Job::spawn({
            let session = session.clone();
            async move { session.work(app.heard, seen).await }
        });
        World {
            session,
            brain,
            eyes,
            told,
            desk,
            hands,
            sent,
            workspace,
            frames,
            busy,
            work,
        }
    }

    /// The next thing the brain hears that is one.
    async fn until<T>(&mut self, mut find: impl FnMut(Message) -> Option<T>) -> T {
        soon(async {
            loop {
                let message = self.brain.heard.recv().await.expect("the app is there");
                if let Some(found) = find(message) {
                    return found;
                }
            }
        })
        .await
    }

    async fn event(&mut self) -> ClientEvent {
        self.until(|message| event(message).filter(is_news)).await
    }

    async fn state(&mut self, fits: impl Fn(&ClientState) -> bool) -> ClientState {
        self.until(|message| match event(message) {
            Some(ClientEvent::ClientState(state)) if fits(&state) => Some(state),
            _ => None,
        })
        .await
    }

    async fn result(&mut self) -> CommandResult {
        self.until(|message| match event(message) {
            Some(ClientEvent::CommandResults(mut results)) => results.results.pop(),
            _ => None,
        })
        .await
    }

    /// What accessibility lists.
    async fn found(&mut self) -> AxResult {
        self.until(|message| match event(message) {
            Some(ClientEvent::AxResult(found)) => Some(found),
            _ => None,
        })
        .await
    }

    /// What the brain has heard so far, without waiting for the next report.
    async fn so_far(&mut self) -> Vec<Message> {
        for _ in 0..100 {
            yield_now().await;
        }
        std::iter::from_fn(|| self.brain.heard.try_recv().ok()).collect()
    }

    /// The next thing the app hears that is one.
    async fn told<T>(&mut self, mut find: impl FnMut(Told) -> Option<T>) -> T {
        soon(async {
            loop {
                if let Some(found) = find(self.told.recv().await.expect("the session is there")) {
                    return found;
                }
            }
        })
        .await
    }

    fn says(&self, kind: &str, data: Value) {
        let text = encode_brain(kind, "evt_1", "s_1", 0.0, &data).unwrap();
        self.brain.told.send(Message::Text(text)).unwrap();
    }

    fn label(&self, label: Label) {
        self.says(ev::LABEL_UPDATED, json!({"label": label.as_str()}));
    }

    fn line(&self, id: &str, line: &str) {
        self.lines(json!([{"cmd_id": id, "line": line, "frame_seq": 1}]));
    }

    fn lines(&self, lines: Value) {
        self.says(ev::COMMANDS, json!({"cmds": lines}));
    }

    fn task(&self, id: u64, state: &str) {
        self.says(
            ev::TASK_UPDATED,
            json!({"task_id": id, "state": state, "title": "tidy up"}),
        );
    }

    /// As Live does it: each of its replies acts for itself, and then the brain
    /// rests.
    async fn reply(&mut self, line: &str) {
        self.knows(Label::Working).await;
        self.line("c_1", line);
        assert!(self.result().await.ok, "{line}");
        self.knows(Label::Listening).await;
    }

    async fn knows(&self, label: Label) {
        self.label(label);
        while self.session.label.get() != label {
            yield_now().await;
        }
    }

    /// Who gets the keys of a line that does not say it.
    async fn gets_keys(&mut self) -> To {
        self.sent.sent();
        self.reply("press cmd+z").await;
        let sent = self.sent.sent();
        assert!(sent.iter().all(|(_, to)| *to == sent[0].1), "{sent:?}");
        sent[0].1
    }

    fn shows(&self, jpeg: &[u8]) {
        let picture = Mapping {
            width: 200,
            height: 100,
            display: 1,
            area: SCREEN,
        };
        let shot = Shot {
            jpeg: jpeg.into(),
            mapping: picture,
            windows: None,
            changed: Some([0, 0, 200, 100]),
            captured: Instant::now(),
        };
        assert!(self.eyes.send(Seen::Shot(shot)).is_ok());
    }

    /// All that the user sees of the next step: what it types, the line and
    /// what it did.
    async fn step(&mut self) -> Vec<String> {
        let mut seen = vec![];
        loop {
            let news = self.told(|told| match told {
                Told::Types(text) => Some((vec![text], false)),
                Told::Step(Step { line, text, .. }) => Some((vec![line, text], true)),
                _ => None,
            });
            let (words, is_over) = news.await;
            seen.extend(words);
            if is_over {
                return seen;
            }
        }
    }

    /// The brain has a picture to write lines for.
    async fn seen(&mut self) {
        self.shows(b"a picture");
        self.until(|message| matches!(event(message), Some(ClientEvent::FrameMeta(_))).then_some(()))
            .await;
    }

    /// An editor with a button and a field that has the keys.
    fn describe_editor(&self) -> Arc<FakeElement> {
        let element = |role| FakeElement::new(role).of(EDITOR);
        let area = Rect::new(20.0, 20.0, 40.0, 20.0);
        let save = element("AXButton").titled("Save").placed(area).doing(&["AXPress"]);
        let window = element("AXWindow").placed(SCREEN).around(std::slice::from_ref(&save));
        let app = element("AXApplication")
            .with("AXWindows", Attribute::Elements(vec![window]))
            .with(
                "AXFocusedUIElement",
                Attribute::Element(element("AXTextField").titled("Title")),
            );
        self.desk.describe(EDITOR, app);
        save
    }

    /// An editor with this field, at pixel 10. It does not say whether the
    /// caret is in it.
    fn describe_field(&self, field: Arc<FakeElement>) -> Handle {
        let field = field.of(EDITOR).holding("").writing();
        let field = field.placed(Rect::new(20.0, 20.0, 40.0, 20.0));
        let element = |role| FakeElement::new(role).of(EDITOR).placed(SCREEN);
        let window = element("AXWindow").around(std::slice::from_ref(&field));
        let app = element("AXApplication").around(std::slice::from_ref(&window));
        let windows = Attribute::Elements(vec![window]);
        self.desk.describe(EDITOR, app.with("AXWindows", windows));
        field
    }
}

fn event(message: Message) -> Option<ClientEvent> {
    match message {
        Message::Text(text) => Some(Incoming::parse(&text).unwrap().event),
        Message::Media(_) => None,
    }
}

/// The next thing the app hears that fits.
macro_rules! told {
    ($world:expr, $pattern:pat $(if $fits:expr)? => $value:expr) => {
        $world
            .told(|told| match told {
                $pattern $(if $fits)? => Some($value),
                _ => None,
            })
            .await
    };
}

fn click(at: Point) -> Vec<(Input, To)> {
    let (button, count) = (Button::Left, 1);
    let events = [
        Input::Move(at),
        Input::Down { button, at, count },
        Input::Up { button, at, count },
    ];
    events.map(|event| (event, To::System)).into()
}

#[tokio::test(flavor = "local")]
async fn the_brain_hears_of_the_session_and_gets_each_picture_before_its_details() {
    let mut world = World::new(|_| {});
    world.says(ev::AX_QUERY, json!({"query_id": "ax_1"}));
    let ClientEvent::SessionCreate(asked) = world.event().await else {
        panic!("the session first")
    };
    assert_eq!(world.found().await.elements, [], "no picture says yet where they are");
    assert_eq!(asked.mode, Mode::Drive);
    world.shows(b"a picture");
    let picture = world.until(|message| match message {
        Message::Media(media) => Some(media),
        Message::Text(text) => {
            assert!(!text.contains(ev::FRAME_META));
            None
        }
    });
    let picture = picture.await;
    let (kind, _, number, jpeg) = media::decode(&picture).unwrap();
    assert_eq!((kind, number, jpeg), (MediaKind::ScreenFrame, 1, &b"a picture"[..]));
    let ClientEvent::FrameMeta(details) = world.event().await else {
        panic!("its details")
    };
    assert_eq!((details.seq, details.display), (1, Some(1)));
    assert_eq!(told!(world, Told::Sees(sees) => sees), Sees::Screen);
}

#[tokio::test(flavor = "local")]
async fn a_line_is_done_and_both_the_brain_and_the_user_hear_of_it() {
    let mut world = World::new(|_| {});
    world.seen().await;
    world.label(Label::Working);
    world.line("c_1", "click 10 10");
    let result = world.result().await;
    assert_eq!((&*result.cmd_id, result.ok, result.error), ("c_1", true, None));
    assert!(result.at >= 0.0 && result.at < 60.0, "on the clock of the app");
    let place = Point::new(21.0, 21.0);
    assert_eq!(world.sent.sent(), click(place));
    assert_eq!(told!(world, Told::Acts(at) => at), place);
    let step = told!(world, Told::Step(step) => step);
    assert_eq!(
        (&*step.command, &*step.text, step.ok, step.asked),
        ("c_1", "Clicked", true, 0.0)
    );
}

#[tokio::test(flavor = "local")]
async fn the_user_sees_what_is_typed_but_no_password() {
    let mut world = World::new(|_| {});
    world.seen().await;
    world.desk.type_in_secret(true);
    world.line("c_1", "type \"hunter2\"");
    assert_eq!(world.step().await, ["type [redacted]", "Typed"]);
    world.desk.type_in_secret(false);
    world.line("c_2", "type \"Dear Ana\"");
    assert_eq!(
        world.step().await,
        ["Dear Ana", "type \"Dear Ana\"", "Typed \"Dear Ana\""]
    );
    // It is for an element that is not listed any more.
    world.line("c_3", "type #3 \"hunter2\"");
    assert_eq!(
        world.step().await,
        ["type [redacted]", "Typed"],
        "nobody knows what it is"
    );
}

/// macOS says it only of the app in front.
#[tokio::test(flavor = "local")]
async fn a_password_for_an_app_behind_is_not_shown_either() {
    let mut world = World::new(|settings| settings.mode = Mode::Background);
    let field = FakeElement::new("AXTextField");
    let password = world.describe_field(field.with("AXSubrole", Attribute::Text("AXSecureTextField".into())));
    world.seen().await;
    world.line("c_1", "click 10 10");
    assert_eq!(world.step().await, ["click 10 10", "Clicked"]);
    world.desk.bring_forward(CHAT);
    world.line("c_2", "type \"hunter2\"");
    assert_eq!(world.step().await, ["type [redacted]", "Typed"]);
    assert_eq!(password.value().as_deref(), Some("hunter2"), "it is in the field");
}

#[tokio::test(flavor = "local")]
async fn a_line_that_cannot_be_done_says_why() {
    let mut world = World::new(|_| {});
    world.seen().await;
    world.line("c_1", "press #3");
    world.line("c_2", "say \"nothing to do for the app\"");
    world.line("c_3", "open \"Nowhere\"");
    let why = world.result().await.error.unwrap();
    assert!(why.starts_with("bad_command: "), "{why}");
    let step = told!(world, Told::Step(step) => step);
    assert_eq!((&*step.text, step.ok), ("press #3", false));
    assert!(world.result().await.ok);
    let refused = world.result().await;
    assert_eq!((&*refused.cmd_id, refused.ok), ("c_3", false));
    assert_eq!(
        told!(world, Told::Step(step) => step).command,
        "c_3",
        "words are no step"
    );
}

/// The brain says which line is there to send it: a Return can also begin a new
/// line.
#[tokio::test(flavor = "local")]
async fn what_was_sent_and_is_still_in_its_field_was_not_sent() {
    let mut world = World::new(|_| {});
    let field = FakeElement::new("AXTextArea").of(EDITOR).holding("I'm late");
    let app = FakeElement::new("AXApplication").of(EDITOR);
    let app = app.with("AXFocusedUIElement", Attribute::Element(field));
    world.desk.describe(EDITOR, app);
    world.seen().await;
    world.lines(json!([
        {"cmd_id": "c_1", "line": "press return"},
        {"cmd_id": "c_2", "line": "press return", "sends": true},
    ]));
    let ended = [world.result().await, world.result().await].map(|result| (result.ok, result.error));
    assert_eq!(ended, [(true, None), (false, Some("still_there".into()))]);
}

/// The program there keeps it for later. Whoever says that it was sent asks
/// first.
#[tokio::test(flavor = "local")]
async fn the_brain_can_ask_whether_a_program_has_read_what_was_sent() {
    let mut world = World::new(|_| {});
    let line = "─".repeat(40);
    let shows = |above: &str, boxed: &str| Attribute::Text(format!("{above}\n{line}\n❯ {boxed}\n{line}\n  ⏸ manual"));
    let field = FakeElement::new("AXTextArea").of(TERMINAL).writing();
    let field = field.with("AXValue", shows("⏺ 1", "hi"));
    let app = FakeElement::new("AXApplication").of(TERMINAL);
    let app = app.with("AXFocusedUIElement", Attribute::Element(field.clone()));
    world.desk.open_app(TERMINAL, "Terminal", "com.apple.Terminal");
    world.desk.describe(TERMINAL, app);
    world.seen().await;
    world.line("c_1", "press tab");
    assert_eq!(world.result().await.observed, None);
    world.line("c_2", "press return");
    let observed = world.result().await.observed.unwrap();
    assert_eq!(Value::Object(observed), json!({"unread": true}));
    for (above, boxed, unread) in [
        ("⏺ 1", "hi", Some(Unread::Sending)),
        ("⏺ 1\n❯ hi\n  ⎿  Queued · ctrl+x", "", Some(Unread::Queued)),
        ("⏺ 1\n❯ hi\n⏺ Hello!", "", None),
    ] {
        field.set("AXValue", shows(above, boxed));
        world.says(ev::AX_QUERY, json!({"query_id": "ax_1", "unread": true}));
        let found = world.found().await;
        assert_eq!((found.unread, found.elements), (unread, vec![]), "{above}");
    }
}

#[tokio::test(flavor = "local")]
async fn when_the_user_takes_over_everything_lets_go_until_the_brain_has_stopped() {
    let mut world = World::new(|_| {});
    world.seen().await;
    world.label(Label::Working);
    world.line("c_1", "hold shift");
    assert!(world.result().await.ok);
    assert!(world.busy.get());
    world.line("c_2", "wait 10000");
    world.line("c_3", "press tab");
    while world.session.worker.is_idle() {
        yield_now().await;
    }
    world.session.stop(NackScope::UserInput);
    // They come from the plan that has not stopped yet.
    world.line("c_4", "press tab");
    world.says(
        ev::CONFIRM_REQUEST,
        json!({"confirm_id": "ask_1", "summary": "Send it", "countdown_s": 60.0}),
    );
    let stopped = world.event().await;
    let expected = InputNack {
        scope: NackScope::UserInput,
        cmd_ids: vec![],
        released: vec!["shift".into()],
    };
    assert_eq!(stopped, ClientEvent::InputNack(expected));
    let refused = world.result().await;
    assert_eq!(
        (&*refused.cmd_id, refused.error.as_deref()),
        ("c_4", Some("interrupted"))
    );
    assert!(!world.busy.get());
    world.state(|state| state.held.is_empty()).await;
    world.label(Label::Paused);
    let asks =
        told!(world, news @ (Told::Asks { .. } | Told::Label(Label::Paused)) => matches!(news, Told::Asks { .. }));
    assert!(!asks, "nobody waits for that answer");
    // At rest there is nothing to wait for.
    world.session.stop(NackScope::Escape);
    world.label(Label::Working);
    world.line("c_5", "press tab");
    let result = world.result().await;
    assert_eq!(
        (&*result.cmd_id, result.ok),
        ("c_5", true),
        "nothing is left of the others"
    );
    let shift = |input: &Input| matches!(input, Input::KeyUp(_));
    assert_eq!(world.sent.sent().iter().filter(|(input, _)| shift(input)).count(), 2);
}

#[tokio::test(flavor = "local")]
async fn a_brain_at_rest_wants_nothing_held_and_no_line() {
    let mut world = World::new(|_| {});
    world.seen().await;
    world.label(Label::Working);
    world.line("c_1", "hold shift");
    assert!(world.result().await.ok);
    world.line("c_2", "wait 10000");
    world.label(Label::Listening);
    world.state(|state| state.held.is_empty()).await;
    world.line("c_3", "press tab");
    assert_eq!(world.result().await.cmd_id, "c_3");
    assert!(!world.busy.get());
}

#[tokio::test(flavor = "local")]
async fn the_user_can_interrupt_only_what_would_get_in_their_way() {
    for (mode, expected) in [
        (Mode::Drive, true),
        (Mode::DryRun, true),
        (Mode::Background, false),
        (Mode::Guide, false),
    ] {
        let mut world = World::new(|settings| settings.mode = mode);
        world.label(Label::Thinking);
        told!(world, Told::Label(Label::Thinking) => ());
        assert_eq!(world.busy.get(), expected, "{mode:?}");
        world.label(Label::Asking);
        told!(world, Told::Label(Label::Asking) => ());
        assert!(!world.busy.get(), "they answer with the same mouse");
        if mode == Mode::Drive {
            world.line("c_1", "hold shift");
            told!(world, Told::Step(_) => ());
            assert!(world.busy.get(), "their click would be another one");
        }
    }
}

#[tokio::test(flavor = "local")]
async fn a_question_waits_for_the_user_and_its_step_tells_for_how_long() {
    let mut world = World::new(|_| {});
    world.seen().await;
    let ask = |id: &str| json!({"confirm_id": id, "cmd_id": "c_1", "summary": "Send it", "countdown_s": 60.0});
    world.label(Label::Asking);
    world.says(ev::CONFIRM_REQUEST, ask("ask_1"));
    let asked = told!(world, Told::Asks { about, by_itself, .. } => (about, by_itself));
    assert_eq!(asked, ("Send it".into(), false));
    std::thread::sleep(Duration::from_millis(20));
    world.session.answer(true);
    world.session.answer(false);
    let expected = ConfirmReply {
        confirm_id: "ask_1".into(),
        approved: true,
    };
    assert_eq!(world.event().await, ClientEvent::ConfirmReply(expected));
    world.label(Label::Working);
    world.line("c_1", "press return");
    world.line("c_2", "press tab");
    let asked = told!(world, Told::Step(step) => step.asked);
    assert!((20.0..10_000.0).contains(&asked), "{asked}");
    assert_eq!(told!(world, Told::Step(step) => step.asked), 0.0);
    // After a no, another line comes.
    world.says(ev::CONFIRM_REQUEST, ask("ask_2"));
    told!(world, Told::Asks { .. } => ());
    std::thread::sleep(Duration::from_millis(20));
    world.session.answer(false);
    world.line("c_3", "press tab");
    assert_eq!(told!(world, Told::Step(step) => step.asked), 0.0);
    // The brain does not wait for ever.
    world.label(Label::Asking);
    world.says(ev::CONFIRM_REQUEST, ask("ask_3"));
    world.label(Label::Working);
    told!(world, Told::NeverMind => ());
    world.so_far().await;
    world.session.answer(true);
    world.session.remember("the next thing".into());
    let next = world.until(|message| {
        event(message).filter(|event| !matches!(event, ClientEvent::ClientState(_) | ClientEvent::CommandResults(_)))
    });
    assert!(matches!(next.await, ClientEvent::MemorySet(_)));
}

#[tokio::test(flavor = "local")]
async fn what_the_agent_shows_is_there_when_the_app_says_so() {
    let mut world = World::new(|_| {});
    world.seen().await;
    world.line("c_1", "circle 10 20 30");
    let showing = told!(world, Told::Shows(showing) => showing);
    assert_eq!(showing.line.to_string(), "circle 10 20 30");
    assert_eq!(showing.on.picture.unwrap().width, 200);
    assert!(showing.done.send(Err(Refusal::new(NotDone::DrawLimit))).is_ok());
    assert_eq!(world.result().await.error.as_deref(), Some("draw_limit"));
    world.line("c_2", "circle 10 20 30");
    drop(told!(world, Told::Shows(showing) => showing));
    assert_eq!(world.result().await.error.as_deref(), Some("interrupted"));
}

/// The words of a text that could not be typed come that way.
#[tokio::test(flavor = "local")]
async fn words_on_a_card_need_no_picture() {
    let mut world = World::new(|_| {});
    assert!(world.eyes.send(Seen::Held(Hold::NoBounds)).is_ok());
    world.lines(json!([{"cmd_id": "c_1", "line": "answer \"llego tarde\""}]));
    let showing = told!(world, Told::Shows(showing) => showing);
    assert_eq!(showing.line.to_string(), "answer \"llego tarde\"");
    assert!(showing.done.send(Ok(())).is_ok());
    assert!(world.result().await.ok);
}

#[tokio::test(flavor = "local")]
async fn while_something_is_hidden_the_brain_knows_why() {
    let mut world = World::new(|_| {});
    world.describe_editor();
    world.seen().await;
    let why = Hold::NoBounds;
    world.so_far().await;
    assert!(world.eyes.send(Seen::Held(why)).is_ok());
    let mut states = world.so_far().await.into_iter().filter_map(event);
    let Some(ClientEvent::ClientState(state)) = states.next_back() else {
        panic!("it hears so at once")
    };
    assert_eq!(state.frames_held.as_deref(), Some(why.reason()));
    world.says(ev::AX_QUERY, json!({"query_id": "ax_1"}));
    assert_eq!(world.found().await.elements, [], "it would see some of it there");
    assert_eq!(
        told!(world, Told::Sees(sees) if sees != Sees::Screen => sees),
        Sees::Hidden(why)
    );
    world.shows(b"the next one");
    // A picture that comes before it knows would count for nothing.
    let first = world.until(|message| match message {
        Message::Media(_) => Some("a picture"),
        message => match event(message) {
            Some(ClientEvent::ClientState(state)) if state.frames_held.is_none() => Some("a state"),
            _ => None,
        },
    });
    assert_eq!(first.await, "a state");
    assert_eq!(told!(world, Told::Sees(sees) => sees), Sees::Screen);
}

#[tokio::test(flavor = "local")]
async fn in_the_only_app_the_brain_gets_its_elements_and_can_use_them() {
    let mut world = World::new(|settings| {
        settings.mode = Mode::Background;
        settings.only_app = Some("Editor".into());
    });
    let save = world.describe_editor();
    let process = Process {
        pid: EDITOR,
        started: 2,
    };
    let editor = world.desk.apps().pop().unwrap();
    assert!(world.eyes.send(Seen::Bound(editor, process)).is_ok());
    world.shows(b"a picture");
    let table = world.until(|message| match event(message) {
        Some(ClientEvent::AxElements(table)) => Some(table),
        _ => None,
    });
    let table = table.await;
    assert_eq!((&*table.table, table.frame_seq), ("e1", 1));
    let elements = table.elements.unwrap();
    let button = elements
        .iter()
        .find(|element| element.title.as_deref() == Some("Save"))
        .unwrap();
    let element = json!({"table": "e1", "n": button.n});
    world.lines(json!([{"cmd_id": "c_1", "line": format!("press #{}", button.n.unwrap()), "element": element}]));
    let result = world.result().await;
    assert_eq!((result.ok, result.error), (true, None));
    assert_eq!(save.done(), ["AXPress"]);
    assert_eq!(told!(world, Told::Acts(at) => at), Point::new(40.0, 30.0));
    save.forget();
    world.lines(json!([{"cmd_id": "c_2", "line": format!("box #{}", button.n.unwrap()), "element": element}]));
    assert_eq!(world.result().await.error.as_deref(), Some("stale_target"));
    // Another program than the one in the pictures has its name now.
    let editor = world.desk.apps().pop().unwrap();
    let ended = Process { started: 1, ..process };
    assert!(world.eyes.send(Seen::Bound(editor, ended)).is_ok());
    world.so_far().await;
    world.line("c_3", "press tab");
    assert_eq!(world.result().await.error.as_deref(), Some("no_target_app"));
}

#[tokio::test(flavor = "local")]
async fn no_elements_leave_once_something_is_hidden() {
    let mut world = World::new(|settings| settings.only_app = Some("Editor".into()));
    world.describe_editor();
    let process = Process {
        pid: EDITOR,
        started: 2,
    };
    let editor = world.desk.apps().pop().unwrap();
    assert!(world.eyes.send(Seen::Bound(editor, process)).is_ok());
    world.shows(b"a picture");
    assert!(world.eyes.send(Seen::Held(Hold::NoBounds)).is_ok());
    // The second report comes long after the elements were read.
    for _ in 0..3 {
        let next = world.until(|message| match event(message)? {
            ClientEvent::ClientState(_) => Some("a report"),
            ClientEvent::AxElements(_) => Some("elements"),
            _ => None,
        });
        assert_eq!(next.await, "a report");
    }
}

#[tokio::test(flavor = "local")]
async fn the_brain_hears_what_has_the_keys_and_what_accessibility_lists() {
    let mut world = World::new(|_| {});
    world.describe_editor();
    world.seen().await;
    world.line("c_1", "press tab");
    let after = |state: &ClientState| state.ax_focus.as_ref().is_some_and(|focus| focus.after_cmd.is_some());
    let state = world.state(after).await;
    let focus = state.ax_focus.unwrap();
    assert_eq!(
        (&*focus.role, &*focus.title, focus.after_cmd.as_deref()),
        ("AXTextField", "Title", Some("c_1"))
    );
    assert_eq!(state.frontmost_app.as_deref(), Some("Editor"));
    world.says(ev::AX_QUERY, json!({"query_id": "ax_1"}));
    let found = world.found().await;
    assert_eq!(found.query_id, "ax_1");
    assert!(
        found
            .elements
            .iter()
            .any(|element| element.title.as_deref() == Some("Save"))
    );
}

#[tokio::test(flavor = "local")]
async fn the_brain_learns_what_has_the_keys_when_no_picture_leaves_either() {
    let mut world = World::new(|_| {});
    world.describe_editor();
    world.seen().await;
    assert!(world.eyes.send(Seen::Held(Hold::NoBounds)).is_ok());
    world.says(ev::AX_QUERY, json!({"query_id": "ax_1", "focus": true}));
    let found = world.found().await;
    let [field] = &found.elements[..] else {
        panic!("one thing has them: {:?}", found.elements)
    };
    assert_eq!((&*field.role, field.title.as_deref()), ("AXTextField", Some("Title")));
    assert_eq!(field.app.as_deref(), Some("org.example.editor"));
}

#[tokio::test(flavor = "local")]
async fn the_brain_learns_what_a_click_would_press() {
    let mut world = World::new(|_| {});
    world.describe_editor();
    world.seen().await;
    // Lines are checked side by side, so it asks about several at once.
    for (question, x) in [("ax_1", 20), ("ax_2", 150)] {
        let at = json!({"x": x, "y": 15, "frame_seq": 1});
        world.says(ev::AX_QUERY, json!({"query_id": question, "at": at}));
    }
    let (save, nothing) = (world.found().await, world.found().await);
    assert_eq!((&*save.query_id, save.elements.len()), ("ax_1", 1));
    assert_eq!(save.elements[0].title.as_deref(), Some("Save"));
    assert_eq!((&*nothing.query_id, nothing.elements.len()), ("ax_2", 0));
}

#[tokio::test(flavor = "local")]
async fn the_brain_finds_what_is_open_over_the_app_unless_it_works_in_that_app_alone() {
    let everywhere = (None, vec!["Mute", "Save"], "Mute");
    let in_editor = (Some("Editor".to_string()), vec!["Save"], "Save");
    for (only_app, listed, pressed) in [everywhere, in_editor] {
        let mut world = World::new(|settings| settings.only_app = only_app);
        world.describe_editor();
        let mute = FakeElement::new("AXButton").titled("Mute");
        let mute = mute.placed(Rect::new(20.0, 20.0, 40.0, 20.0));
        let area = Rect::new(10.0, 10.0, 100.0, 100.0);
        let panel = FakeElement::new("AXWindow").of(CHAT).placed(area).around(&[mute]);
        let chat = FakeElement::new("AXApplication").of(CHAT).placed(area);
        let chat = chat.around(std::slice::from_ref(&panel));
        let windows = Attribute::Elements(vec![panel]);
        world.desk.describe(CHAT, chat.with("AXWindows", windows));
        world.desk.float_window(2, CHAT, area);
        world.seen().await;
        let titles = |found: AxResult| -> Vec<_> { found.elements.into_iter().filter_map(|it| it.title).collect() };
        world.says(ev::AX_QUERY, json!({"query_id": "ax_1"}));
        assert_eq!(titles(world.found().await), listed);
        let at = json!({"x": 20, "y": 15, "frame_seq": 1});
        world.says(ev::AX_QUERY, json!({"query_id": "ax_2", "at": at}));
        assert_eq!(titles(world.found().await), [pressed]);
    }
}

#[tokio::test(flavor = "local")]
async fn what_was_found_stays_here_when_something_was_hidden_meanwhile() {
    let mut world = World::new(|_| {});
    // It takes a moment to look through these.
    let parts: Vec<_> = (0..3000).map(|_| FakeElement::new("AXGroup")).collect();
    let _ = world.describe_editor().around(&parts);
    world.seen().await;
    world.says(ev::AX_QUERY, json!({"query_id": "ax_1"}));
    // It has begun to look.
    yield_now().await;
    assert!(world.eyes.send(Seen::Held(Hold::NoBounds)).is_ok());
    assert_eq!(world.found().await.elements, []);
}

#[tokio::test(flavor = "local")]
async fn the_name_of_another_app_stays_out_of_the_pictures() {
    for (sees_itself, expected) in [(false, "Blocked by Chat"), (true, "Blocked by another app")] {
        let mut world = World::new(|settings| {
            settings.sees_itself = sees_itself;
            settings.only_app = Some("Editor".into());
        });
        world.desk.open_window(2, CHAT, SCREEN);
        world.seen().await;
        world.line("c_1", "click 10 10");
        let why = world.result().await.error.unwrap();
        assert!(!why.contains("Chat"), "{why}");
        assert_eq!(told!(world, Told::Blocked(note) => note), expected);
    }
}

/// Before it begins with that, while a model reads the rest of a request.
#[tokio::test(flavor = "local")]
async fn the_brain_learns_which_app_a_name_would_open() {
    let everywhere = (None, ["Chat", "Editor"].map(Some));
    let in_editor = (Some("Editor".to_string()), [None, Some("Editor")]);
    for (only_app, [chat, editor]) in [everywhere, in_editor] {
        let mut world = World::new(|settings| settings.only_app = only_app);
        for app in ["Chat", "Editor"] {
            let path = format!("/Applications/{app}.app").into();
            world.workspace.knows(&app.to_lowercase(), Place::App(path));
        }
        let downloads = Place::Folder("/Users/me/Downloads".into());
        world.workspace.knows("downloads", downloads);
        for (name, title) in [("chat", chat), ("editor", editor), ("Downloads", None), ("Roma", None)] {
            world.says(ev::AX_QUERY, json!({"query_id": name, "opens": name}));
            let found = world.found().await;
            assert_eq!(found.query_id, name);
            let titles: Vec<_> = found
                .elements
                .iter()
                .map(|app| (&*app.role, app.title.as_deref()))
                .collect();
            assert_eq!(
                titles,
                Vec::from_iter(title.map(|title| ("AXApplication", Some(title))))
            );
        }
        assert!(world.workspace.opened().is_empty() && !world.hands.work().is_acting());
    }
}

#[tokio::test(flavor = "local")]
async fn the_brain_hears_which_app_it_opened() {
    let mut world = World::new(|_| {});
    let path = "/Applications/Chat.app";
    world.workspace.knows("chat", Place::App(path.into()));
    world.workspace.opens_in(CHAT, "Chat");
    world.desk.open_window(2, CHAT, SCREEN);
    world.desk.bring_forward(CHAT);
    world.line("c_1", "open \"Chat\"");
    let result = world.result().await;
    assert_eq!((result.ok, result.error.clone()), (true, None));
    assert_eq!(result.observed.unwrap()["opened_app"], "Chat");
}

/// No picture shows it, and what the user dictated once went into it.
#[tokio::test(flavor = "local")]
async fn the_brain_hears_that_our_own_window_was_in_the_way() {
    let own = std::process::id() as i32;
    for (sees_itself, observed, front) in [(false, Some(json!({"stepped_aside": true})), EDITOR), (true, None, own)] {
        let mut world = World::new(|settings| settings.sees_itself = sees_itself);
        world.desk.open_app(own, "Freefall", "org.example.freefall");
        world.desk.open_window(2, own, SCREEN);
        world.frames.have(Focus::Window);
        let desk = world.desk.clone();
        world.workspace.then(move || desk.bring_forward(EDITOR));
        world.seen().await;
        world.line("c_1", "type \"hi\"");
        let result = world.result().await;
        assert!(result.ok, "{:?}", result.error);
        assert_eq!(result.observed.map(Value::Object), observed);
        assert_eq!(world.desk.front().unwrap().pid, front);
    }
}

/// The model chooses among the names that are there when nobody has that one.
#[tokio::test(flavor = "local")]
async fn the_brain_hears_whose_tab_it_went_to_and_which_there_are() {
    let mut world = World::new(|_| {});
    let window = FakeElement::new("AXWindow").titled("Ana");
    let window = window.taking(&["AXMain"]).doing(&["AXRaise"]);
    let app = FakeElement::new("AXApplication")
        .of(CHAT)
        .around(std::slice::from_ref(&window));
    world
        .desk
        .describe(CHAT, app.with("AXMainWindow", Attribute::Element(window)));
    world.desk.bring_forward(CHAT);
    world.line("c_1", "tab \"ana\"");
    let result = world.result().await;
    assert_eq!((result.ok, result.error), (true, None));
    assert_eq!(result.observed.unwrap()["opened_app"], "Chat");
    world.line("c_2", "tab \"Audio\"");
    let error = world.result().await.error;
    assert_eq!(error.as_deref(), Some("no_tab: Chat: \"Ana\""));
}

#[tokio::test(flavor = "local")]
async fn the_app_hears_where_the_agent_looks_and_where_it_would_act() {
    let mut world = World::new(|_| {});
    world.seen().await;
    world.says(
        ev::SAFETY_STARTED,
        json!({"cmd_id": "c_1", "target": {"x": 10, "y": 10}, "frame_seq": 1}),
    );
    assert_eq!(told!(world, Told::Plans(at) => at), Point::new(21.0, 21.0));
    let finished = |data| world.says(ev::SAFETY_FINISHED, data);
    finished(json!({"cmd_id": "c_1", "outcome": "allow", "reason": "fine"}));
    finished(json!({"cmd_id": "c_1", "outcome": "block", "reason": "it pays"}));
    finished(json!({"cmd_id": "c_1", "withdrawn": true}));
    let ink = json!({"shape": "rect", "x": 10, "y": 20, "w": 30, "h": 40, "ttl_ms": 1200});
    world.says(ev::INK_DRAW, ink);
    assert_eq!(told!(world, Told::GivesUp(why) => why).as_deref(), Some("it pays"));
    assert_eq!(told!(world, Told::GivesUp(why) => why), None);
    let (area, time) = told!(world, Told::Looked(InkShape::Rect, area, time) => (area, time));
    assert_eq!((area, time.as_millis()), (Rect::new(21.0, 41.0, 60.0, 80.0), 1200));
}

/// The user goes on in another app while it works in the editor behind.
#[tokio::test(flavor = "local")]
async fn the_lines_of_a_task_go_on_from_each_other_and_from_no_others() {
    let mut world = World::new(|settings| settings.mode = Mode::Background);
    for (app, field) in [(EDITOR, "Note"), (CHAT, "Message")] {
        let element = |role| FakeElement::new(role).of(app);
        let caret = Attribute::Element(element("AXTextArea").titled(field));
        world
            .desk
            .describe(app, element("AXApplication").with("AXFocusedUIElement", caret));
    }
    world.desk.open_window(2, CHAT, Rect::new(200.0, 0.0, 200.0, 200.0));
    world.seen().await;
    world.task(1, "active");
    world.reply("click 10 10").await;
    world.desk.bring_forward(CHAT);
    // News of it, one for later, and one that was closed.
    for (id, state) in [(1, "active"), (2, "queued"), (3, "done")] {
        world.task(id, state);
    }
    world.says(ev::LIVE_ACTIVITY, json!({"who": "agent", "active": false}));
    assert_eq!(world.gets_keys().await, To::Process(EDITOR));
    world.task(1, "done");
    // The brain judges the next line by what it hears of the caret.
    world
        .state(|state| state.ax_focus.as_ref().is_some_and(|focus| focus.title == "Message"))
        .await;
    assert_eq!(world.gets_keys().await, To::Process(CHAT));
    // Another program that acts line by line begins no task.
    world.reply("click 10 10").await;
    assert_eq!(world.gets_keys().await, To::Process(EDITOR));
    world.task(4, "active");
    assert_eq!(world.gets_keys().await, To::Process(CHAT));
}

#[tokio::test(flavor = "local")]
async fn what_live_does_goes_on_until_they_say_something_new() {
    let mut world = World::new(|settings| settings.mode = Mode::Background);
    let field = world.describe_field(FakeElement::new("AXTextField"));
    world
        .workspace
        .knows("editor", Place::App("/Applications/Editor.app".into()));
    world.workspace.opens_in(EDITOR, "Editor");
    world.seen().await;
    world.desk.bring_forward(CHAT);
    let hears = |world: &World, activity: &[Value]| {
        activity.iter().for_each(|it| world.says(ev::LIVE_ACTIVITY, it.clone()));
    };
    let talks = [true, false].map(|active| json!({"who": "user", "active": active}));
    world.reply("open \"Editor\"").await;
    assert_eq!(world.gets_keys().await, To::Process(EDITOR));
    world.reply("click 10 10").await;
    world.reply("type \"Dear \"").await;
    // It asked for the name, and they say it.
    hears(&world, &talks);
    world.reply("type \"Ana\"").await;
    // They cut it off.
    hears(&world, &[json!({"who": "agent", "active": false, "interrupted": true})]);
    hears(&world, &talks);
    world.reply("type \" Maria\"").await;
    assert_eq!(field.value().as_deref(), Some("Dear Ana Maria"));
    hears(&world, &[json!({"who": "agent", "active": false})]);
    hears(&world, &talks);
    assert_eq!(world.gets_keys().await, To::Process(CHAT));
}

#[tokio::test(flavor = "local")]
async fn an_answer_is_inserted_where_the_user_is_writing() {
    let mut world = World::new(|settings| settings.mode = Mode::Background);
    world.seen().await;
    world.reply("click 10 10").await;
    world.desk.bring_forward(CHAT);
    world.session.insert("Dear Ana".into());
    assert_eq!(world.gets_keys().await, To::Process(CHAT));
    world.reply("click 10 10").await;
    world.knows(Label::Working).await;
    world.session.insert("Dear Ana".into());
    assert_eq!(world.gets_keys().await, To::Process(EDITOR), "it is refused");
}

#[tokio::test(flavor = "local")]
async fn what_the_user_says_and_wants_gets_to_the_brain() {
    let mut world = World::new(|_| {});
    world.desk.point(Point::new(5.0, 6.0));
    let session = world.session.clone();
    session.ask("open Notes".into(), false);
    session.ask("open Notes".into(), true);
    session.ask_as_spoken("open Notes".into());
    session.end_of_speech();
    session.start_live(true);
    session.stop_live();
    session.insert("the answer".into());
    session.stop(NackScope::Escape);
    let mut heard = vec![];
    while heard.len() < 9 {
        heard.push(world.event().await);
    }
    let text = |replay, spoken| {
        ClientEvent::InputTextAppend(InputTextAppend {
            text: "open Notes".into(),
            replay,
            spoken,
        })
    };
    assert_eq!(
        heard[1..4],
        [text(None, None), text(Some(true), None), text(None, Some(true))]
    );
    let pointer = Some(brain::Point { x: 5.0, y: 6.0 });
    assert_eq!(heard[4], ClientEvent::InputAudioEnd(InputAudioEnd { pointer }));
    let live = LiveStart {
        provider: None,
        speak: Some(true),
    };
    assert_eq!(heard[5..7], [ClientEvent::LiveStart(live), ClientEvent::LiveStop]);
    assert!(matches!(&heard[7], ClientEvent::AnswerInsert(answer) if answer.text == "the answer"));
    assert!(matches!(&heard[8], ClientEvent::InputNack(stopped) if stopped.scope == NackScope::Escape));
}

#[tokio::test(flavor = "local")]
async fn the_app_hears_the_voice_and_when_the_brain_is_gone() {
    let mut world = World::new(|_| {});
    let sound = media::encode(MediaKind::VoiceOut, 0.0, 1, &[1, 0, 254, 255]);
    world.brain.told.send(Message::Media(sound)).unwrap();
    world.brain.told.send(Message::Text("nonsense".into())).unwrap();
    world.says(ev::SAY, json!(Say { text: "hello".into() }));
    assert_eq!(told!(world, Told::Voice(samples) => samples), [1, -2]);
    assert_eq!(told!(world, Told::Says(text) => text), "hello");
    world.brain.told = unbounded_channel().0;
    told!(world, Told::Ended => ());
    soon(&mut world.work).await;
}

#[tokio::test(flavor = "local")]
async fn a_session_that_closes_leaves_nothing_held() {
    let mut world = World::new(|_| {});
    world.seen().await;
    world.line("c_1", "hold shift");
    assert!(world.result().await.ok);
    soon(world.session.close()).await;
    assert!(world.hands.work().held().is_empty());
}
