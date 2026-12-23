//! The whole app, with a Mac, a brain and a user that the tests play.

mod bringing;
mod diary;
mod hearing;
mod internet;
mod orders;
mod record;
mod recording;
mod updating;
mod welcome;
mod whats_new;
mod yielding;

use std::collections::HashMap;
use std::fs;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use freefall_data::Notes;
use freefall_eyes::{Hold, Seen, Shot, Sight};
use freefall_hands::{Takeover, Tolerance, Twice};
use freefall_kernel::config::{Env, Sources};
use freefall_kernel::{Config, Job};
use freefall_protocol::Mode;
use freefall_protocol::brain::{ClientEvent, DrawKind};
use freefall_stage::keys::{Cap, Keys};
use freefall_stage::testing::Read;
use freefall_stage::{Scene, Speed, TextSize};
use freefall_system::testing::FakeElement;
use freefall_system::{Attribute, Mapping, Point, Rect};
use freefall_update::testing::FakeUpdates;
use freefall_voice::{Access, Heard, Permission};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::time::{pause, sleep, timeout};

use super::*;
use crate::ports::{Provider, SpeechModel};
use crate::testing::{FakeBrain, FakeBrains, FakeDiary, FakeMac, FakeSound, LEFT, RIGHT, home, settle};
use crate::view::{Status, Talk, Way};

const CLAUDE: &str = "claude-code:claude-opus-5-6";
const GEMINI: &str = "gemini:gemini-3.1-flash-lite";
/// It hears them on this Mac.
const EAR: &str = "cohere:transcribe-2-nano";
const EDITOR: i32 = 10;
const SYSTEM_SETTINGS: i32 = 30;

struct World {
    mac: Rc<FakeMac>,
    brains: Rc<FakeBrains>,
    sound: Rc<FakeSound>,
    updates: Rc<FakeUpdates>,
    diary: Rc<FakeDiary>,
    /// Before the app starts: what the user chose the last time.
    settings: Settings,
    env: Env,
    home: TempDir,
    running: Option<Running>,
}

struct Running {
    wishes: UnboundedSender<Wish>,
    touches: UnboundedSender<Touch>,
    view: watch::Receiver<View>,
    scene: watch::Receiver<Scene>,
    app: Job<()>,
}

impl World {
    /// Everything is there and allowed, and the user agreed to everybody.
    /// Live is off.
    fn new() -> World {
        let (home, env) = home(&[]);
        let agreed = ["Anthropic", "Google", "OpenAI"];
        let brains = FakeBrains::default();
        brains.providers.replace(vec![provider("claude-code", None)]);
        brains.speech_models.replace(vec![speech_model(EAR, true)]);
        World {
            mac: Rc::new(FakeMac::with_two_displays()),
            brains: Rc::new(brains),
            sound: Rc::default(),
            updates: Rc::default(),
            diary: Rc::default(),
            settings: Settings {
                welcomed: true,
                model: Some(CLAUDE.into()),
                speech: Some(EAR.into()),
                agreed: Some(agreed.map(String::from).into()),
                live: false,
                ..Settings::default()
            },
            env,
            home,
            running: None,
        }
    }

    /// The same, with Live as they find it.
    fn live() -> World {
        let mut world = World::new();
        world.settings.live = Settings::default().live;
        world
    }

    /// The same, and a session is open.
    async fn ready() -> World {
        let mut world = World::new();
        world.start();
        world.until(|view| view.doing.is_some()).await;
        world.brain().heard();
        world
    }

    /// The same, and Live hears them.
    async fn hearing() -> World {
        World::live().hears().await
    }

    async fn hears(mut self) -> World {
        self.start();
        self.until(|view| view.doing.is_some()).await;
        settle().await;
        self.speak(&[1]).await;
        lives(&self).await;
        self.brain().heard();
        self.brain().voice();
        self
    }

    /// What the user wrote in the settings file of the brain.
    fn set(&self, text: &str) -> PathBuf {
        let folder = self.home.path().join(".config/freefall");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("config.toml");
        fs::write(&file, text).unwrap();
        file
    }

    /// A key that the program finds all the same: the file can name a variable
    /// that holds one.
    fn give_key(&mut self, name: &str) {
        let own = self.env.iter().chain([(name, "k")]);
        self.env = own.map(|(name, value)| (name.into(), value.into())).collect();
    }

    fn start(&mut self) {
        let places = self.places();
        self.settings.save(&settings_file(&places)).unwrap();
        let ports = Ports {
            brains: self.brains.clone(),
            mac: self.mac.clone(),
            sound: self.sound.clone(),
            updates: self.updates.clone(),
            diary: self.diary.clone(),
            places,
            env: self.env.clone(),
        };
        let (wishes, wished) = unbounded_channel();
        let (touches, touched) = unbounded_channel();
        let (seen, view) = watch::channel(first_view("1.2.3", &ports.places));
        let (stage, scene) = Stage::new(Choices::default(), now());
        self.running = Some(Running {
            wishes,
            touches,
            view,
            scene,
            app: Job::spawn(run(ports, wished, seen, stage, touched)),
        });
    }

    /// What macOS says of this from now on.
    fn lack(&self, permission: Permission, access: Access) {
        self.mac.access.borrow_mut().insert(permission, access);
    }

    /// Where the brain has what it keeps.
    fn data(&self) -> PathBuf {
        let sources = Sources {
            env: self.env.clone(),
            ..Sources::default()
        };
        Config::load(sources).unwrap().data_dir
    }

    fn places(&self) -> Places {
        let folder = self.home.path().join("Library/Application Support/Freefall");
        fs::create_dir_all(&folder).unwrap();
        Places {
            app: "/Applications/Freefall.app".into(),
            folder,
        }
    }

    fn running(&self) -> &Running {
        self.running.as_ref().expect("it started")
    }

    fn brain(&self) -> &FakeBrain {
        &self.brains.brain
    }

    /// The user wants this, and the app has done what it could.
    async fn wish(&self, wish: Wish) {
        self.running().wishes.send(wish).unwrap();
        settle().await;
    }

    async fn change(&self, change: impl FnOnce(&mut Settings) + Send + 'static) {
        self.wish(Wish::Change(Box::new(change))).await;
    }

    /// The talk keys go up, after they were down for long enough to speak.
    async fn let_go(&self) {
        sleep(Duration::from_millis(300)).await;
        self.wish(Wish::Talk(false)).await;
    }

    /// The talk keys go down and up again at once.
    async fn tap(&self) {
        self.wish(Wish::Talk(true)).await;
        self.wish(Wish::Talk(false)).await;
    }

    /// Esc, once more, and what it means: see [`freefall_hands::Takeover`].
    async fn escape(&self, means: Option<Takeover>) {
        self.mac.touch(Takeover::Escape);
        if let Some(means) = means {
            self.mac.touch(means);
        }
        settle().await;
    }

    async fn touch(&self, touch: Touch) {
        self.running().touches.send(touch).unwrap();
        settle().await;
    }

    /// The brain says this.
    async fn say(&self, kind: &str, data: Value) {
        self.brain().say(kind, data);
        settle().await;
    }

    /// They say something, and the brain hears of Live with it.
    async fn speak(&self, samples: &[i16]) {
        self.sound.speak(samples);
        settle().await;
    }

    async fn internet(&self, is_there: bool) {
        self.mac.online(is_there);
        settle().await;
    }

    async fn label(&self, label: &str) {
        self.say("computer.label.updated", json!({"label": label})).await;
    }

    async fn task(&self, id: u64, state: &str, title: &str) {
        let task = json!({"task_id": id, "state": state, "title": title, "origin": "user"});
        self.say("task.updated", task).await;
    }

    /// The brain sees the display on the left, with an app on it.
    async fn see(&self) {
        let desk = &self.mac.desk;
        let area = Rect::new(0.0, 0.0, 400.0, 200.0);
        desk.open_app(EDITOR, "Editor", "org.example.editor");
        desk.open_window(1, EDITOR, area);
        let mapping = Mapping {
            width: 200,
            height: 100,
            display: LEFT,
            area,
        };
        let shot = Shot {
            jpeg: b"a picture".into(),
            mapping,
            windows: None,
            changed: None,
            captured: now(),
        };
        self.mac.see(Seen::Shot(shot));
        settle().await;
    }

    /// The brain wants this done. It hears whether it was.
    async fn line(&self, line: &str) -> bool {
        let line = json!({"cmd_id": "c1", "line": line, "frame_seq": 1});
        self.say("computer.commands", json!({"cmds": [line]})).await;
        let result = async {
            loop {
                let mut results = self.brain().heard().into_iter().filter_map(|event| match event {
                    ClientEvent::CommandResults(mut results) => results.results.pop(),
                    _ => None,
                });
                if let Some(result) = results.next() {
                    return result.ok;
                }
                sleep(Duration::from_millis(1)).await;
            }
        };
        let is_done = timeout(Duration::from_secs(8), result).await.expect("a result");
        settle().await;
        is_done
    }

    fn view(&self) -> View {
        self.running().view.borrow().clone()
    }

    fn scene(&self) -> Read {
        self.running().scene.borrow().read(now())
    }

    /// The card of what did not work, once it is there.
    async fn failure(&self) -> String {
        let mut scene = self.running().scene.clone();
        let is_there = scene.wait_for(|scene| scene.read(now()).failed.is_some());
        let scene = timeout(Duration::from_secs(8), is_there)
            .await
            .expect("a card")
            .unwrap();
        scene.read(now()).failed.unwrap()
    }

    /// What the user sees when it is so.
    async fn until(&self, is_so: impl FnMut(&View) -> bool) -> View {
        let mut view = self.running().view.clone();
        match timeout(Duration::from_secs(8), view.wait_for(is_so)).await {
            Ok(view) => view.expect("the app runs").clone(),
            Err(_) => panic!("{:#?}", self.view()),
        }
    }

    /// Another session than the ones before, which are so many.
    async fn after_sessions(&self, before: usize) {
        while self.brain().sessions() == before {
            sleep(Duration::from_millis(1)).await;
        }
        settle().await;
    }
}

fn asked(text: &str) -> impl Fn(&ClientEvent) -> bool {
    move |event| matches!(event, ClientEvent::InputTextAppend(said) if said.text == text)
}

fn provider(vendor: &str, problem: Option<&str>) -> Provider {
    Provider {
        vendor: vendor.into(),
        name: vendor.to_uppercase(),
        problem: problem.map(String::from),
        missing: None,
    }
}

fn speech_model(spec: &str, is_here: bool) -> SpeechModel {
    SpeechModel {
        spec: spec.into(),
        is_here,
    }
}

// ---------------------------------------------------------------- it starts

#[tokio::test(flavor = "local")]
async fn it_opens_a_session_as_the_user_chose() {
    let mut world = World::new();
    world.settings.tolerance = Tolerance::Assistive;
    world.settings.companion = false;
    world.brains.speech_models.replace(vec![speech_model("cohere:x", true)]);
    world.start();
    assert_eq!(world.view().status(), Status::Starting);
    let view = world.until(|view| view.doing.is_some()).await;
    assert_eq!((view.status(), view.problem, view.asks), (Status::Ready, None, false));
    assert_eq!(world.brains.started()[0].provider, CLAUDE);
    assert_eq!(view.speech, [speech_model("cohere:x", true)]);
    assert_eq!(
        (view.talk, world.sound.is_open()),
        (Talk::Off, false),
        "they turned Live off"
    );
    let sharing = view.sharing.unwrap();
    assert_eq!(sharing.to(), ["Anthropic"]);
    let heard = world.brain().heard();
    let ClientEvent::SessionCreate(greeting) = &heard[0] else {
        panic!("{heard:?}")
    };
    assert_eq!((greeting.mode, greeting.drive_consent), (Mode::Drive, Some(true)));
    assert_eq!(world.mac.guard().tolerance.get(), Tolerance::Assistive);
    assert!(world.mac.looks_at().is_some());
}

#[tokio::test(flavor = "local")]
async fn it_works_behind_their_windows_once_they_say_so() {
    let world = World::ready().await;
    world.change(|settings| settings.mode = Mode::Background).await;
    world.after_sessions(1).await;
    let heard = world.brain().heard();
    assert!(matches!(&heard[0], ClientEvent::SessionCreate(greeting) if greeting.mode == Mode::Background));
}

#[tokio::test(flavor = "local")]
async fn who_chose_nobody_to_listen_is_heard_in_live() {
    let mut world = World::new();
    world.settings.speech = None;
    world.set("local_stt = 'parakeet:ultra'");
    world.start();
    world.until(|view| view.doing.is_some()).await;
    assert_eq!(world.brains.started()[0].local_stt, "parakeet:ultra");
}

