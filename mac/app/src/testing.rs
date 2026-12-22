//! A Mac and brains that a test plays.

use std::cell::{Cell, RefCell, RefMut};
use std::collections::{BTreeMap, HashMap};
use std::future::pending;
use std::pin::pin;
use std::rc::{Rc, Weak};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use freefall_eyes::{Seen, Sight};
use freefall_hands::testing::{FakePoster, FakeWorkspace};
use freefall_hands::{Hands, Runner, Takeover, Tolerance};
use freefall_kernel::Config;
use freefall_kernel::config::Env;
use freefall_kernel::connection::{Connection, Message};
use freefall_kernel::job::unless;
use freefall_protocol::brain::{ClientEvent, Incoming, encode_brain};
use freefall_protocol::media::{self, MediaKind};
use freefall_system::testing::FakeDesk;
use freefall_system::{Desk, Display, OwnWindows, Rect};
use freefall_voice::{Access, Heard, Permission};
use futures_util::future::{LocalBoxFuture, ready};
use serde_json::Value;
use tempfile::TempDir;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use tokio::task::yield_now;
use tokio::time::{sleep, timeout};

use crate::claude::Missing;
use crate::ports::{Brain, Brains, Guard, Mac, Provider, Running, Secrets, Sound, SpeechModel};

/// The display where the pointer is, and the one next to it.
pub const LEFT: u32 = 1;
pub const RIGHT: u32 = 2;

pub async fn soon<T>(what: impl Future<Output = T>) -> T {
    timeout(Duration::from_secs(8), what).await.expect("in time")
}

/// Everything that can go on now does.
pub async fn settle() {
    for _ in 0..100 {
        yield_now().await;
    }
}

/// Whatever goes on meanwhile, nothing comes of it.
pub async fn is_waiting<T>(what: impl Future<Output = T>) -> bool {
    unless(settle(), pin!(what)).await.is_err()
}

/// A user who has nothing yet but these variables.
pub fn home(vars: &[(&str, &str)]) -> (TempDir, Env) {
    let home = tempfile::tempdir().unwrap();
    let place = ("HOME", home.path().to_str().unwrap());
    let vars = [place].into_iter().chain(vars.iter().copied());
    let env = vars.map(|(name, value)| (name.into(), value.into())).collect();
    (home, env)
}

struct Watch {
    sight: Sight,
    /// `None`: it is lost.
    seen: Option<UnboundedSender<Seen>>,
    running: Weak<()>,
}

pub struct FakeMac {
    pub desk: Arc<FakeDesk>,
    pub sent: FakePoster,
    hands: Rc<Hands>,
    watches: RefCell<Vec<Watch>>,
    /// It does not hear the user's mouse and keyboard.
    pub deaf: Cell<bool>,
    guard: Rc<FakeGuard>,
    takeovers: RefCell<Option<UnboundedSender<Takeover>>>,
    /// What macOS says of what was not simply allowed.
    pub access: RefCell<HashMap<Permission, Access>>,
    pub allowed: RefCell<Vec<Permission>>,
    /// Whose settings were opened.
    pub opened: RefCell<Vec<Permission>>,
    pub clicks: Cell<u32>,
    pub copied: RefCell<String>,
}

#[derive(Default)]
pub struct FakeGuard {
    pub busy: Cell<bool>,
    pub tolerance: Cell<Tolerance>,
}

impl Guard for FakeGuard {
    fn heed(&self, busy: bool) {
        self.busy.set(busy);
    }

    fn tolerate(&self, tolerance: Tolerance) {
        self.tolerance.set(tolerance);
    }
}

impl FakeMac {
    pub fn with_two_displays() -> FakeMac {
        let desk = Arc::new(FakeDesk::new());
        let display = |id, x| Display {
            id,
            area: Rect::new(x, 0.0, 400.0, 200.0),
            scale: 2.0,
        };
        desk.have_displays(&[display(LEFT, 0.0), display(RIGHT, 400.0)]);
        let sent = FakePoster::default();
        let hands = {
            let (desk, sent) = (desk.clone(), Box::new(sent.clone()));
            let make = move || Runner::new(desk, OwnWindows::default(), sent, Box::new(FakeWorkspace::default()));
            Rc::new(Hands::start(make).unwrap())
        };
        FakeMac {
            desk,
            sent,
            hands,
            watches: RefCell::default(),
            deaf: Cell::default(),
            guard: Rc::default(),
            takeovers: RefCell::default(),
            access: RefCell::default(),
            allowed: RefCell::default(),
            opened: RefCell::default(),
            clicks: Cell::default(),
            copied: RefCell::default(),
        }
    }

