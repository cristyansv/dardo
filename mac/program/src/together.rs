//! The app and a brain of this program, with a Mac, a model and a user that
//! the tests play.

use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::slice;
use std::sync::Arc;
use std::time::{Duration, Instant};

use freefall_app::testing::{FakeMac, FakeSound, LEFT, home};
use freefall_app::{Places, Ports, Rehearsal, Settings, View, Wish, first_view};
use freefall_eyes::{Seen, Shot, Sight};
use freefall_hands::{Input, Takeover, To};
use freefall_http::testing::{Answer, StubServer};
use freefall_kernel::Job;
use freefall_picture::Picture;
use freefall_protocol::Mode;
use freefall_protocol::brain::{End, Order, OrderLine};
use freefall_stage::testing::Read;
use freefall_stage::{Choices, Scene, Stage, Touch};
use freefall_system::testing::FakeElement;
use freefall_system::{Attribute, Desk as _, Mapping, Point, Rect};
use freefall_update::testing::FakeUpdates;
use serde_json::json;
use tempfile::TempDir;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::sync::watch;
use tokio::time::sleep;

use crate::brains::Brains;
use crate::diary::Diary;

const EDITOR: i32 = 10;
const CHAT: i32 = 11;
const TERMINAL: i32 = 12;
const SCREEN: Rect = Rect::new(0.0, 0.0, 400.0, 200.0);
const MODEL: &str = "vllm:editor";

struct World {
    mac: Rc<FakeMac>,
    wishes: UnboundedSender<Wish>,
    touches: UnboundedSender<Touch>,
    view: watch::Receiver<View>,
    scene: watch::Receiver<Scene>,
    _model: StubServer,
    _running: (Job<()>, Job<()>),
    home: TempDir,
}

impl World {
    /// Freefall is ready, and an editor with this button is in front. The
    /// model answers with `replies`, on a server of the user's.
    async fn new<const N: usize>(settings: Settings, button: &str, replies: [&str; N]) -> World {
        let server = StubServer::start(replies.map(reply));
        let model = server.url("/v1");
        // No test fetches a speech model.
        let (home, env) = home(&[("FREEFALL_VLLM_BASE_URL", &model), ("FREEFALL_STT", "off")]);
        let mac = Rc::new(FakeMac::with_two_displays());
        mac.desk.open_app(EDITOR, "Editor", "org.example.editor");
        mac.desk.open_window(1, EDITOR, SCREEN);
        mac.desk.describe(EDITOR, editor(button));
        let ports = Ports {
            brains: Rc::new(Brains::new(env.clone())),
            mac: mac.clone(),
            sound: Rc::new(FakeSound::default()),
            updates: Rc::new(FakeUpdates::default()),
            diary: Rc::new(Diary::new(diary(&home))),
            places: Places {
                app: PathBuf::from("/Applications/Freefall.app"),
                folder: home.path().join("app"),
            },
            env,
        };
        let first = View {
            settings: Arc::new(settings),
            ..first_view("1.2.3", &ports.places)
        };
        let (wishes, wished) = unbounded_channel();
        let (touches, touched) = unbounded_channel();
        let (seen, view) = watch::channel(first);
        let (stage, scene) = Stage::new(Choices::default(), Instant::now());
        let app = Job::spawn(freefall_app::run(ports, wished, seen, stage, touched));
        let screen = Job::spawn(film(mac.clone()));
        let world = World {
            mac,
            wishes,
            touches,
            view,
            scene,
            _model: server,
            _running: (app, screen),
            home,
        };
        world.until(|view| view.asks).await;
        world.wishes.send(Wish::Agree(true)).unwrap();
        world.until(|view| view.doing.is_some()).await;
        world
    }

    fn ask(&self, text: &str) {
        self.wishes.send(Wish::Ask(text.into())).unwrap();
    }

    /// However long that takes on a busy Mac. Cargo names a test that waits for
    /// what never comes.
    async fn until(&self, is_so: impl FnMut(&View) -> bool) -> View {
        let mut view = self.view.clone();
        view.wait_for(is_so).await.expect("the app runs").clone()
    }

    /// What they asked for is over, whatever came of it.
    async fn ends(&self) -> View {
        self.until(|view| !view.orders.is_empty()).await
    }

    async fn is_asked(&self) {
        self.sees(|read| read.asks.is_some()).await;
    }

    /// Something is about to happen by itself.
    async fn is_told(&self) {
        self.sees(|read| read.notice.is_some()).await;
    }