#[tokio::test(flavor = "local")]
async fn the_doctor_knows_what_the_app_lacks() {
    let mut world = World::new();
    world.settings.model = Some(GEMINI.into());
    world.mac.access.borrow_mut().insert(Permission::Screen, Access::Denied);
    world.start();
    world.until(|view| view.sharing.is_some()).await;
    world.wish(Wish::TalkKeys(Err("another app has them".into()))).await;
    let (check, _) = AppCheck::load(&world.env.home()).unwrap();
    let knows = AppCheck {
        app: "/Applications/Freefall.app".into(),
        lacks: [Lack::Screen].into(),
        some_apps_only: false,
        shortcut_problem: Some("another app has them".into()),
        model: GEMINI.into(),
        missing_key: Some("GEMINI_API_KEY".into()),
    };
    assert_eq!(check, knows);
}

#[tokio::test(flavor = "local")]
async fn it_ends_when_the_user_quits() {
    let mut world = World::ready().await;
    let Running { wishes, app, .. } = world.running.take().unwrap();
    drop(wishes);
    timeout(Duration::from_secs(8), app).await.expect("in time");
    assert!(world.mac.looks_at().is_none());
}

// ----------------------------------------------------- what has to be right

#[tokio::test(flavor = "local")]
async fn nothing_is_sent_before_the_user_agrees() {
    let mut world = World::new();
    world.settings.agreed = None;
    world.start();
    let view = world.until(|view| view.asks).await;
    assert_eq!((view.status(), view.doing), (Status::NeedsYou, None));
    world.wish(Wish::Ask("open Notes".into())).await;
    world.wish(Wish::Talk(true)).await;
    assert_eq!(world.scene().pill, "First see what is sent");
    assert_eq!((world.brain().sessions(), world.sound.is_open()), (0, false));

    world.wish(Wish::Agree(true)).await;
    let view = world.until(|view| view.doing.is_some()).await;
    let named = ["Anthropic".to_owned()].into();
    assert_eq!((view.asks, &view.settings.agreed), (false, &Some(named)));
    let heard = world.brain().heard();
    assert!(heard.iter().any(asked("open Notes")), "{heard:?}");

    world
        .wish(Wish::Change(Box::new(|settings| settings.model = Some(GEMINI.into()))))
        .await;
    let view = world.until(|view| view.asks).await;
    assert_eq!(view.doing, None, "somebody else gets it now");
    world.wish(Wish::Ask("open Mail".into())).await;
    world.wish(Wish::Agree(false)).await;
    assert!(world.view().asks);
    world.change(|settings| settings.model = Some(CLAUDE.into())).await;
    world.until(|view| view.doing.is_some()).await;
    let heard = world.brain().heard();
    assert!(!heard.iter().any(asked("open Mail")), "{heard:?}");
}

#[tokio::test(flavor = "local")]
async fn it_says_what_macos_does_not_allow() {
    let mut world = World::new();
    let access = |permission, access| world.mac.access.borrow_mut().insert(permission, access);
    access(Permission::Screen, Access::Denied);
    access(Permission::Accessibility, Access::Denied);
    access(Permission::Microphone, Access::NotAsked);
    world.brains.providers.replace(vec![provider("gemini", None)]);
    world.start();
    let view = world.until(|view| !view.providers.is_empty()).await;
    assert_eq!(view.problem.unwrap().fix, Fix::Allow(Lack::Screen));
    assert_eq!(view.lacks, Lack::ALL.into());
    world.wish(Wish::Ask("open Notes".into())).await;
    let view = world.view();
    assert_eq!((view.status(), world.brain().sessions()), (Status::NeedsYou, 0));
    assert!(world.scene().pill.starts_with("Turn on Screen"), "{:?}", world.scene());

    world.mac.access.borrow_mut().remove(&Permission::Screen);
    world.wish(Wish::SeePermissions).await;
    assert_eq!(world.view().problem.unwrap().fix, Fix::Allow(Lack::Accessibility));
    world.mac.access.borrow_mut().remove(&Permission::Accessibility);
    world.wish(Wish::SeePermissions).await;
    let view = world.until(|view| view.doing.is_some()).await;
    assert_eq!((view.problem, view.lacks), (None, [Lack::Microphone].into()));
    let heard = world.brain().heard();
    assert!(!heard.iter().any(asked("open Notes")), "that was long ago: {heard:?}");
}