    pub fn guard(&self) -> &FakeGuard {
        &self.guard
    }

    pub fn touch(&self, takeover: Takeover) {
        self.takeovers.borrow().as_ref().unwrap().send(takeover).unwrap();
    }

    /// What it looks at now.
    pub fn looks_at(&self) -> Option<Sight> {
        let watches = self.watches.borrow();
        let last = watches.last().filter(|watch| watch.seen.is_some())?;
        last.running.upgrade().map(|_| last.sight.clone())
    }

    /// How many times it was asked to look.
    pub fn looked(&self) -> usize {
        self.watches.borrow().len()
    }

    pub fn see(&self, news: Seen) {
        let mut watches = self.watches.borrow_mut();
        let seen = &mut watches.last_mut().unwrap().seen;
        let is_lost = matches!(news, Seen::Lost { .. });
        assert!(seen.as_ref().unwrap().send(news).is_ok());
        if is_lost {
            *seen = None;
        }
    }
}

impl Mac for FakeMac {
    fn desk(&self) -> Arc<dyn Desk> {
        self.desk.clone()
    }

    fn hands(&self) -> Rc<Hands> {
        self.hands.clone()
    }

    fn watch(&self, sight: Sight) -> (Running, UnboundedReceiver<Seen>) {
        let (seen, sees) = unbounded_channel();
        let running = Rc::new(());
        self.watches.borrow_mut().push(Watch {
            sight,
            seen: Some(seen),
            running: Rc::downgrade(&running),
        });
        (Box::new(running), sees)
    }

    fn guard(&self) -> Result<(Rc<dyn Guard>, UnboundedReceiver<Takeover>), String> {
        if self.deaf.get() {
            return Err("cannot hear the mouse".into());
        }
        let (told, takeovers) = unbounded_channel();
        self.takeovers.replace(Some(told));
        Ok((self.guard.clone(), takeovers))
    }

    fn access(&self, permission: Permission) -> Access {
        self.access
            .borrow()
            .get(&permission)
            .copied()
            .unwrap_or(Access::Allowed)
    }

    fn allow(&self, permission: Permission) {
        self.allowed.borrow_mut().push(permission);
    }

    fn open_settings(&self, permission: Permission) {
        self.opened.borrow_mut().push(permission);
    }

    fn clicks(&self) -> u32 {
        self.clicks.get()
    }

    fn copy(&self, text: &str) {
        self.copied.replace(text.into());
    }
}

/// It says only what the test has it say.
#[derive(Default)]
pub struct FakeBrain {
    sessions: Cell<usize>,
    now: RefCell<Option<Attended>>,
}

struct Attended {
    app: Connection,
    refuse: oneshot::Sender<String>,
    events: Vec<ClientEvent>,
    voice: Vec<i16>,
}

impl Brain for FakeBrain {
    fn attend(&self, app: Connection) -> LocalBoxFuture<'static, Result<(), String>> {
        let (refuse, refused) = oneshot::channel();
        self.sessions.set(self.sessions() + 1);
        self.now.replace(Some(Attended {
            app,
            refuse,
            events: vec![],
            voice: vec![],
        }));
        Box::pin(async move { refused.await.map_or(Ok(()), Err) })
    }
}

impl FakeBrain {
    /// How many it had until now.
    pub fn sessions(&self) -> usize {
        self.sessions.get()
    }

    /// What the app told it since the last time, but for its reports, which
    /// come all the time.
    pub fn heard(&self) -> Vec<ClientEvent> {
        std::mem::take(&mut self.listen().events)
    }

    /// What the microphone heard since the last time.
    pub fn voice(&self) -> Vec<i16> {
        std::mem::take(&mut self.listen().voice)
    }

    fn listen(&self) -> RefMut<'_, Attended> {
        let mut now = RefMut::map(self.now.borrow_mut(), |now| now.as_mut().expect("a session"));
        while let Ok(message) = now.app.heard.try_recv() {
            match message {
                Message::Text(text) => match Incoming::parse(&text).unwrap().event {
                    ClientEvent::ClientState(_) => {}
                    event => now.events.push(event),
                },
                Message::Media(sound) => {
                    let (.., sound) = media::decode(&sound).unwrap();
                    let samples = sound.as_chunks::<2>().0.iter();
                    now.voice.extend(samples.map(|sample| i16::from_le_bytes(*sample)));
                }
            }
        }
        now
    }

    pub fn say(&self, kind: &str, data: Value) {
        let text = encode_brain(kind, "evt_1", "s_1", 0.0, &data).unwrap();
        self.listen().app.told.send(Message::Text(text)).unwrap();
    }

    /// The model says this with its voice.
    pub fn speak(&self, samples: &[i16]) {
        let sound: Vec<u8> = samples.iter().flat_map(|sample| sample.to_le_bytes()).collect();
        let sound = media::encode(MediaKind::VoiceOut, 0.0, 1, &sound);
        self.listen().app.told.send(Message::Media(sound)).unwrap();
    }

    /// It ends the session.
    pub fn refuse(&self, why: &str) {
        let now = self.now.take().unwrap();
        now.refuse.send(why.into()).unwrap();
    }
}