    async fn sees(&self, that: fn(&Read) -> bool) {
        let mut scene = self.scene.clone();
        let that = |scene: &Scene| that(&scene.read(Instant::now()));
        // Whoever holds the scene that it finds holds up the stage.
        drop(scene.wait_for(that).await.expect("the app runs"));
    }

    /// Where it clicked, and what for: `To::Nowhere` in a dry run.
    fn clicks(&self) -> Vec<(Point, To)> {
        let sent = self.mac.sent.sent().into_iter();
        let presses = sent.filter_map(|(input, to)| match input {
            Input::Down { at, .. } => Some((at, to)),
            _ => None,
        });
        presses.collect()
    }
}

/// The lines that ran.
fn done(order: &Order) -> Vec<&str> {
    let ran = order.did.iter().filter(|did| did.how == OrderLine::OK);
    ran.map(|did| &*did.line).collect()
}

fn diary(home: &TempDir) -> PathBuf {
    home.path().join("app/diary.txt")
}

/// It works in the editor only, and nobody talks to it.
fn in_editor(mode: Mode, model: &str) -> Settings {
    Settings {
        model: Some(model.into()),
        mode,
        drive: true,
        only_app: Some("Editor".into()),
        live: false,
        ..Settings::default()
    }
}

/// An editor whose only button says this.
fn editor(button: &str) -> Arc<FakeElement> {
    let element = |role| FakeElement::new(role).of(EDITOR);
    let area = Rect::new(40.0, 30.0, 80.0, 20.0);
    let button = element("AXButton").titled(button).placed(area).doing(&["AXPress"]);
    let window = element("AXWindow").placed(SCREEN).around(&[button]);
    element("AXApplication").with("AXWindows", Attribute::Elements(vec![window]))
}

fn reply(lines: &str) -> Answer {
    let piece = json!({"choices": [{"delta": {"content": lines}}]});
    let body = format!("data: {piece}\n\ndata: [DONE]\n\n");
    Answer::ok(body).header("content-type", "text/event-stream")
}

/// The windows of the editor, half as large, and never twice the same: as with
/// a clock in a corner. Where the model clicks nothing changes.
async fn film(mac: Rc<FakeMac>) {
    let mapping = Mapping {
        width: 200,
        height: 100,
        display: LEFT,
        area: SCREEN,
    };
    let (editor, process) = (mac.desk.apps().remove(0), mac.desk.process(EDITOR).unwrap());
    let mut watches = 0;
    for number in 0.. {
        let looks_at = mac.looks_at();
        if mac.looked() > watches {
            watches = mac.looked();
            if matches!(looks_at, Some(Sight::App(_))) {
                mac.see(Seen::Bound(editor.clone(), process));
            }
        }
        if looks_at.is_some() {
            let mut picture = Picture {
                width: 200,
                height: 100,
                rgb: vec![90; 200 * 100 * 3],
            };
            if number % 2 == 0 {
                let clock = 90 * 200 * 3;
                picture.rgb[clock..].fill(200);
            }
            mac.see(Seen::Shot(Shot {
                jpeg: picture.to_jpeg(80),
                mapping,
                windows: None,
                changed: None,
                captured: Instant::now(),
            }));
        }
        sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "local")]
async fn the_demo_shows_what_it_would_do_and_does_nothing() {
    let world = World::new(in_editor(Mode::Drive, "fake:demo"), "New note", []).await;
    world.wishes.send(Wish::Rehearse("show me".into())).unwrap();
    world.until(|view| view.rehearsal == Some(Rehearsal::Done)).await;
    assert_eq!(world.clicks(), [(Point::new(201.0, 101.0), To::Nowhere)]);
}

#[tokio::test(flavor = "local")]
async fn it_clicks_where_the_model_says() {
    let replies = ["click 40 20\ndone \"It is there.\"\n"];
    let world = World::new(in_editor(Mode::Drive, MODEL), "New note", replies).await;
    world.ask("I want to write something");
    let view = world.ends().await;
    assert_eq!(world.clicks(), [(Point::new(81.0, 41.0), To::System)]);
    let order = &view.orders[0];
    assert_eq!(
        (&*order.said, done(order)),
        ("I want to write something", vec!["click 40 20", "done (12 letters)"])
    );
    let no_model_checks_it_here = Some("Not verified: (12 letters)");
    assert_eq!(order.why.as_deref(), no_model_checks_it_here);
}