#[tokio::test(flavor = "local")]
async fn it_says_when_macos_allows_only_some_apps_and_goes_on() {
    let world = World::ready().await;
    world.lack(Permission::Accessibility, Access::SomeApps);
    world.wish(Wish::SeePermissions).await;
    let view = world.view();
    let problem = view.problem.unwrap();
    assert_eq!(
        (&*problem.notice.full, problem.fix),
        (SOME_APPS_ONLY, Fix::OpenSettings)
    );
    assert_eq!(world.scene().bubble.as_deref(), Some(SOME_APPS_ONLY));
    assert!(
        view.lacks.is_empty() && view.doing.is_some(),
        "it can still work in those"
    );
    let (check, _) = AppCheck::load(&world.env.home()).unwrap();
    assert!(check.some_apps_only, "the doctor knows it too");

    world.change(|settings| settings.mode = Mode::Background).await;
    assert_eq!(world.view().problem, None, "one of the two ways out");
    world.change(|settings| settings.mode = Mode::Drive).await;
    assert!(world.view().problem.is_some());
    world.lack(Permission::Accessibility, Access::Allowed);
    world.wish(Wish::Again).await;
    assert_eq!(world.view().problem, None, "the other one");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn its_button_leads_to_the_apps_they_chose_and_it_sees_when_they_choose_all() {
    let world = World::ready().await;
    world.wish(Wish::OpenSystemSettings).await;
    assert!(world.mac.opened.borrow().is_empty(), "nothing is to change there");
    world.lack(Permission::Accessibility, Access::SomeApps);
    world.wish(Wish::SeePermissions).await;
    world.wish(Wish::OpenSystemSettings).await;
    assert_eq!(*world.mac.opened.borrow(), [Permission::Accessibility]);
    sleep(Duration::from_secs(60)).await;
    assert!(world.view().problem.is_some());
    world.lack(Permission::Accessibility, Access::Allowed);
    sleep(Duration::from_secs(2)).await;
    assert_eq!(world.view().problem, None);
}

/// An update starts it again, several times a week.
#[tokio::test(flavor = "local")]
async fn that_some_apps_are_not_all_is_said_once_and_not_at_each_start() {
    let mut world = World::new();
    let told = AppCheck {
        app: "/Applications/Freefall.app".into(),
        lacks: [].into(),
        some_apps_only: true,
        shortcut_problem: None,
        model: GEMINI.into(),
        missing_key: None,
    };
    told.save(&world.env.home()).unwrap();
    world.lack(Permission::Accessibility, Access::SomeApps);
    world.start();
    world.until(|view| view.doing.is_some()).await;
    assert_eq!(
        world.view().problem.unwrap().notice.full,
        SOME_APPS_ONLY,
        "the menu says it"
    );
    assert_ne!(world.scene().bubble.as_deref(), Some(SOME_APPS_ONLY));
}

#[tokio::test(flavor = "local")]
async fn it_says_why_it_cannot_read_an_app_they_did_not_choose() {
    let mut world = World::new();
    world.settings.mode = Mode::Background;
    world.lack(Permission::Accessibility, Access::SomeApps);
    world.start();
    world.until(|view| view.doing.is_some()).await;
    assert_ne!(world.scene().bubble.as_deref(), Some(SOME_APPS_ONLY));
    world.mac.see(Seen::Held(Hold::NoAccess));
    settle().await;
    assert_eq!(world.scene().bubble.as_deref(), Some(SOME_APPS_ONLY));
}

#[tokio::test(flavor = "local")]
async fn what_waited_is_not_done_after_a_stop() {
    let mut world = World::new();
    world.settings.agreed = None;
    world.start();
    world.until(|view| view.asks).await;
    world.wish(Wish::Ask("open Notes".into())).await;
    world.wish(Wish::Stop).await;
    world.wish(Wish::Agree(true)).await;
    world.until(|view| view.doing.is_some()).await;
    let heard = world.brain().heard();
    assert!(!heard.iter().any(asked("open Notes")), "{heard:?}");
}

#[tokio::test(flavor = "local")]
async fn what_they_allowed_long_after_it_was_said_counts() {
    let mut world = World::new();
    world.mac.access.borrow_mut().insert(Permission::Screen, Access::Denied);
    world.start();
    world.until(|view| view.problem.is_some()).await;
    world.mac.access.borrow_mut().clear();
    world.wish(Wish::Ask("open Notes".into())).await;
    let view = world.until(|view| view.doing.is_some()).await;
    assert_eq!(view.problem, None);
    assert!(world.brain().heard().iter().any(asked("open Notes")));
}

/// The user, and not the app.
fn open_the_settings_of_macos(world: &World) {
    let desk = &world.mac.desk;
    desk.open_app(SYSTEM_SETTINGS, "System Settings", "com.apple.systempreferences");
}

/// Nothing is allowed yet, and they clicked on "Allow".
async fn macos_asks() -> World {
    let mut world = World::new();
    world.mac.access.replace(HashMap::from([
        (Permission::Microphone, Access::NotAsked),
        (Permission::Accessibility, Access::Denied),
        (Permission::Screen, Access::Denied),
    ]));
    world.start();
    world.until(|view| view.problem.is_some()).await;
    assert_eq!((world.view().asked, world.mac.allowed.borrow().len()), (None, 0));
    world.wish(Wish::Allow).await;
    world
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn macos_asks_for_one_after_another() {
    let world = macos_asks().await;
    let mut asked = vec![];
    for (lack, permission) in [
        (Lack::Microphone, Permission::Microphone),
        (Lack::Accessibility, Permission::Accessibility),
        (Lack::Screen, Permission::Screen),
    ] {
        asked.push(permission);
        sleep(Duration::from_secs(3)).await;
        assert_eq!(world.view().asked, Some((lack, Way::Asks)));
        assert_eq!(*world.mac.allowed.borrow(), asked, "never two at once");
        world.mac.access.borrow_mut().remove(&permission);
        sleep(Duration::from_millis(1100)).await;
    }
    let view = world.view();
    assert_eq!((view.asked, view.problem, world.brain().sessions()), (None, None, 1));
    assert_eq!(
        (world.mac.allowed.borrow().len(), world.mac.opened.borrow().len()),
        (3, 0)
    );
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn the_settings_of_macos_are_left_when_its_question_brought_nothing() {
    let world = macos_asks().await;
    world.mac.access.borrow_mut().remove(&Permission::Microphone);
    sleep(Duration::from_secs(5)).await;
    let now = |way| Some((Lack::Accessibility, way));
    assert_eq!(world.view().asked, now(Way::Asks), "its question is new");
    sleep(Duration::from_secs(2)).await;
    assert_eq!(world.view().asked, now(Way::Settings));
    world.wish(Wish::OpenSystemSettings).await;
    assert_eq!(world.view().asked, now(Way::Asks));
    assert_eq!(*world.mac.opened.borrow(), [Permission::Accessibility]);

    open_the_settings_of_macos(&world);
    sleep(Duration::from_secs(60)).await;
    assert_eq!(world.view().asked, now(Way::Asks), "they look for it there");
    world.mac.desk.quit(SYSTEM_SETTINGS);
    sleep(Duration::from_secs(4)).await;
    assert_eq!(world.view().asked, now(Way::Asks));
    sleep(Duration::from_secs(3)).await;
    assert_eq!(world.view().asked, now(Way::Settings));

    world.mac.access.borrow_mut().remove(&Permission::Accessibility);
    sleep(Duration::from_secs(2)).await;
    assert_eq!(
        world.view().asked,
        Some((Lack::Screen, Way::Asks)),
        "it goes on by itself"
    );
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn an_app_that_runs_does_not_see_that_it_may_look_at_the_screen() {
    let world = macos_asks().await;
    world.mac.access.borrow_mut().remove(&Permission::Microphone);
    world.mac.access.borrow_mut().remove(&Permission::Accessibility);
    sleep(Duration::from_secs(10)).await;
    let now = |way| Some((Lack::Screen, way));
    assert_eq!(world.view().asked, now(Way::Settings), "they were not there");
    open_the_settings_of_macos(&world);
    sleep(Duration::from_secs(20)).await;
    assert_eq!(world.view().asked, now(Way::Asks));
    world.mac.desk.quit(SYSTEM_SETTINGS);
    sleep(Duration::from_secs(7)).await;
    assert_eq!(world.view().asked, now(Way::Restart));
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn at_the_switch_it_says_what_to_do_until_they_click_there() {
    let world = macos_asks().await;
    let click = || world.mac.clicks.set(world.mac.clicks.get() + 1);
    let hint = async || {
        sleep(Duration::from_millis(1100)).await;
        world.scene().hint
    };
    let turn_on = Some("Turn on Dardo".to_owned());
    world.mac.access.borrow_mut().remove(&Permission::Microphone);
    assert_eq!(hint().await, None, "macOS asks for the next");
    click();
    open_the_settings_of_macos(&world);
    assert_eq!(hint().await, turn_on, "its question led them there");
    click();
    assert_eq!(hint().await, None);

    // It asks for the last one over its settings.
    world.mac.access.borrow_mut().remove(&Permission::Accessibility);
    assert_eq!([hint().await, hint().await], [None, turn_on.clone()]);
    click();
    assert_eq!(hint().await, turn_on);
    world.mac.desk.quit(SYSTEM_SETTINGS);
    assert_eq!(hint().await, None, "they are elsewhere");
    sleep(Duration::from_secs(5)).await;
    world.wish(Wish::OpenSystemSettings).await;
    open_the_settings_of_macos(&world);
    assert_eq!(hint().await, turn_on);
    click();
    assert_eq!(hint().await, None, "our button led them there");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn nothing_more_is_asked_after_a_no() {
    let world = macos_asks().await;
    world.lack(Permission::Microphone, Access::Denied);
    sleep(Duration::from_millis(1100)).await;
    assert_eq!(world.view().asked, Some((Lack::Microphone, Way::Settings)), "at once");
    open_the_settings_of_macos(&world);
    sleep(Duration::from_secs(60)).await;
    assert_eq!(
        world.view().asked,
        Some((Lack::Microphone, Way::Asks)),
        "they may change it"
    );
    assert_eq!(*world.mac.allowed.borrow(), [Permission::Microphone]);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn a_brain_that_cannot_start_needs_another_model() {
    let mut world = World::new();
    world.brains.break_with(Some("Claude Code is not installed."));
    world.start();
    let view = world.until(|view| view.problem.is_some()).await;
    let problem = view.problem.unwrap();
    assert_eq!(
        (problem.fix, &*problem.notice.full),
        (Fix::Models, "Claude Code is not installed.")
    );
    world.wish(Wish::Ask("open Notes".into())).await;
    assert_eq!(world.scene().bubble.as_deref(), Some("Claude Code is not installed."));

    world.brains.break_with(None);
    world.wish(Wish::Ask("open Notes".into())).await;
    world.until(|view| view.doing.is_some()).await;
    let heard = world.brain().heard();
    assert!(
        heard.iter().any(asked("open Notes")),
        "it was worth another try: {heard:?}"
    );
}

#[tokio::test(flavor = "local")]
async fn a_provider_that_is_not_ready_is_said_and_does_not_stop_anybody() {
    let mut world = World::new();
    let sign_in = provider("claude-code", Some("Sign in to Claude Code."));
    world.brains.providers.replace(vec![sign_in, provider("ollama", None)]);
    world.start();
    let view = world.until(|view| view.problem.is_some()).await;
    let problem = view.problem.unwrap();
    assert_eq!(
        (problem.fix, &*problem.notice.short),
        (Fix::Models, "CLAUDE-CODE is not ready")
    );
    assert!(view.doing.is_some());
    world.brains.providers.replace(vec![provider("claude-code", None)]);
    world.wish(Wish::Ask("open Notes".into())).await;
    let view = world.view();
    assert_eq!(view.problem, None, "they signed in meanwhile");
    assert!(world.brain().heard().iter().any(asked("open Notes")));
}

#[tokio::test(flavor = "local")]
async fn a_mistake_in_the_settings_file_is_said() {
    let mut world = World::new();
    let file = world.set("provider = 3");
    world.start();
    let view = world.until(|view| view.problem.is_some()).await;
    let problem = view.problem.unwrap();
    assert_eq!((problem.fix, view.doing), (Fix::Again, None));
    assert_eq!(problem.notice.short, "Your settings file has a mistake");
    world.wish(Wish::Again).await;
    assert!(world.view().problem.is_some());
    fs::remove_file(&file).unwrap();
    world.wish(Wish::Again).await;
    let view = world.until(|view| view.doing.is_some()).await;
    assert_eq!(view.problem, None);
}

#[tokio::test(flavor = "local")]
async fn it_does_not_use_the_mouse_when_nobody_could_stop_it() {
    let mut world = World::new();
    world.mac.deaf.set(true);
    world.start();
    let view = world.until(|view| view.problem.is_some()).await;
    assert_eq!(view.problem.unwrap().fix, Fix::Again);
    world.wish(Wish::Ask("open Notes".into())).await;
    assert_eq!(world.brain().sessions(), 0);
    assert!(world.scene().bubble.unwrap().contains("cannot hear the mouse"));
    world.mac.deaf.set(false);
    world.wish(Wish::Ask("open Mail".into())).await;
    let heard = world.brain().heard();
    assert!(heard.iter().any(asked("open Mail")) && !heard.iter().any(asked("open Notes")));
}

#[tokio::test(flavor = "local")]
async fn a_brain_that_ended_comes_back_with_the_next_thing_the_user_wants() {
    let world = World::ready().await;
    world.brain().refuse("It ran out of memory.");
    let view = world.until(|view| view.problem.is_some()).await;
    assert_eq!((view.problem.unwrap().fix, view.doing), (Fix::Again, None));
    let said = world.scene().bubble.unwrap();
    assert!(said.contains("It ran out of memory."), "{said}");
    world.wish(Wish::Ask("open Notes".into())).await;
    let view = world.until(|view| view.doing.is_some()).await;
    assert_eq!((view.problem, world.brain().sessions()), (None, 2));
    assert!(world.brain().heard().iter().any(asked("open Notes")));
    assert_eq!(world.brains.started().len(), 1, "it knows its models already");
}

// ------------------------------------------------- what the user asks for

#[tokio::test(flavor = "local")]
async fn what_they_ask_for_goes_on_and_is_remembered() {
    let mut world = World::ready().await;
    world.wish(Wish::Ask("  open Notes ".into())).await;
    let heard = world.brain().heard();
    assert!(heard.iter().any(asked("open Notes")), "{heard:?}");
    world.label("Working").await;
    world.task(1, "active", "open Notes").await;
    let view = world.view();
    assert_eq!((view.status(), &*world.scene().pill), (Status::Working, "Working"));
    assert!(view.memory[0].contains("open Notes"), "{:?}", view.memory);
    let heard = world.brain().heard();
    let remembers =
        |event: &ClientEvent| matches!(event, ClientEvent::MemorySet(memory) if memory.text.contains("open Notes"));
    assert!(heard.iter().any(remembers), "{heard:?}");
    world.task(1, "done", "open Notes").await;
    world.label("Listening").await;
    assert_eq!((world.view().status(), &*world.scene().pill), (Status::Ready, "Done"));

    world.start();
    let view = world.until(|view| !view.memory.is_empty()).await;
    assert!(view.memory[0].contains("open Notes"));
    assert!(view.keeps_anything());
    world.wish(Wish::Forget).await;
    let view = world.view();
    assert!(view.memory.is_empty() && !view.keeps_anything());
}

/// It is theirs, and nobody asked them yet.
#[tokio::test(flavor = "local")]
async fn the_tasks_that_an_older_app_kept_are_there_until_they_delete_all() {
    let mut world = World::new();
    let file = tasks_file(&world.places());
    fs::write(&file, "[]").unwrap();
    world.start();
    let view = world.until(|view| view.doing.is_some()).await;
    assert!(view.keeps_anything() && file.exists());
    world.wish(Wish::Forget).await;
    assert!(!world.view().keeps_anything() && !file.exists());
}

#[tokio::test(flavor = "local")]
async fn nothing_is_remembered_when_they_do_not_want_it() {
    let world = World::ready().await;
    world.change(|settings| settings.memory = false).await;
    world.task(1, "active", "open Notes").await;
    assert_eq!(world.view().memory, Vec::<String>::new());
}

#[tokio::test(flavor = "local")]
async fn a_rehearsal_only_shows_what_it_would_do() {
    let world = World::ready().await;
    world.wish(Wish::Rehearse("open Notes".into())).await;
    world.after_sessions(1).await;
    let heard = world.brain().heard();
    let ClientEvent::SessionCreate(greeting) = &heard[0] else {
        panic!("{heard:?}")
    };
    assert_eq!(greeting.mode, Mode::DryRun);
    let again = |event: &ClientEvent| matches!(event, ClientEvent::InputTextAppend(said) if said.replay == Some(true));
    assert!(heard.iter().any(again), "{heard:?}");
    world.task(1, "active", "open Notes").await;
    world.say("say", json!({"text": "Two steps."})).await;
    let view = world.view();
    assert_eq!(view.rehearsal, Some(Rehearsal::Runs));
    assert!(view.memory.is_empty(), "nobody asked to have it done");
    world.task(1, "done", "open Notes").await;
    world.until(|view| view.rehearsal == Some(Rehearsal::Done)).await;
    world.after_sessions(2).await;
    let heard = world.brain().heard();
    assert!(matches!(&heard[0], ClientEvent::SessionCreate(greeting) if greeting.mode == Mode::Drive));
}

#[tokio::test(flavor = "local")]
async fn a_rehearsal_makes_room_for_what_they_really_want() {
    let world = World::hearing().await;
    world.wish(Wish::Rehearse("open Notes".into())).await;
    world.after_sessions(1).await;
    assert_eq!(
        (world.view().talk, world.sound.is_open()),
        (Talk::LiveStarts, false),
        "nobody disturbs it"
    );
    world.wish(Wish::Ask("open Mail".into())).await;
    world.after_sessions(2).await;
    assert_eq!(world.view().rehearsal, None);
    world.speak(&[1]).await;
    let heard = world.brain().heard();
    assert!(matches!(&heard[0], ClientEvent::SessionCreate(greeting) if greeting.mode == Mode::Drive));
    let goes_live = |event: &ClientEvent| matches!(event, ClientEvent::LiveStart(_));
    assert!(
        heard.iter().any(asked("open Mail")) && heard.iter().any(goes_live),
        "{heard:?}"
    );
}

#[tokio::test(flavor = "local")]
async fn a_rehearsal_needs_their_yes_too() {
    let mut world = World::new();
    world.settings.agreed = None;
    world.start();
    world.until(|view| view.asks).await;
    world.wish(Wish::Rehearse("open Notes".into())).await;
    assert_eq!(world.view().rehearsal, Some(Rehearsal::Runs));
    world.wish(Wish::Agree(false)).await;
    assert_eq!((world.view().rehearsal, world.brain().sessions()), (None, 0));
}

#[tokio::test(flavor = "local")]
async fn a_rehearsal_says_why_it_failed() {
    let stopped = json!({"task_id": 1, "state": "stopped", "title": "x", "notes": ["one", "No such app."]});
    let error = json!({"code": "timeout", "message": "The model did not answer."});
    for (kind, data, why) in [
        ("task.updated", stopped, "No such app."),
        ("error", error, "The model did not answer."),
    ] {
        let world = World::ready().await;
        world.wish(Wish::Rehearse("open Notes".into())).await;
        world.after_sessions(1).await;
        world.say(kind, data).await;
        let view = world.until(|view| view.rehearsal != Some(Rehearsal::Runs)).await;
        assert_eq!(view.rehearsal, Some(Rehearsal::Failed(why.into())));
    }
    let world = World::ready().await;
    world.wish(Wish::Rehearse("open Notes".into())).await;
    world.wish(Wish::Stop).await;
    let failed = Some(Rehearsal::Failed("You stopped it.".into()));
    world.until(|view| view.rehearsal == failed).await;
}

#[tokio::test(flavor = "local")]
async fn a_rehearsal_that_cannot_begin_has_failed() {
    let mut world = World::new();
    world.mac.access.borrow_mut().insert(Permission::Screen, Access::Denied);
    world.start();
    world.until(|view| view.sharing.is_some()).await;
    world.wish(Wish::Rehearse("open Notes".into())).await;
    let view = world.view();
    let Some(Rehearsal::Failed(why)) = view.rehearsal else {
        panic!("{view:?}")
    };
    assert_eq!(why, Lack::Screen.fix());
}

#[tokio::test(flavor = "local")]
async fn it_looks_where_they_are_when_they_ask() {
    let world = World::ready().await;
    let looks_at = |display| Some(Sight::Screen(Some(display)));
    let is_at = |x: f64| world.mac.desk.point(Point::new(x, 100.0));
    is_at(100.0);
    world.wish(Wish::Ask("what is this?".into())).await;
    assert_eq!(world.mac.looks_at(), looks_at(LEFT));
    is_at(500.0);
    world.task(1, "active", "what is this?").await;
    world.wish(Wish::Ask("and this?".into())).await;
    world.wish(Wish::Talk(true)).await;
    assert_eq!(world.mac.looks_at(), looks_at(LEFT), "it works there");
    world.let_go().await;
    world.task(1, "done", "what is this?").await;
    world.wish(Wish::Talk(true)).await;
    assert_eq!(world.mac.looks_at(), looks_at(RIGHT));
    is_at(100.0);
    world.wish(Wish::Ask("and this?".into())).await;
    assert_eq!(world.mac.looks_at(), looks_at(LEFT));
    world.task(2, "active", "and this?").await;
    world.change(|settings| settings.ask_first = true).await;
    world.after_sessions(1).await;
    is_at(500.0);
    world.let_go().await;
    world.wish(Wish::Talk(true)).await;
    assert_eq!(world.mac.looks_at(), looks_at(RIGHT), "that went with its session");
}

#[tokio::test(flavor = "local")]
async fn it_looks_where_they_are_each_time_they_talk_in_live() {
    let world = World::hearing().await;
    let looks_at = |display| Some(Sight::Screen(Some(display)));
    let is_at = |x: f64| world.mac.desk.point(Point::new(x, 100.0));
    for (x, display) in [(100.0, LEFT), (500.0, RIGHT), (100.0, LEFT)] {
        is_at(x);
        world.say("live.activity", talks(true)).await;
        assert_eq!(world.mac.looks_at(), looks_at(display));
        world.say("live.activity", talks(false)).await;
    }
    world.task(1, "active", "what is this?").await;
    is_at(500.0);
    world.say("live.activity", talks(true)).await;
    assert_eq!(world.mac.looks_at(), looks_at(LEFT), "it works there");
}

#[tokio::test(flavor = "local")]
async fn what_went_on_ends_with_its_session() {
    for asks in [false, true] {
        let mut world = World::new();
        world.settings.agreed = Some(["Anthropic".to_owned()].into());
        world.start();
        world.until(|view| view.doing.is_some()).await;
        world.see().await;
        world.label("Working").await;
        world.task(1, "active", "open Notes").await;
        let check = json!({"cmd_id": "c1", "target": {"x": 10, "y": 10}, "frame_seq": 1});
        world.say("computer.safety.started", check).await;
        if asks {
            let question = json!({"confirm_id": "q1", "summary": "Press Send", "countdown_s": 3.0});
            world.say("confirm.request", question).await;
        }
        let hushed = world.sound.hushed.get();
        // There is no other session before they agree.
        world.change(|settings| settings.model = Some(GEMINI.into())).await;
        let view = world.until(|view| view.asks).await;
        let seen = world.scene();
        assert_eq!((seen.asks, seen.goes_to, &*seen.pill), (None, None, ""));
        assert_eq!(view.doing, None);
        assert_eq!(world.sound.hushed.get(), hushed + 1);
    }
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn an_answer_is_shown_and_read_aloud_if_they_want_that() {
    let world = World::ready().await;
    world.say("say", json!({"text": "It is Tuesday."})).await;
    assert_eq!(world.scene().bubble.as_deref(), Some("It is Tuesday."));
    assert!(world.sound.read.borrow().is_empty());
    world.change(|settings| settings.speaks = true).await;
    world.say("say", json!({"text": "It is **Tuesday**."})).await;
    assert_eq!(*world.sound.read.borrow(), ["It is Tuesday."]);
    assert_eq!(world.scene().bubble.as_deref(), Some("It is Tuesday."));
    world.wish(Wish::Ask("open Notes".into())).await;
    assert_eq!(world.scene().bubble, None, "that was about something else");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn what_did_not_work_is_read_aloud_as_an_answer_is() {
    let world = World::ready().await;
    world.change(|settings| settings.speaks = true).await;
    let error = json!({"code": "save", "message": "The disk is full."});
    world.say("error", error).await;
    assert!(world.sound.read.borrow().is_empty(), "nobody asked for that");
    let error = json!({"code": "failed", "message": "It is gone.", "tried": ["Look in Downloads"]});
    world.say("error", error).await;
    assert_eq!(*world.sound.read.borrow(), ["It is gone."]);
}

#[tokio::test(flavor = "local")]
async fn what_did_not_work_is_on_a_card_until_they_ask_for_more() {
    let world = World::ready().await;
    let fails = |tried: Value| {
        let error = json!({"code": "failed", "message": "It is gone.", "tried": tried});
        world.say("error", error)
    };
    fails(json!(["Look in Downloads: no"])).await;
    assert_eq!(world.failure().await, "It is gone.\n- Look in Downloads: no");
    let seen = world.scene();
    assert_eq!((seen.bubble, &*seen.pill), (None, ""), "it is said once");
    world.wish(Wish::Ask("open Notes".into())).await;
    assert_eq!(world.scene().failed, None, "that was about something else");
    fails(json!([])).await;
    assert_eq!(world.failure().await, "It is gone.", "nobody knows what was tried");
    world.mac.touch(Takeover::Escape);
    settle().await;
    assert_eq!(world.scene().failed, None);
}

#[test]
fn an_answer_is_not_said_twice() {
    for speaks in [false, true] {
        let settings = Settings {
            speaks,
            ..Settings::default()
        };
        assert_eq!(choices(&settings).speaks, speaks, "VoiceOver leaves it to the app");
    }
}

// ------------------------------------------------------------- they talk

#[tokio::test(flavor = "local")]
async fn they_talk_for_as_long_as_they_hold_the_keys() {
    let world = World::ready().await;
    world.change(|settings| settings.microphone = Some("desk".into())).await;
    world.say("say", json!({"text": "It is Tuesday."})).await;
    world.wish(Wish::Talk(true)).await;
    assert_eq!(*world.sound.opened.borrow(), [Some("desk".into())]);
    assert_eq!(
        (world.sound.hushed.get(), world.scene().bubble),
        (1, None),
        "not another word meanwhile"
    );
    assert_eq!((world.view().talk, &*world.scene().pill), (Talk::Held, "Listening"));
    world.sound.speak(&[1, 2]);
    settle().await;
    assert_eq!((world.brain().voice(), world.scene().voice), (vec![1, 2], 0.5));
    world.sound.speak(&[3]);
    world.let_go().await;
    assert_eq!(world.brain().voice(), [3], "it was on its way");
    let heard = world.brain().heard();
    assert!(matches!(heard[..], [ClientEvent::InputAudioEnd(_)]), "{heard:?}");
    assert!(!world.sound.is_open());
    let seen = world.scene();
    assert_eq!((world.view().talk, &*seen.pill, seen.voice), (Talk::Off, "", 0.0));
}

#[tokio::test(flavor = "local")]
async fn they_can_talk_again_before_it_has_heard_the_last_of_it() {
    let world = World::ready().await;
    world.wish(Wish::Talk(true)).await;
    world.sound.speak(&[1]);
    sleep(Duration::from_millis(300)).await;
    for on in [false, true] {
        world.running().wishes.send(Wish::Talk(on)).unwrap();
    }
    settle().await;
    let heard = world.brain().heard();
    assert!(matches!(heard[..], [ClientEvent::InputAudioEnd(_)]), "{heard:?}");
    world.sound.speak(&[2]);
    settle().await;
    assert_eq!((world.brain().voice(), world.view().talk), (vec![1, 2], Talk::Held));
    world.let_go().await;
    assert!(matches!(world.brain().heard()[..], [ClientEvent::InputAudioEnd(_)]));
}

#[tokio::test(flavor = "local")]
async fn they_can_talk_as_soon_as_it_has_started() {
    let mut world = World::new();
    world.start();
    // They were faster than the brain.
    world.wish(Wish::Talk(true)).await;
    assert_eq!(world.scene().pill, "Still starting");
    world.until(|view| view.talk == Talk::Held).await;
    assert!(world.sound.is_open());
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn macos_understands_them_when_the_brain_cannot() {
    let world = World::ready().await;
    let error = json!({"code": "audio", "message": "Speech service timed out.", "speech_fallback": true});
    world.wish(Wish::Talk(true)).await;
    world.sound.speak(&[1, 2]);
    world.let_go().await;
    world.sound.words.replace(Some(" open Notes ".into()));
    world.say("error", error.clone()).await;
    let heard = world.brain().heard();
    let spoken = |event: &ClientEvent| matches!(event, ClientEvent::InputTextAppend(said) if said.spoken == Some(true));
    assert!(
        heard.iter().any(spoken) && heard.iter().any(asked("open Notes")),
        "{heard:?}"
    );
    assert_eq!(world.scene().bubble.as_deref(), Some("open Notes"));

    world.sound.is_slow.set(true);
    world.wish(Wish::Talk(true)).await;
    world.sound.speak(&[1, 2]);
    world.let_go().await;
    world.say("error", error.clone()).await;
    world.wish(Wish::Stop).await;
    sleep(Duration::from_millis(20)).await;
    let heard = world.brain().heard();
    assert!(!heard.iter().any(spoken), "they stopped it: {heard:?}");
    world.sound.is_slow.set(false);

    world.say("error", error.clone()).await;
    assert_eq!(
        world.scene().pill,
        "Speech service timed out.",
        "they said nothing since then"
    );
    world.sound.words.replace(None);
    world.wish(Wish::Talk(true)).await;
    world.sound.speak(&[1, 2]);
    world.let_go().await;
    world.say("say", json!({"text": ""})).await;
    world.say("error", error).await;
    assert_eq!(world.scene().pill, "Speech service timed out.");
}

#[tokio::test(flavor = "local")]
async fn what_they_said_before_a_stop_is_for_no_request() {
    let world = World::ready().await;
    world.sound.words.replace(Some("open Notes".into()));
    for lets_go in [false, true] {
        world.wish(Wish::Talk(true)).await;
        world.sound.speak(&[1, 2]);
        settle().await;
        if lets_go {
            world.let_go().await;
        }
        world.brain().heard();
        world.touch(Touch::Stop).await;
        assert_eq!((world.view().talk, world.sound.is_open()), (Talk::Off, false));
        world.let_go().await;
        // The brain had begun with it.
        let error = json!({"code": "audio", "message": "It timed out.", "speech_fallback": true});
        world.say("error", error).await;
        let heard = world.brain().heard();
        assert!(matches!(heard[..], [ClientEvent::InputNack(_)]), "{heard:?}");
    }
}

#[tokio::test(flavor = "local")]
async fn without_the_microphone_nobody_listens() {
    let world = World::ready().await;
    world
        .mac
        .access
        .borrow_mut()
        .insert(Permission::Microphone, Access::Denied);
    world.wish(Wish::Talk(true)).await;
    let view = world.view();
    assert_eq!((view.talk, world.sound.is_open()), (Talk::Off, false));
    assert_eq!(view.problem.unwrap().fix, Fix::Allow(Lack::Microphone));
    assert!(world.scene().pill.starts_with("Turn on Microphone"));
    world
        .mac
        .access
        .borrow_mut()
        .insert(Permission::Microphone, Access::NotAsked);
    world.wish(Wish::SeePermissions).await;
    assert!(world.view().problem.is_some(), "it is still not allowed");
    world.wish(Wish::Talk(true)).await;
    assert!(world.sound.is_open(), "macOS asks them");
    world.let_go().await;
    world
        .mac
        .access
        .borrow_mut()
        .insert(Permission::Microphone, Access::Denied);
    world.wish(Wish::Talk(true)).await;
    assert!(world.view().problem.is_some());
    world.mac.access.borrow_mut().remove(&Permission::Microphone);
    world.wish(Wish::SeePermissions).await;
    assert_eq!(world.view().problem, None);
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn they_hear_of_a_microphone_that_gives_no_sound() {
    let world = World::ready().await;
    world.wish(Wish::Talk(true)).await;
    sleep(Duration::from_secs(3)).await;
    assert_eq!(world.scene().pill, "No microphone audio");
    world.sound.speak(&[1]);
    settle().await;
    assert_eq!(world.scene().pill, "Listening");
    world.brain().heard();
    world.sound.tell(Heard::Lost("it was unplugged".into()));
    settle().await;
    assert_eq!((world.view().talk, world.sound.is_open()), (Talk::Off, false));
    let seen = world.scene();
    assert_eq!(seen.pill, "Microphone stopped");
    assert_eq!(
        seen.bubble.as_deref(),
        Some("The microphone stopped: it was unplugged.")
    );
    assert!(matches!(world.brain().heard()[..], [ClientEvent::InputAudioEnd(_)]));

    world.label("Working").await;
    world.wish(Wish::Talk(true)).await;
    sleep(Duration::from_secs(3)).await;
    assert_eq!(world.scene().pill, "Listening", "they wait for something else now");
    sleep(Duration::from_secs(10)).await;
    assert_eq!(
        (world.view().talk, &*world.scene().pill),
        (Talk::Off, "Microphone stopped")
    );
    assert!(world.brain().heard().is_empty(), "they said nothing");
}

// ------------------------------------------------------------------ Live

/// The brain says that Live is on.
async fn lives(world: &World) {
    let on = json!({"on": true, "provider": CLAUDE, "fps": 1.0});
    world.say("live.state", on).await;
}

/// How many times the brain heard that Live begins, since it was asked last.
fn begins(world: &World) -> usize {
    let heard = world.brain().heard();
    heard
        .iter()
        .filter(|event| matches!(event, ClientEvent::LiveStart(_)))
        .count()
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn live_goes_on_from_the_start_until_they_turn_it_off() {
    let mut world = World::live();
    world.settings.speaks = true;
    world.start();
    world.until(|view| view.doing.is_some()).await;
    settle().await;
    assert_eq!((world.view().talk, world.sound.is_open()), (Talk::LiveStarts, true));
    assert_eq!(begins(&world), 0, "nobody knows yet whether the microphone works");
    world.speak(&[1, 2]).await;
    let heard = world.brain().heard();
    assert!(
        matches!(&heard[..], [ClientEvent::LiveStart(live)] if live.speak == Some(true)),
        "{heard:?}"
    );
    world.speak(&[3]).await;
    assert_eq!((world.brain().voice(), begins(&world)), (vec![1, 2, 3], 0));
    lives(&world).await;
    let live = Talk::Live {
        with: "claude-opus-5-6".into(),
        fps: Some(1.0),
    };
    assert_eq!((world.view().talk, &*world.scene().pill), (live, "Listening"));

    let hushed = world.sound.hushed.get();
    world.wish(Wish::Live(false)).await;
    assert_eq!((world.view().talk, world.sound.is_open()), (Talk::Off, false));
    assert_eq!(world.sound.hushed.get(), hushed + 1);
    assert!(matches!(world.brain().heard()[..], [ClientEvent::LiveStop]));
    lives(&world).await;
    assert_eq!(world.view().talk, Talk::Off);
    assert!(matches!(world.brain().heard()[..], [ClientEvent::LiveStop]), "too late");

    assert!(!Settings::load(&settings_file(&world.places())).live);
    sleep(Duration::from_secs(600)).await;
    assert!(!world.sound.is_open(), "it stays as they left it");
    world.wish(Wish::Live(true)).await;
    assert!(world.sound.is_open() && Settings::load(&settings_file(&world.places())).live);
}

#[tokio::test(flavor = "local")]
async fn what_is_said_in_live_is_shown_and_not_read_aloud() {
    let world = World::hearing().await;
    world.change(|settings| settings.speaks = true).await;
    world.speak(&[1]).await;
    lives(&world).await;
    let live = world.view().talk;
    world.wish(Wish::Talk(true)).await;
    assert_eq!(world.view().talk, live, "it hears them anyway");
    let words = |role: &str, text: &str| json!({"role": role, "text": text});
    world.say("live.transcript", words("user", "Open Notes")).await;
    assert_eq!(world.scene().bubble.as_deref(), Some("Open Notes"));
    world.say("live.transcript", words("agent", "Done.")).await;
    assert_eq!(world.scene().bubble.as_deref(), Some("Done."));
    world.say("say", json!({"text": "It is Tuesday."})).await;
    assert!(world.sound.read.borrow().is_empty(), "the model has a voice of its own");
}

#[tokio::test(flavor = "local")]
async fn they_can_see_what_today_has_used() {
    let world = World::ready().await;
    assert_eq!(world.view().tokens, None, "an older brain never says it");
    let used = json!({"input": 5000, "cached": 4000, "output": 60});
    world.say("tokens.today", used).await;
    let (used, at) = world.view().tokens.unwrap();
    assert_eq!((used.input, used.cached, used.output), (5000, 4000, 60));
    assert_eq!(used.microdollars, 0, "an older brain counts no money");
    let used = json!({"input": 5000, "cached": 4000, "output": 60, "microdollars": 3000, "unpriced": 7});
    world.say("tokens.today", used).await;
    let used = world.view().tokens.unwrap().0;
    assert_eq!((used.microdollars, used.unpriced), (3000, 7));
    let age = SystemTime::now().duration_since(UNIX_EPOCH + Duration::from_secs_f64(at));
    assert!(age.unwrap() < Duration::from_secs(60));
}

#[tokio::test(flavor = "local")]
async fn they_see_how_far_it_is_with_what_they_asked_for() {
    let world = World::ready().await;
    world.label("Working").await;
    let steps = ["Find the invoice", "Write it to Ana"];
    for done in [0, 1] {
        world.say("plan.updated", json!({"steps": steps, "done": done})).await;
        assert_eq!(world.scene().plan, Some((steps.map(String::from).to_vec(), done)));
    }
}

#[tokio::test(flavor = "local")]
async fn they_see_what_waits_until_it_is_through_with_the_rest() {
    let world = World::ready().await;
    world.label("Working").await;
    let steps = ["Write it to Ana", "Book the court"];
    for done in [0, 1, 2] {
        let plan = json!({"steps": steps, "done": done, "added": [1]});
        world.say("plan.updated", plan).await;
        assert_eq!(world.scene().plan, Some((vec![steps[1].into()], done / 2)));
    }
}

/// What Live waits for, and how it comes.
struct Missing {
    /// As they find it.
    without: fn(&World),
    /// What the app says about it.
    says: fn(&View) -> bool,
    comes: fn(&World),
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn live_begins_by_itself_once_nothing_is_missing() {
    let cases = [
        Missing {
            without: |world| world.lack(Permission::Microphone, Access::NotAsked),
            says: |view| view.problem.as_ref().unwrap().fix == Fix::Allow(Lack::Microphone),
            comes: |world| world.mac.access.borrow_mut().clear(),
        },
        Missing {
            without: |world| world.lack(Permission::Screen, Access::Denied),
            says: |view| view.problem.as_ref().unwrap().fix == Fix::Allow(Lack::Screen),
            comes: |world| world.mac.access.borrow_mut().clear(),
        },
        Missing {
            without: |world| {
                let signed_out = provider("claude-code", Some("Sign in to Claude Code."));
                world.brains.providers.replace(vec![signed_out]);
            },
            says: |view| view.problem.as_ref().unwrap().notice.full == "Sign in to Claude Code.",
            comes: |world| {
                world.brains.providers.replace(vec![provider("claude-code", None)]);
            },
        },
        Missing {
            without: |world| world.mac.deaf.set(true),
            says: |view| view.problem.as_ref().unwrap().fix == Fix::Again,
            comes: |world| world.mac.deaf.set(false),
        },
        Missing {
            without: |world| world.brains.break_with(Some("Claude Code is not installed.")),
            says: |view| view.problem.as_ref().unwrap().notice.full == "Claude Code is not installed.",
            comes: |world| world.brains.break_with(None),
        },
    ];
    for case in cases {
        let mut world = World::live();
        (case.without)(&world);
        world.start();
        sleep(Duration::from_secs(60)).await;
        let view = world.view();
        assert!((case.says)(&view), "{view:#?}");
        assert_eq!((view.talk, view.live_waits), (Talk::LiveStarts, None), "that says it");
        let seen = world.scene();
        assert_eq!((seen.bubble, &*seen.pill), (None, ""), "nobody is disturbed");
        assert!(world.sound.opened.borrow().is_empty() && world.mac.allowed.borrow().is_empty());
        (case.comes)(&world);
        let comes = async {
            while !world.sound.is_open() {
                sleep(Duration::from_millis(100)).await;
            }
        };
        timeout(Duration::from_secs(61), comes).await.expect("by itself");
        assert_eq!(world.view().problem, None);
        world.speak(&[1]).await;
        assert_eq!(begins(&world), 1);
    }
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn nobody_hears_them_when_no_model_runs_live() {
    let mut world = World::live();
    world.settings.model = None;
    world.set("provider = 'ollama:qwen3-vl:4b'");
    world.start();
    sleep(Duration::from_secs(60)).await;
    let view = world.view();
    assert_eq!(
        (view.problem, view.live_waits.unwrap().short),
        (None, "No model runs Live".into())
    );
    assert!(world.sound.opened.borrow().is_empty());
    world.wish(Wish::Talk(true)).await;
    assert_eq!(world.view().talk, Talk::Held, "the keys work all the same");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn the_microphone_stays_closed_before_they_agree() {
    let mut world = World::live();
    world.settings.agreed = None;
    world.start();
    sleep(Duration::from_secs(60)).await;
    let view = world.view();
    assert!(view.asks && !world.sound.is_open() && view.live_waits.is_none());
    assert_eq!(world.brain().sessions(), 0);
    world.tap().await;
    world.wish(Wish::Agree(false)).await;
    assert!(world.view().settings.live, "that was about more than Live");
    world.wish(Wish::Agree(true)).await;
    settle().await;
    assert!(world.sound.is_open());
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn live_goes_on_when_the_microphone_is_back() {
    let world = World::hearing().await;
    let unplug = async || {
        world.sound.tell(Heard::Lost("it was unplugged".into()));
        settle().await;
    };
    unplug().await;
    let view = world.view();
    assert_eq!((view.talk, world.sound.is_open()), (Talk::LiveStarts, false));
    assert_eq!(view.live_waits.unwrap().short, "Live waits for the microphone");
    let seen = world.scene();
    assert_eq!((seen.bubble, &*seen.pill), (None, ""), "it may be back at once");
    sleep(Duration::from_secs(1)).await;
    settle().await;
    assert!(world.sound.is_open());
    begins(&world);
    world.speak(&[1]).await;
    assert_eq!((begins(&world), world.view().live_waits), (1, None));

    for says in ["Live waits for the microphone", "", ""] {
        unplug().await;
        let seen = world.scene();
        assert_eq!((&*seen.pill, seen.bubble), (says, None), "once is enough");
        sleep(Duration::from_secs(10)).await;
        settle().await;
        assert!(world.sound.is_open());
    }
    // It gives no sound at all.
    sleep(Duration::from_secs(5)).await;
    assert_eq!((&*world.scene().pill, begins(&world)), ("", 0));
    let waits = world.view().live_waits.unwrap();
    assert!(waits.full.contains("it was unplugged"), "{waits:?}");
    world.wish(Wish::Live(true)).await;
    assert_eq!(
        (&*world.scene().pill, world.view().live_waits),
        ("", None),
        "that was before"
    );
}

#[tokio::test(flavor = "local")]
async fn live_comes_back_after_a_brain_that_ended() {
    let world = World::hearing().await;
    world.brain().refuse("It ran out of memory.");
    world.until(|view| view.problem.is_some()).await;
    assert!(world.scene().bubble.unwrap().contains("It ran out of memory."));
    assert!(!world.sound.is_open());
    world.after_sessions(1).await;
    assert_eq!(world.view().problem, None);
    world.speak(&[1]).await;
    assert_eq!(begins(&world), 1);
    world.brain().refuse("And once more.");
    let view = world.until(|view| view.problem.is_some()).await;
    assert!(view.problem.unwrap().notice.full.contains("And once more."));
    let says = world.scene().bubble.unwrap_or_default();
    assert!(!says.contains("And once more."), "they know that already");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn live_says_why_it_stopped_and_tries_again() {
    let mut world = World::live();
    world.start();
    world.until(|view| view.doing.is_some()).await;
    settle().await;
    // Whether they are told of it.
    let refuse = async |why: &str| {
        world.say("live.state", json!({"on": false, "error": why})).await;
        world.scene().bubble.as_deref() == Some(why)
    };
    world.speak(&[1]).await;
    lives(&world).await;
    world.say("live.state", json!({"on": false})).await;
    assert!(matches!(world.view().talk, Talk::Live { .. }), "an echo of before");
    assert!(refuse("The plan has no use left.").await);
    assert_eq!((world.view().talk, world.sound.is_open()), (Talk::LiveStarts, false));
    assert_eq!(world.scene().pill, "Live stopped");
    assert!(world.view().settings.live, "they did not turn it off");

    sleep(Duration::from_secs(1)).await;
    settle().await;
    begins(&world);
    world.speak(&[1]).await;
    assert_eq!(
        (begins(&world), &*world.scene().pill),
        (1, "Live stopped"),
        "they still read"
    );
    assert!(!refuse("Not yet.").await, "they know");
    assert_eq!(world.view().live_waits.unwrap().full, "Not yet.");
    sleep(Duration::from_secs(1)).await;
    settle().await;
    assert!(!world.sound.is_open(), "less and less often");
    sleep(Duration::from_secs(1)).await;
    settle().await;
    world.speak(&[1]).await;
    // Now it fails at something they said.
    lives(&world).await;
    assert!(refuse("It is used up again.").await);
    world.wish(Wish::Live(true)).await;
    assert!(world.sound.is_open(), "they want it now");
    world.speak(&[1]).await;
    assert!(refuse("Not today.").await, "and want to know why not");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn whoever_was_signed_out_meanwhile_hears_what_to_do() {
    let world = World::hearing().await;
    let claude = |problem| world.brains.providers.replace(vec![provider("claude-code", problem)]);
    claude(Some("Sign in to Claude Code."));
    world
        .say("live.state", json!({"on": false, "error": "Claude Code answered 401."}))
        .await;
    let view = world.view();
    assert_eq!(view.problem.unwrap().notice.full, "Sign in to Claude Code.");
    let opened = world.sound.opened.borrow().len();
    sleep(Duration::from_secs(60)).await;
    assert_eq!(world.sound.opened.borrow().len(), opened);
    claude(None);
    sleep(Duration::from_secs(11)).await;
    assert_eq!(
        (world.view().problem, world.sound.opened.borrow().len()),
        (None, opened + 1)
    );
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn whoever_answers_in_live_has_to_be_ready_too() {
    let mut world = World::live();
    world.set("live_provider = 'openai:gpt-realtime'\ndecider = 'local'");
    world.give_key("OPENAI_API_KEY");
    world.settings.speech = Some("off".into());
    let openai = provider("openai", Some("OpenAI does not answer."));
    world
        .brains
        .providers
        .replace(vec![provider("claude-code", None), openai]);
    world.start();
    sleep(Duration::from_secs(60)).await;
    let view = world.view();
    assert_eq!(view.problem.unwrap().notice.full, "OpenAI does not answer.");
    assert!(view.doing.is_some() && !world.sound.is_open());
    world.wish(Wish::Live(false)).await;
    assert_eq!(world.view().problem, None, "nobody needs it");
}

#[tokio::test(flavor = "local")]
async fn live_begins_after_the_last_of_what_they_said_with_the_keys() {
    let world = World::ready().await;
    world.wish(Wish::Talk(true)).await;
    world.wish(Wish::Live(true)).await;
    assert_eq!(world.view().talk, Talk::Held);
    world.speak(&[1]).await;
    world.brain().heard();
    world.sound.speak(&[2]);
    world.let_go().await;
    let heard = world.brain().heard();
    assert!(matches!(heard[..], [ClientEvent::InputAudioEnd(_)]), "{heard:?}");
    assert_eq!((world.brain().voice(), world.sound.is_open()), (vec![1, 2], true));
    world.speak(&[3]).await;
    assert_eq!(begins(&world), 1);
}

#[tokio::test(flavor = "local")]
async fn who_turns_live_on_hears_what_is_missing() {
    let world = World::ready().await;
    world.lack(Permission::Microphone, Access::NotAsked);
    world.wish(Wish::Live(true)).await;
    assert_eq!(*world.mac.allowed.borrow(), [Permission::Microphone], "macOS asks them");
    assert_eq!((&*world.scene().pill, world.sound.is_open()), ("", false));
    world.lack(Permission::Microphone, Access::Denied);
    world.wish(Wish::Live(true)).await;
    assert!(
        world.scene().pill.starts_with("Turn on Microphone"),
        "{:?}",
        world.scene()
    );
    assert_eq!(world.mac.allowed.borrow().len(), 1);

    let mut world = World::new();
    world.brains.speech_models.replace(vec![speech_model(EAR, false)]);
    world.start();
    world.until(|view| view.doing.is_some()).await;
    world.wish(Wish::Live(true)).await;
    assert_eq!(world.scene().pill, "Live waits for its speech model");
}

/// They want to say what to do instead.
#[tokio::test(flavor = "local")]
async fn live_goes_on_when_they_stop_everything() {
    let world = World::hearing().await;
    world.wish(Wish::Stop).await;
    let heard = world.brain().heard();
    assert!(matches!(heard[..], [ClientEvent::InputNack(_)]), "{heard:?}");
    assert!(matches!(world.view().talk, Talk::Live { .. }) && world.sound.is_open());
    world.speak(&[2]).await;
    assert_eq!((world.brain().voice(), begins(&world)), (vec![2], 0));
    assert_eq!(world.sound.opened.borrow().len(), 1, "it was open all the time");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn a_tap_of_the_talk_keys_turns_live_off_and_on() {
    let world = World::hearing().await;
    let keys = TalkKey::Keys("option+cmd+k".parse().unwrap());
    world.wish(Wish::TalkKeys(Ok(keys.clone()))).await;
    world.tap().await;
    assert_eq!((world.view().talk, world.sound.is_open()), (Talk::Off, false));
    assert_eq!(world.scene().bubble.as_deref(), Some("Muted. Press ⌥⌘K to unmute."));
    assert_eq!(world.scene().keys, Some(keys.keys()), "one sees them");
    assert!(matches!(world.brain().heard()[..], [ClientEvent::LiveStop]));
    sleep(Duration::from_secs(600)).await;
    let saved = || Settings::load(&settings_file(&world.places())).live;
    assert_eq!((world.sound.is_open(), saved()), (false, false), "it stays like that");

    world.tap().await;
    assert_eq!((world.view().talk, saved()), (Talk::LiveStarts, true));
    assert_eq!(
        world.sound.opened.borrow().len(),
        2,
        "the one that opened with the keys"
    );
    // Some microphones take their time.
    sleep(Duration::from_secs(4)).await;
    assert_eq!(world.scene().bubble, None, "nobody hears them yet");
    world.speak(&[7]).await;
    assert_eq!(world.scene().bubble.as_deref(), Some("Listening"));
    let heard = world.brain().heard();
    assert!(
        matches!(heard[..], [ClientEvent::LiveStop, ClientEvent::LiveStart(_)]),
        "it forgets what it heard of the tap: {heard:?}"
    );

    world
        .say("live.transcript", json!({"role": "user", "text": "open"}))
        .await;
    let why = json!({"on": false, "error": "The plan has no use left."});
    world.say("live.state", why).await;
    sleep(Duration::from_secs(1)).await;
    settle().await;
    world.speak(&[1]).await;
    assert_eq!(begins(&world), 1);
    let says = world.scene().bubble;
    assert_eq!(says.as_deref(), Some("The plan has no use left."), "they know the rest");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn control_twice_mutes_and_unmutes() {
    let twice = async |world: &World, seconds: f64, ends: Twice| {
        world.mac.touch(Takeover::Control(Twice::Down));
        settle().await;
        let talk = world.view().talk;
        sleep(Duration::from_secs_f64(seconds)).await;
        world.mac.touch(Takeover::Control(ends));
        settle().await;
        (talk, world.view().settings.live)
    };
    let world = World::hearing().await;
    assert!(!twice(&world, 0.1, Twice::Up).await.1);
    let says = world.scene();
    assert_eq!(says.bubble.as_deref(), Some("Muted. Press Control twice to unmute."));
    assert_eq!(says.keys, Some(TalkKey::ControlTwice.keys()));
    assert_eq!(
        twice(&world, 2.0, Twice::Up).await,
        (Talk::Held, false),
        "they say one thing and it is muted again"
    );
    assert!(!twice(&world, 0.1, Twice::Lost).await.1, "it was a shortcut");
    assert!(twice(&world, 0.1, Twice::Up).await.1);

    let theirs = "option+cmd+k".parse().unwrap();
    world.change(|settings| settings.talk = Some(theirs)).await;
    assert!(twice(&world, 0.1, Twice::Up).await.1, "they talk with other keys");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn keys_that_are_held_are_no_tap() {
    let world = World::hearing().await;
    world.wish(Wish::Talk(true)).await;
    world.let_go().await;
    assert!(
        world.view().settings.live && world.sound.is_open(),
        "it heard them anyway"
    );
    let world = World::ready().await;
    world.wish(Wish::Talk(true)).await;
    world.let_go().await;
    assert!(!world.view().settings.live && !world.sound.is_open());
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn a_tap_turns_live_off_while_it_waits_too() {
    let mut world = World::live();
    world.brains.speech_models.take();
    world.start();
    world.until(|view| view.doing.is_some()).await;
    world.brain().heard();
    let why = "Another app uses ⌃Space.".to_owned();
    world.wish(Wish::TalkKeys(Err(why))).await;
    world.tap().await;
    assert_eq!((world.view().talk, world.sound.is_open()), (Talk::Off, false));
    assert!(matches!(world.brain().heard()[..], [ClientEvent::LiveStop]));
    assert_eq!(
        world.scene().bubble.as_deref(),
        Some("Muted. The menu of Freefall turns Live on again.")
    );
}

#[tokio::test(flavor = "local")]
async fn they_can_say_that_nobody_is_to_listen() {
    let world = World::hearing().await;
    let muted = json!({"on": false, "muted": true});
    world.say("live.state", muted.clone()).await;
    let view = world.view();
    assert_eq!((view.settings.live, view.talk), (false, Talk::Off));
    assert!(!world.sound.is_open());
    assert_eq!(
        world.scene().bubble.as_deref(),
        Some("Muted. Press Control twice to unmute.")
    );
    world.wish(Wish::Live(true)).await;
    world.say("live.state", muted).await;
    assert!(world.view().settings.live, "that was before");
}

#[tokio::test(flavor = "local")]
async fn esc_twice_stops_what_runs() {
    use Takeover::{Interrupt, StopAll};
    let world = World::hearing().await;
    let hears = || (world.view().settings.live, world.sound.is_open());
    // The first Esc ends it, before the second one comes.
    world.label("Working").await;
    world.escape(Some(Interrupt)).await;
    world.label("Paused").await;
    world.escape(Some(StopAll)).await;
    assert_eq!((hears(), &*world.scene().pill), ((true, true), "Stopped"));
    // It began in between.
    world.label("Listening").await;
    world.escape(None).await;
    world.task(1, "active", "tidy up").await;
    world.escape(Some(StopAll)).await;
    assert_eq!((hears(), &*world.scene().pill), ((true, true), "Stopped"));
}

/// In a terminal it is an everyday gesture. On a call somebody talks.
#[tokio::test(flavor = "local", start_paused = true)]
async fn esc_twice_mutes_only_while_somebody_talks() {
    let talks = async |world: &World, who: &str, active: bool| {
        let activity = json!({"who": who, "active": active});
        world.say("live.activity", activity).await;
    };
    // The microphone hears the room meanwhile.
    let passes = async |world: &World, seconds: u32| {
        for _ in 0..seconds {
            sleep(Duration::from_secs(1)).await;
            world.speak(&[0]).await;
        }
    };
    let twice = async |world: &World| {
        world.brain().heard();
        world.escape(None).await;
        world.escape(Some(Takeover::StopAll)).await;
        let heard = world.brain().heard();
        assert!(
            matches!(heard[0], ClientEvent::InputNack(_)),
            "it stops all the same: {heard:?}"
        );
        let seen = world.scene();
        let hears = world.view().settings.live && world.sound.is_open();
        (hears, seen.pill, seen.bubble.unwrap_or_default())
    };
    let nothing = (true, "Listening".to_owned(), String::new());
    let muted = (false, String::new(), "Muted. Press Esc twice to unmute.".to_owned());

    let world = World::hearing().await;
    assert_eq!(twice(&world).await, nothing, "nobody has said anything");
    talks(&world, "agent", true).await;
    assert_eq!(twice(&world).await, nothing, "that was the agent");
    talks(&world, "user", true).await;
    talks(&world, "user", false).await;
    passes(&world, 11).await;
    assert_eq!(twice(&world).await, nothing, "it has been quiet since then");
    talks(&world, "user", true).await;
    passes(&world, 60).await;
    assert_eq!(twice(&world).await, muted);
    let esc = Cap {
        sign: None,
        name: "esc".into(),
    };
    assert_eq!(world.scene().keys, Some(Keys::Twice(esc)));

    let world = World::hearing().await;
    talks(&world, "user", true).await;
    talks(&world, "user", false).await;
    passes(&world, 9).await;
    assert_eq!(twice(&world).await, muted, "now they listen to the other one");
    world.wish(Wish::Live(true)).await;
    world.speak(&[1]).await;
    lives(&world).await;
    assert!(twice(&world).await.0, "that was before");

    let world = World::ready().await;
    assert_eq!(twice(&world).await, <_>::default(), "there is nothing to mute");
}

#[tokio::test(flavor = "local", start_paused = true)]
async fn esc_twice_unmutes_what_it_muted() {
    let twice = async |world: &World| {
        world.escape(None).await;
        world.escape(Some(Takeover::StopAll)).await;
        world.view().settings.live
    };
    let world = World::hearing().await;
    let activity = json!({"who": "user", "active": true});
    world.say("live.activity", activity.clone()).await;
    assert!(!twice(&world).await);
    sleep(Duration::from_secs(3600)).await;
    assert!(twice(&world).await, "the call is over");
    world.speak(&[1]).await;
    lives(&world).await;
    assert!(!twice(&world).await, "somebody calls again, and nobody has talked yet");
    assert!(twice(&world).await);
    sleep(Duration::from_secs(11)).await;
    assert!(twice(&world).await, "that is for the terminal");

    world.task(1, "active", "tidy up").await;
    world.wish(Wish::Live(false)).await;
    assert!(!twice(&world).await, "it stops the task");
    world.task(1, "done", "tidy up").await;
    assert!(!twice(&world).await, "what they muted in the menu stays muted");
}

#[tokio::test(flavor = "local")]
async fn live_waits_for_their_yes_to_whoever_hears_them() {
    let mut world = World::live();
    world.set("live_provider = 'openai:gpt-realtime'\ndecider = 'local'");
    world.give_key("OPENAI_API_KEY");
    world.settings.speech = Some("groq:whisper-large-v3-turbo".into());
    world.settings.agreed = Some(["Anthropic", "Groq"].map(String::from).into());
    world.start();
    world.until(|view| view.doing.is_some()).await;
    settle().await;
    let view = world.view();
    assert!(view.asks && view.sharing.unwrap().to().contains(&"OpenAI".to_owned()));
    assert!(!world.sound.is_open(), "the rest goes on");
    world.wish(Wish::Ask("open Notes".into())).await;
    assert!(world.brain().heard().iter().any(asked("open Notes")));
    world.wish(Wish::Talk(true)).await;
    assert_eq!((world.view().talk, &*world.scene().pill), (Talk::Held, "Listening"));
    world.let_go().await;

    world.wish(Wish::Agree(false)).await;
    let view = world.view();
    assert_eq!((view.asks, view.talk, view.settings.live), (false, Talk::Off, false));
    world.wish(Wish::Live(true)).await;
    assert_eq!(world.scene().pill, "First see what is sent");
    world.wish(Wish::Agree(true)).await;
    let view = world.view();
    assert_eq!(
        (view.asks, view.talk, world.sound.is_open()),
        (false, Talk::LiveStarts, true)
    );
}

#[tokio::test(flavor = "local")]
async fn live_does_not_send_a_voice_that_should_stay() {
    let mut world = World::live();
    world.set("live_provider = 'openai:gpt-realtime'");
    world.give_key("OPENAI_API_KEY");
    world.start();
    world.until(|view| view.doing.is_some()).await;
    settle().await;
    let view = world.view();
    assert_eq!(
        (view.asks, world.scene().bubble, world.sound.is_open()),
        (false, None, false)
    );
    let why = view.live_waits.unwrap().full;
    assert!(why.contains("openai:gpt-realtime") && why.contains(EAR), "{why}");
}

#[tokio::test(flavor = "local")]
async fn live_goes_on_after_what_they_change() {
    let world = World::hearing().await;
    world.brain().heard();
    world.change(|settings| settings.rate = 0.7).await;
    assert_eq!(*world.sound.opened.borrow(), [None], "it hears them as before");
    world.change(|settings| settings.microphone = Some("desk".into())).await;
    assert_eq!(*world.sound.opened.borrow(), [None, Some("desk".into())]);
    world.speak(&[1]).await;
    assert!(matches!(world.view().talk, Talk::Live { .. }));
    let heard = world.brain().heard();
    assert!(heard.is_empty(), "the conversation goes on: {heard:?}");

    world.change(|settings| settings.speaks = true).await;
    world.speak(&[1]).await;
    let heard = world.brain().heard();
    assert!(
        matches!(&heard[..], [ClientEvent::LiveStop, ClientEvent::LiveStart(live)] if live.speak == Some(true)),
        "{heard:?}"
    );
    lives(&world).await;
    world.change(|settings| settings.only_app = Some("Notes".into())).await;
    world.after_sessions(1).await;
    assert_eq!((world.view().talk, world.sound.is_open()), (Talk::LiveStarts, true));
    world.speak(&[1]).await;
    assert_eq!(begins(&world), 1);
}

#[tokio::test(flavor = "local")]
async fn the_model_speaks_only_to_who_wants_to_hear_it() {
    let world = World::ready().await;
    world.brain().speak(&[1, 2]);
    settle().await;
    assert!(world.sound.played.borrow().is_empty());
    world.change(|settings| settings.speaks = true).await;
    world.brain().speak(&[3, 4]);
    settle().await;
    assert_eq!(*world.sound.played.borrow(), [3, 4]);
    let hushed = world.sound.hushed.get();
    let activity = |interrupted: bool| json!({"who": "agent", "active": false, "interrupted": interrupted});
    world.say("live.activity", activity(false)).await;
    assert_eq!(world.sound.hushed.get(), hushed);
    world.say("live.activity", activity(true)).await;
    assert_eq!(world.sound.hushed.get(), hushed + 1);
}

// --------------------------------------------- what they see on the screen

#[tokio::test(flavor = "local")]
async fn they_say_whether_it_may() {
    let world = World::ready().await;
    let ask = async |id: &str| {
        let question = json!({"confirm_id": id, "summary": "Press Send", "countdown_s": 3.0});
        world.say("confirm.request", question).await;
    };
    let answers = || answers(&world);
    ask("q1").await;
    assert_eq!(world.scene().asks.as_deref(), Some("Press Send"));
    world.touch(Touch::Yes).await;
    assert_eq!((answers(), world.scene().asks), (vec![("q1".into(), true)], None));
    ask("q2").await;
    world.touch(Touch::No).await;
    assert_eq!(answers(), [("q2".into(), false)]);
    ask("q3").await;
    world.label("Working").await;
    assert_eq!((world.scene().asks, answers()), (None, vec![]), "nobody needs it now");
    ask("q4").await;
    pause();
    sleep(Duration::from_secs_f64(3.1)).await;
    assert_eq!((answers(), world.scene().asks), (vec![("q4".into(), false)], None));
}

/// What the user, or their silence, said to each question.
fn answers(world: &World) -> Vec<(String, bool)> {
    let heard = world.brain().heard().into_iter();
    let replies = heard.filter_map(|event| match event {
        ClientEvent::ConfirmReply(reply) => Some((reply.confirm_id, reply.approved)),
        _ => None,
    });
    replies.collect()
}

#[tokio::test(flavor = "local")]
async fn what_is_about_to_happen_happens_unless_they_stop_it() {
    let world = World::ready().await;
    let announce = async |id: &str| {
        let about = json!({"confirm_id": id, "summary": "Press Send", "countdown_s": 60.0, "by_itself": true});
        world.say("confirm.request", about).await;
    };
    let shown = || world.scene().notice;
    let wait = async |seconds: f64| {
        pause();
        sleep(Duration::from_secs_f64(seconds)).await;
        tokio::time::resume();
    };
    announce("q1").await;
    assert_eq!(world.scene().asks, None, "nobody has to say yes");
    assert_eq!(shown(), Some(("Press Send".into(), "Press Esc to stop".into())));
    wait(3.4).await;
    assert_eq!((answers(&world), shown()), (vec![("q1".into(), true)], None));

    announce("q2").await;
    world.mac.touch(Takeover::Escape);
    settle().await;
    assert_eq!((answers(&world), shown()), (vec![("q2".into(), false)], None));

    // The brain says so when their words were a no.
    announce("q3").await;
    world.label("Working").await;
    assert_eq!((answers(&world), shown()), (vec![], None));

    // In their language, and not while they talk.
    world.wish(Wish::Ask("envíaselo a Ana".into())).await;
    announce("q4").await;
    assert_eq!(shown().unwrap().1, "Pulsa Esc para cancelar");
    let talks = |active: bool| json!({"who": "user", "active": active});
    world.say("live.activity", talks(true)).await;
    wait(20.0).await;
    assert_eq!(answers(&world), []);
    world.say("live.activity", talks(false)).await;
    wait(3.4).await;
    assert_eq!(answers(&world), [("q4".into(), true)]);
}

#[tokio::test(flavor = "local")]
async fn they_see_where_it_acts_and_what_it_draws() {
    let world = World::ready().await;
    world.see().await;
    let check = json!({"cmd_id": "c1", "target": {"x": 10, "y": 10}, "frame_seq": 1});
    world.say("computer.safety.started", check).await;
    assert_eq!(world.scene().goes_to, Some(Point::new(21.0, 21.0)));
    let blocked = json!({"cmd_id": "c1", "outcome": "block", "reason": "That deletes it."});
    world.say("computer.safety.finished", blocked).await;
    let seen = world.scene();
    assert_eq!((seen.goes_to, &*seen.pill), (None, "That deletes it."));

    assert!(world.line("box 10 10 50 20 @a").await);
    assert_eq!(world.scene().drawings, 1);
    world.mac.touch(Takeover::Escape);
    settle().await;
    assert_eq!(world.scene().drawings, 0);
    let heard = world.brain().heard();
    let cleared = |event: &ClientEvent| matches!(event, ClientEvent::DrawEvent(news) if news.kind == DrawKind::Cleared);
    assert!(heard.iter().any(cleared), "{heard:?}");
    world.change(|settings| settings.companion = false).await;
    world.label("Working").await;
    assert_eq!(world.scene().pill, "");
}

#[tokio::test(flavor = "local")]
async fn what_they_do_on_the_screen_is_done() {
    let world = World::ready().await;
    world.touch(Touch::Copy("Dear Ana,".into())).await;
    assert_eq!(*world.mac.copied.borrow(), "Dear Ana,");
    world.touch(Touch::Stop).await;
    assert!(matches!(&world.brain().heard()[..], [ClientEvent::InputNack(stop)] if stop.scope == NackScope::Escape));
}

#[tokio::test(flavor = "local")]
async fn they_can_take_over_at_any_time() {
    let world = World::ready().await;
    let hushed = world.sound.hushed.get();
    let stops = || {
        let heard = world.brain().heard().into_iter();
        let scopes = heard.filter_map(|event| match event {
            ClientEvent::InputNack(stop) => Some(stop.scope),
            _ => None,
        });
        scopes.collect::<Vec<_>>()
    };
    world.mac.touch(Takeover::Escape);
    settle().await;
    assert_eq!((world.sound.hushed.get(), stops()), (hushed + 1, vec![]));
    world.see().await;
    world.label("Working").await;
    let check = json!({"cmd_id": "c1", "target": {"x": 10, "y": 10}, "frame_seq": 1});
    world.say("computer.safety.started", check).await;
    assert!(world.scene().goes_to.is_some());
    world.mac.touch(Takeover::Interrupt);
    settle().await;
    assert_eq!(world.scene().goes_to, None);
    assert_eq!(
        (world.sound.hushed.get(), stops()),
        (hushed + 1, vec![NackScope::UserInput])
    );
    world.escape(Some(Takeover::StopAll)).await;
    assert_eq!(stops(), [NackScope::Escape]);
    assert_eq!(
        (world.sound.hushed.get(), &*world.scene().pill),
        (hushed + 3, "Stopped")
    );
}

#[tokio::test(flavor = "local")]
async fn they_know_when_it_cannot_see() {
    let world = World::ready().await;
    world.mac.see(Seen::Held(Hold::PageUnknown));
    settle().await;
    let advice = world.scene().bubble.unwrap();
    assert_eq!(advice, Hold::PageUnknown.advice());
    world
        .mac
        .access
        .borrow_mut()
        .insert(Permission::Accessibility, Access::Denied);
    world.mac.see(Seen::Held(Hold::NoAccess));
    let view = world.until(|view| view.problem.is_some()).await;
    assert_eq!(
        (view.problem.unwrap().fix, view.doing),
        (Fix::Allow(Lack::Accessibility), None)
    );

    let allow_all = async || {
        world.mac.access.borrow_mut().clear();
        world.wish(Wish::SeePermissions).await;
        world.until(|view| view.doing.is_some()).await;
    };
    let lost = |why: &str| Seen::Lost {
        why: why.into(),
        again: false,
    };
    allow_all().await;
    world.mac.access.borrow_mut().insert(Permission::Screen, Access::Denied);
    world.mac.see(lost("the stream has stopped"));
    let view = world.until(|view| view.problem.is_some()).await;
    assert_eq!(view.problem.unwrap().fix, Fix::Allow(Lack::Screen));
    let says = world.scene().bubble;
    assert_ne!(says.as_deref(), Some("the stream has stopped"), "they know what to do");
    allow_all().await;
    world.mac.see(lost("no display"));
    settle().await;
    assert_eq!(world.scene().bubble.as_deref(), Some("no display"));
}

#[tokio::test(flavor = "local")]
async fn why_a_line_was_refused_is_for_them() {
    let world = World::ready().await;
    world
        .say(
            "computer.safety.finished",
            json!({"cmd_id": "c1", "outcome": "block", "reason": "That deletes it."}),
        )
        .await;
    assert_eq!(world.scene().pill, "That deletes it.");
    world
        .say(
            "error",
            json!({"code": "stuck", "message": "The same thing three times over, and nothing changed."}),
        )
        .await;
    let seen = world.scene();
    assert_eq!(seen.pill, "Stuck on the same step, so I stopped");
    assert!(seen.bubble.unwrap().starts_with("The same thing"));
}

// ------------------------------------------------------ what they change

#[tokio::test(flavor = "local")]
async fn what_they_choose_is_saved_and_holds_at_once() {
    let world = World::ready().await;
    world
        .change(|settings| {
            settings.tolerance = Tolerance::Sensitive;
            settings.speed = Speed::Fast;
            settings.text_size = TextSize::Large;
            settings.countdown = 99;
        })
        .await;
    assert_eq!(world.mac.guard().tolerance.get(), Tolerance::Sensitive);
    assert_eq!(world.scene().text_size, TextSize::Large);
    let saved = Settings::load(&settings_file(&world.places()));
    assert_eq!((saved.speed, saved.countdown), (Speed::Fast, 10));
    assert_eq!((&saved, world.brain().sessions()), (&*world.view().settings, 1));
    world.change(|settings| settings.ask_first = true).await;
    world.after_sessions(1).await;
    assert!(matches!(&world.brain().heard()[0], ClientEvent::SessionCreate(new) if new.confirmations == Some(true)));
}

#[tokio::test(flavor = "local")]
async fn what_the_agent_learned_and_what_it_forgot_is_saved() {
    let world = World::ready().await;
    world.change(|settings| settings.words = vec!["Supabase".into()]).await;
    let started = world.brains.started();
    let words = &started[0].words;
    assert_eq!(words.list(), ["Supabase"], "the brain that runs has it");
    words.learn("STAGE", true).unwrap();
    world.say("say", json!({"text": "I know STAGE now."})).await;
    let saved = || Settings::load(&settings_file(&world.places())).words;
    assert_eq!(saved(), ["Supabase", "STAGE"]);
    assert_eq!(world.view().settings.words, saved());
    // One was wrong, and they said so.
    words.learn("Supabase", false).unwrap();
    world.say("say", json!({"text": "It is gone."})).await;
    assert_eq!(saved(), ["STAGE"]);
    world.change(|settings| settings.words.clear()).await;
    assert_eq!((words.list(), world.brains.started().len()), (vec![], 1));
}

#[tokio::test(flavor = "local")]
async fn the_brain_knows_which_apps_there_are() {
    let world = World::ready().await;
    let apps = &world.brains.started()[0].apps;
    assert_eq!(apps.list(), ["Chat", "Editor"]);
    world.mac.installed.borrow_mut().push("Kiosk".into());
    world.change(|settings| settings.ask_first = true).await;
    world.after_sessions(1).await;
    assert_eq!(apps.list(), ["Chat", "Editor", "Kiosk"], "a new session looks again");
}

#[tokio::test(flavor = "local")]
async fn the_brain_knows_what_is_open_when_they_begin_to_talk() {
    let world = World::hearing().await;
    let open = world.brains.started()[0].open.clone();
    let has_window = |name: &str| {
        let window = FakeElement::new("AXWindow").titled(name);
        let app = FakeElement::new("AXApplication").around(std::slice::from_ref(&window));
        let app = app.with("AXWindows", Attribute::Elements(vec![window]));
        world.mac.desk.open_app(500, "Notes", "com.apple.Notes");
        world.mac.desk.describe(500, app);
    };
    let begins = async || {
        for active in [false, true] {
            let activity = json!({"who": "user", "active": active});
            world.say("live.activity", activity).await;
        }
    };
    for name in ["Invoices", "Holidays"] {
        has_window(name);
        begins().await;
        assert_eq!(open.list(), [name], "as it is now");
    }
    world.change(|settings| settings.only_app = Some("Mail".into())).await;
    begins().await;
    assert!(open.list().is_empty(), "only Mail is shared");
}

#[tokio::test(flavor = "local")]
async fn what_cannot_be_saved_is_said() {
    let world = World::ready().await;
    let folder = world.places().folder;
    fs::remove_dir_all(&folder).unwrap();
    fs::write(&folder, "").unwrap();
    world.change(|settings| settings.speaks = true).await;
    assert!(world.view().settings.speaks, "it holds until they quit");
    let says = world.scene().bubble.unwrap();
    assert!(says.starts_with("Freefall could not save your settings"), "{says}");
}

#[tokio::test(flavor = "local")]
async fn what_it_was_told_of_their_apps_can_be_forgotten() {
    let mut world = World::new();
    let data = Config::load(Sources {
        env: world.env.clone(),
        ..Sources::default()
    });
    let notes = Notes::in_folder(&data.unwrap().data_dir);
    notes.add("Mail", "Be brief").unwrap();
    world.start();
    let view = world.until(|view| view.doing.is_some()).await;
    assert_eq!(view.notes["Mail"], ["Be brief"]);
    assert!(view.keeps_anything());
    world.wish(Wish::Forget).await;
    let view = world.view();
    assert!(view.notes.is_empty() && !view.keeps_anything());
    assert!(!notes.path().exists() && world.scene().bubble.is_none());
    // A folder in its place cannot be deleted as a file is.
    fs::create_dir_all(notes.path().join("full")).unwrap();
    world.wish(Wish::Forget).await;
    let says = world.scene().bubble.expect("it says so");
    assert!(says.contains("cannot delete"), "{says}");
}

/// The countdown of the app, for something that goes by itself.
async fn announce(world: &World, id: &str) {
    let about = json!({"confirm_id": id, "summary": "Press Send", "countdown_s": 60.0, "by_itself": true});
    world.say("confirm.request", about).await;
}

#[tokio::test(flavor = "local")]
async fn ultra_fast_nobody_counts_down() {
    let world = World::ready().await;
    world.change(|settings| settings.ultra_fast = true).await;
    announce(&world, "q1").await;
    assert_eq!(
        (answers(&world), world.scene().notice),
        (vec![("q1".into(), true)], None)
    );
    // What waits for a yes still does.
    let question = json!({"confirm_id": "q2", "summary": "Pay $41.20?", "countdown_s": 60.0});
    world.say("confirm.request", question).await;
    assert_eq!(
        (answers(&world), world.scene().asks.as_deref()),
        (vec![], Some("Pay $41.20?"))
    );
}

/// Nobody can see it there and stop it.
#[tokio::test(flavor = "local")]
async fn nothing_goes_by_itself_behind_a_locked_screen() {
    let world = World::ready().await;
    world.change(|settings| settings.ultra_fast = true).await;
    world.mac.locked.set(true);
    announce(&world, "q1").await;
    after(5.0).await;
    assert_eq!(
        (answers(&world), world.scene().asks.as_deref()),
        (vec![], Some("Press Send"))
    );
    after(56.0).await;
    assert_eq!(answers(&world), [("q1".into(), false)]);
}

/// The count of the app is only for what goes by itself.
#[tokio::test(flavor = "local")]
async fn there_is_time_to_think_about_a_question() {
    let world = World::hearing().await;
    let question = json!({"confirm_id": "q1", "summary": "Pay $41.20?", "countdown_s": 60.0});
    world.say("confirm.request", question).await;
    after(59.0).await;
    // They are about to answer.
    world.say("live.activity", talks(true)).await;
    after(20.0).await;
    assert_eq!(answers(&world), []);
    world.say("live.activity", talks(false)).await;
    after(2.0).await;
    assert_eq!(answers(&world), [("q1".into(), false)]);
}

async fn after(seconds: f64) {
    pause();
    sleep(Duration::from_secs_f64(seconds)).await;
    tokio::time::resume();
}

fn talks(active: bool) -> Value {
    json!({"who": "user", "active": active})
}

/// Their words can be a no, so nothing goes before it is known what they were.
#[tokio::test(flavor = "local")]
async fn a_notice_stands_still_until_it_is_known_what_they_said() {
    // They talk already when it comes.
    let world = World::hearing().await;
    world.say("live.activity", talks(true)).await;
    announce(&world, "q1").await;
    after(5.0).await;
    assert_eq!(answers(&world), []);
    world.say("live.activity", talks(false)).await;
    after(3.4).await;
    assert_eq!(answers(&world), [("q1".into(), true)]);

    // With the talk keys it is written down after they go up, which takes a
    // while.
    let world = World::ready().await;
    world.wish(Wish::Talk(true)).await;
    announce(&world, "q2").await;
    after(5.0).await;
    world.speak(&[1]).await;
    world.wish(Wish::Talk(false)).await;
    after(5.0).await;
    assert_eq!(answers(&world), []);
    world.say("live.activity", talks(false)).await;
    after(3.4).await;
    assert_eq!(answers(&world), [("q2".into(), true)]);
}

/// What they said is for nobody any more, or whoever heard it is gone.
#[tokio::test(flavor = "local")]
async fn a_notice_waits_for_no_words_from_before() {
    for stops in [true, false] {
        let world = World::ready().await;
        world.wish(Wish::Talk(true)).await;
        world.speak(&[1]).await;
        world.let_go().await;
        if stops {
            world.wish(Wish::Stop).await;
        } else {
            world.change(|settings| settings.ask_first = true).await;
            world.after_sessions(1).await;
        }
        announce(&world, "q1").await;
        after(3.4).await;
        assert_eq!(answers(&world), [("q1".into(), true)], "{stops}");
    }
}

/// The brain could not understand them, and this Mac may.
#[tokio::test(flavor = "local")]
async fn what_nobody_understands_is_no_yes() {
    let error = json!({"code": "audio", "message": "It timed out.", "speech_fallback": true});
    let other = json!({"code": "audio_busy", "message": "Still transcribing, try again"});
    for (words, errors, waits) in [
        (Some("espera"), &[&error][..], true),
        (None, &[&error], false),
        // The sound is gone with the first one.
        (Some("espera"), &[&other, &error], false),
    ] {
        let world = World::ready().await;
        world.sound.words.replace(words.map(String::from));
        announce(&world, "q1").await;
        world.wish(Wish::Talk(true)).await;
        world.speak(&[1]).await;
        world.let_go().await;
        for error in errors {
            world.say("error", (*error).clone()).await;
        }
        after(5.0).await;
        let no = Some(("q1".into(), false)).filter(|_| !waits);
        assert_eq!(answers(&world).pop(), no, "{words:?}: the brain hears them now");
        assert_eq!(world.scene().notice.is_some(), waits);
    }
    // The microphone went before it gave a sound.
    let world = World::ready().await;
    announce(&world, "q1").await;
    world.wish(Wish::Talk(true)).await;
    world.sound.tell(Heard::Lost("it was unplugged".into()));
    settle().await;
    assert_eq!(answers(&world), [("q1".into(), false)]);
}

/// So that it does not stand still for ever.
#[tokio::test(flavor = "local")]
async fn a_notice_is_over_when_live_ends_while_they_talk() {
    for (talk, goes) in [(true, false), (false, true)] {
        let world = World::hearing().await;
        announce(&world, "q1").await;
        world.say("live.activity", talks(true)).await;
        world.say("live.activity", talks(talk)).await;
        world
            .say("live.state", json!({"on": false, "error": "no network"}))
            .await;
        after(3.4).await;
        assert_eq!(answers(&world), [("q1".into(), goes)]);
        assert_eq!(world.scene().notice, None);
    }
}

/// It is noticed a moment after they begin.
#[tokio::test(flavor = "local")]
async fn they_can_still_say_no_at_the_very_end() {
    let world = World::hearing().await;
    announce(&world, "q1").await;
    after(3.1).await;
    assert_eq!(answers(&world), []);
    world.say("live.activity", talks(true)).await;
    after(5.0).await;
    assert_eq!(answers(&world), []);
}