/// One brain for every choice, which the test plays.
#[derive(Default)]
pub struct FakeBrains {
    pub brain: Rc<FakeBrain>,
    started: RefCell<Vec<Rc<Config>>>,
    broken: RefCell<Option<String>>,
    /// `None`: it is still looking for it.
    first_model: RefCell<Option<String>>,
    searches: Cell<usize>,
    pub providers: RefCell<Vec<Provider>>,
    /// Why keys are not good.
    pub bad_keys: RefCell<Option<String>>,
    pub speech_models: RefCell<Vec<SpeechModel>>,
    pub download: RefCell<Option<FakeDownload>>,
    pub claude: FakeClaude,
}

/// Claude Code comes, and they sign in to it, when the test says so.
#[derive(Default)]
pub struct FakeClaude {
    pub wanted: RefCell<Vec<Missing>>,
    end: RefCell<Option<oneshot::Sender<Result<(), String>>>>,
}

impl FakeClaude {
    fn want(&self, missing: Missing) -> LocalBoxFuture<'static, Result<(), String>> {
        let (end, ended) = oneshot::channel();
        self.wanted.borrow_mut().push(missing);
        self.end.replace(Some(end));
        Box::pin(async move { ended.await.unwrap() })
    }

    /// The last of what was wanted.
    pub fn end(&self, how: Result<(), &str>) {
        let end = self.end.take().expect("somebody wants it");
        end.send(how.map_err(String::from)).unwrap();
    }
}

pub struct FakeDownload {
    tell: Box<dyn Fn(f64)>,
    end: oneshot::Sender<Result<(), String>>,
}

impl FakeDownload {
    pub fn tell(&self, share: f64) {
        (self.tell)(share);
    }

    pub fn end(self, how: Result<(), String>) {
        self.end.send(how).unwrap();
    }

    pub fn is_given_up(&self) -> bool {
        self.end.is_closed()
    }
}

impl FakeBrains {
    /// The model for whoever chose none.
    pub fn finds(&self, model: &str) {
        self.first_model.replace(Some(model.into()));
    }

    pub fn searches(&self) -> usize {
        self.searches.get()
    }

    pub fn break_with(&self, why: Option<&str>) {
        self.broken.replace(why.map(String::from));
    }

    /// The settings of each brain it started.
    pub fn started(&self) -> Vec<Rc<Config>> {
        self.started.borrow().clone()
    }
}

impl Brains for FakeBrains {
    fn start(&self, config: Rc<Config>) -> Result<Rc<dyn Brain>, String> {
        self.started.borrow_mut().push(config);
        match &*self.broken.borrow() {
            Some(why) => Err(why.clone()),
            None => Ok(self.brain.clone()),
        }
    }

    fn first_model(&self, _config: Rc<Config>) -> LocalBoxFuture<'static, String> {
        self.searches.set(self.searches.get() + 1);
        match self.first_model.borrow().clone() {
            Some(model) => Box::pin(ready(model)),
            None => Box::pin(pending()),
        }
    }

    fn providers(&self, _config: Rc<Config>) -> LocalBoxFuture<'static, Vec<Provider>> {
        Box::pin(ready(self.providers.borrow().clone()))
    }

    fn try_key(&self, _name: &str, _key: &str) -> LocalBoxFuture<'static, Result<(), String>> {
        Box::pin(ready(self.bad_keys.borrow().clone().map_or(Ok(()), Err)))
    }

    fn speech_models(&self) -> Vec<SpeechModel> {
        self.speech_models.borrow().clone()
    }

    fn download(&self, _spec: &str, tell: Box<dyn Fn(f64)>) -> LocalBoxFuture<'static, Result<(), String>> {
        let (end, ended) = oneshot::channel();
        self.download.replace(Some(FakeDownload { tell, end }));
        Box::pin(async move { ended.await.unwrap() })
    }

    fn delete(&self, spec: &str) -> Result<(), String> {
        self.speech_models.borrow_mut().retain(|model| model.spec != spec);
        Ok(())
    }

    fn install_claude(&self) -> LocalBoxFuture<'static, Result<(), String>> {
        self.claude.want(Missing::Program)
    }

    fn sign_in_to_claude(&self) -> LocalBoxFuture<'static, Result<(), String>> {
        self.claude.want(Missing::SignIn)
    }
}