/// The app reads no key.
#[tokio::test(flavor = "local")]
async fn a_model_that_needs_a_key_is_said_with_what_to_do() {
    let world = World::new(in_editor(Mode::Drive, "openai:gpt-6-luna"), "New note", []).await;
    let view = world.until(|view| view.problem.is_some()).await;
    let notice = view.problem.unwrap().notice;
    assert_eq!(notice.short, "OpenAI is not ready");
    let what = "OpenAI needs an API key, and this app uses none: name another model in ~/.config/freefall/config.toml.";
    assert_eq!(notice.full, what);
}

#[tokio::test(flavor = "local")]
async fn nothing_that_matters_happens_without_their_yes() {
    let in_editor = || Settings {
        ask_first: true,
        ..in_editor(Mode::Drive, MODEL)
    };
    let on_the_screen = || Settings {
        only_app: None,
        ..in_editor()
    };
    for (settings, yes) in [
        (in_editor(), false),
        (in_editor(), true),
        (on_the_screen(), false),
        (on_the_screen(), true),
    ] {
        let replies = ["click 40 20\ndone \"It is gone.\"\n", "done \"Nothing was done.\"\n"];
        let world = World::new(settings, "Delete account", replies).await;
        world.ask("I do not want this any more");
        world.is_asked().await;
        assert_eq!(world.clicks(), []);
        world.touches.send(if yes { Touch::Yes } else { Touch::No }).unwrap();
        world.ends().await;
        assert_eq!(world.clicks().len(), usize::from(yes));
    }
}

/// Theirs, or of the model, or of the screen.
#[tokio::test(flavor = "local")]
async fn no_word_of_it_all_is_in_the_diary() {
    let settings = Settings {
        ask_first: true,
        ..in_editor(Mode::Drive, MODEL)
    };
    let replies = ["click 40 20\ntype \"aubergine\"\ndone \"Your bassoon arrives tomorrow.\"\n"];
    let world = World::new(settings, "Delete cinnamon", replies).await;
    world.ask("Buy dulcimer strings online");
    world.is_asked().await;
    world.touches.send(Touch::Yes).unwrap();
    world.ends().await;
    let diary = fs::read_to_string(diary(&world.home)).unwrap().to_lowercase();
    let happened = [
        "version 1.2.3 starts",
        "thinks",
        "asks before it goes on",
        "it may go on",
        "works",
        "error: unverified",
    ];
    for told in happened {
        assert!(diary.contains(told), "{told}: {diary}");
    }
    let said = "aubergine your bassoon arrives tomorrow delete cinnamon buy dulcimer strings online editor";
    for word in said.split(' ') {
        assert!(!diary.contains(word), "{word}: {diary}");
    }
}

/// And without `ask_first` they see it coming, and have a moment to stop it.
#[tokio::test(flavor = "local")]
async fn what_they_did_not_ask_for_happens_unless_they_stop_it() {
    for stops in [false, true] {
        let settings = Settings {
            countdown: 1,
            ..in_editor(Mode::Drive, MODEL)
        };
        let replies = ["click 40 20\ndone \"It is gone.\"\n", "done \"Nothing was done.\"\n"];
        let world = World::new(settings, "Delete account", replies).await;
        world.ask("I do not want this any more");
        world.is_told().await;
        assert_eq!(world.clicks(), []);
        if stops {
            world.mac.touch(Takeover::Escape);
        }
        world.ends().await;
        assert_eq!(world.clicks().len(), usize::from(!stops));
    }
}

/// What they sent waits in Claude Code, which compacts its conversation: no
/// key hurries that.
#[tokio::test(flavor = "local")]
async fn a_text_that_waits_in_a_terminal_is_never_said_to_be_sent() {
    let line = "─".repeat(40);
    let shown = format!(
        "❯ Does it build?\n  ⎿  Queued · ctrl+x ctrl+s to send now\n✽ Compacting conversation… (4s)\n{line}\n❯ \n{line}"
    );
    for words in ["y envía", "envíalo", "send it"] {
        let settings = Settings {
            only_app: None,
            countdown: 1,
            ..in_editor(Mode::Drive, MODEL)
        };
        let replies = [
            "press ctrl+x\npress ctrl+s\ndone \"Enviado.\"\n",
            "done \"Está en la cola.\"\n",
        ];
        let world = World::new(settings, "New note", replies).await;
        let field = FakeElement::new("AXTextArea").of(TERMINAL);
        let field = field.with("AXValue", Attribute::Text(shown.clone()));
        let terminal = FakeElement::new("AXApplication").of(TERMINAL);
        let terminal = terminal.with("AXFocusedUIElement", Attribute::Element(field));
        world.mac.desk.open_app(TERMINAL, "Terminal", "com.apple.Terminal");
        world.mac.desk.describe(TERMINAL, terminal);
        world.ask(words);
        let view = world.ends().await;
        assert_eq!(world.mac.sent.sent(), [], "{words}");
        assert_eq!(done(&view.orders[0]), ["done (16 letters)"], "{words}: it waits");
    }
}

/// What is open is known by then, so nobody has to look for it.
#[tokio::test(flavor = "local")]
async fn a_tab_comes_up_by_its_name_and_no_model_is_asked() {
    let settings = Settings {
        only_app: None,
        ..in_editor(Mode::Drive, MODEL)
    };
    for words in [
        "Vete a Freefall",
        "vale, vete a la tab de freefall",
        "go to Freefall",
        "dos",
    ] {
        let world = World::new(settings.clone(), "New note", []).await;
        let tabs =
            ["◑ audio", "✳ freefall"].map(|name| FakeElement::new("AXRadioButton").titled(name).doing(&["AXPress"]));
        let second = Arc::downgrade(&tabs[1]);
        let shows = move || {
            let tab = second.upgrade().unwrap();
            let is_on = !tab.done().is_empty();
            tab.with("AXValue", Attribute::Flag(is_on));
        };
        let bar = FakeElement::new("AXTabGroup").around(&tabs).meanwhile(shows);
        let window = FakeElement::new("AXWindow")
            .titled("audio")
            .around(&[bar])
            .taking(&["AXMain"])
            .doing(&["AXRaise"]);
        let terminal = FakeElement::new("AXApplication").of(TERMINAL);
        let terminal = terminal.with("AXWindows", Attribute::Elements(vec![window.clone()]));
        world.mac.desk.open_app(TERMINAL, "Terminal", "com.apple.Terminal");
        world
            .mac
            .desk
            .describe(TERMINAL, terminal.with("AXMainWindow", Attribute::Element(window)));
        world.ask(words);
        let view = world.ends().await;
        let order = &view.orders[0];
        assert_eq!(order.ended, End::Done, "{words}: {order:?}");
        assert_eq!(tabs[1].done(), ["AXPress"], "{words}");
        assert_eq!(world.mac.sent.sent(), [], "no key and no mouse");
    }
}

/// Everything stops, and then the button of the app says no.
#[tokio::test(flavor = "local")]
async fn who_says_cancel_sees_the_question_of_an_app_go() {
    let settings = Settings {
        only_app: None,
        ..in_editor(Mode::Drive, MODEL)
    };
    let world = World::new(settings, "New note", []).await;
    let [end, no] = ["Terminate", "Cancel"].map(|name| FakeElement::new("AXButton").titled(name).doing(&["AXPress"]));
    let question = FakeElement::new("AXSheet").around(&[end.clone(), no.clone()]);
    let window = FakeElement::new("AXWindow")
        .titled("audio")
        .around(slice::from_ref(&question));
    let goes = move || {
        if !no.done().is_empty() {
            question.forget();
        }
    };
    let terminal = FakeElement::new("AXApplication")
        .of(TERMINAL)
        .with("AXFocusedWindow", Attribute::Element(window))
        .meanwhile(goes);
    world.mac.desk.open_app(TERMINAL, "Terminal", "com.apple.Terminal");
    world.mac.desk.describe(TERMINAL, terminal);
    world.ask("Cancela.");
    let view = world.ends().await;
    let order = &view.orders[0];
    assert_eq!((order.ended, done(order)), (End::Done, vec!["cancel any"]), "{order:?}");
    assert_eq!(end.done(), [""; 0]);
    assert_eq!(world.mac.sent.sent(), [], "no key and no mouse");
}

/// The first one worked in the editor. Then the user goes on in a chat.
#[tokio::test(flavor = "local")]
async fn the_next_task_begins_in_the_app_in_front() {
    let settings = Settings {
        only_app: None,
        ..in_editor(Mode::Background, MODEL)
    };
    let replies = ["click 40 20\ndone \"It is there.\"\n"];
    let world = World::new(settings, "New note", replies).await;
    world.ask("I want to write something");
    world.ends().await;
    world.mac.desk.open_app(CHAT, "Chat", "org.example.chat");
    world.mac.sent.sent();
    world.ask("undo");
    world.until(|view| view.orders.len() == 2).await;
    let sent = world.mac.sent.sent();
    assert!(
        !sent.is_empty() && sent.iter().all(|(_, to)| *to == To::Process(CHAT)),
        "{sent:?}"
    );
}