/// A microphone that a test speaks into, and ears for what is said.
#[derive(Default)]
pub struct FakeSound {
    microphone: Rc<RefCell<Option<UnboundedSender<Heard>>>>,
    /// Which microphones were opened.
    pub opened: RefCell<Vec<Option<String>>>,
    pub played: RefCell<Vec<i16>>,
    pub read: RefCell<Vec<String>>,
    pub hushed: Cell<usize>,
    /// What this Mac understands by itself.
    pub words: RefCell<Option<String>>,
    /// It takes a moment for that.
    pub is_slow: Cell<bool>,
}

/// Its last sound has come when it closes.
struct FakeMicrophone(Rc<RefCell<Option<UnboundedSender<Heard>>>>);

impl Drop for FakeMicrophone {
    fn drop(&mut self) {
        self.0.take();
    }
}

impl FakeSound {
    pub fn is_open(&self) -> bool {
        self.microphone.borrow().is_some()
    }

    pub fn speak(&self, samples: &[i16]) {
        let samples = samples.into();
        self.tell(Heard::Sound { samples, level: 0.5 });
    }

    pub fn tell(&self, news: Heard) {
        let microphone = self.microphone.borrow();
        microphone.as_ref().expect("it is open").send(news).unwrap();
    }
}

impl Sound for FakeSound {
    fn listen(&self, input: Option<&str>) -> (Running, UnboundedReceiver<Heard>) {
        let (told, heard) = unbounded_channel();
        self.opened.borrow_mut().push(input.map(String::from));
        // One at a time has its own place.
        let place = &self.microphone;
        place.replace(Some(told));
        (Box::new(FakeMicrophone(place.clone())), heard)
    }

    fn play(&self, samples: &[i16]) {
        self.played.borrow_mut().extend(samples);
    }

    fn read(&self, text: &str, _voice: Option<&str>, _rate: f64) {
        self.read.borrow_mut().push(text.into());
    }

    fn hush(&self) {
        self.hushed.set(self.hushed.get() + 1);
    }

    fn transcribe(&self, _samples: Vec<i16>, _language: &str) -> LocalBoxFuture<'static, Result<String, String>> {
        let words = self.words.borrow().clone();
        let is_slow = self.is_slow.get();
        Box::pin(async move {
            if is_slow {
                sleep(Duration::from_millis(10)).await;
            }
            words.ok_or_else(|| "no words".into())
        })
    }
}

#[derive(Default)]
pub struct FakeSecrets {
    saved: Mutex<BTreeMap<String, String>>,
    refused: Mutex<Option<String>>,
    read: Mutex<Vec<String>>,
}

impl FakeSecrets {
    pub fn holding(keys: &[(&str, &str)]) -> FakeSecrets {
        let secrets = FakeSecrets::default();
        for (name, key) in keys {
            secrets.set(name, key).unwrap();
        }
        secrets
    }

    pub fn refuse(&self, why: &str) {
        self.refused.lock().unwrap().replace(why.into());
    }

    /// The names of the ones that somebody asked for.
    pub fn read(&self) -> Vec<String> {
        self.read.lock().unwrap().clone()
    }

    fn unless_refused<T>(&self, done: T) -> Result<T, String> {
        self.refused.lock().unwrap().clone().map_or(Ok(done), Err)
    }
}

impl Secrets for FakeSecrets {
    fn names(&self) -> Vec<String> {
        self.saved.lock().unwrap().keys().cloned().collect()
    }

    fn get(&self, name: &str) -> Result<Option<String>, String> {
        self.read.lock().unwrap().push(name.into());
        self.unless_refused(self.saved.lock().unwrap().get(name).cloned())
    }

    fn set(&self, name: &str, secret: &str) -> Result<(), String> {
        self.unless_refused(())?;
        self.saved.lock().unwrap().insert(name.into(), secret.into());
        Ok(())
    }

    fn remove(&self, name: &str) -> Result<(), String> {
        self.unless_refused(())?;
        self.saved.lock().unwrap().remove(name);
        Ok(())
    }
}
