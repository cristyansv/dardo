//! A Mac and brains that a test plays.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use freefall_eyes::{Seen, Sight};
use freefall_hands::testing::{FakePoster, FakeWorkspace};
use freefall_hands::{Hands, Runner, Takeover, Tolerance};
use freefall_kernel::connection::{Connection, Message};
use freefall_protocol::brain::{ClientEvent, Incoming, encode_brain};
use freefall_system::testing::FakeDesk;
use freefall_system::{Desk, Display, OwnWindows, Rect};
use freefall_voice::{Access, Permission};
use futures_util::future::LocalBoxFuture;
use serde_json::Value;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use tokio::task::yield_now;
use tokio::time::timeout;

use crate::ports::{Brain, Guard, Mac, Running};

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

struct Watch {
    sight: Sight,
    /// `None`: it is lost.
    seen: Option<UnboundedSender<Seen>>,
    running: Weak<()>,
}

pub struct FakeMac {
    pub desk: Arc<FakeDesk>,
    pub sent: FakePoster,
    pub workspace: FakeWorkspace,
    hands: Rc<Hands>,
    watches: RefCell<Vec<Watch>>,
    /// It does not hear the user's mouse and keyboard.
    pub deaf: Cell<bool>,
    guard: Rc<FakeGuard>,
    takeovers: RefCell<Option<UnboundedSender<Takeover>>>,
    /// What macOS says of what was not simply allowed.
    pub access: RefCell<HashMap<Permission, Access>>,
    pub allowed: RefCell<Vec<Permission>>,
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
    pub fn new() -> FakeMac {
        let desk = Arc::new(FakeDesk::new());
        let display = |id, x| Display {
            id,
            area: Rect::new(x, 0.0, 400.0, 200.0),
            scale: 2.0,
        };
        desk.have_displays(&[display(LEFT, 0.0), display(RIGHT, 400.0)]);
        let (sent, workspace) = (FakePoster::default(), FakeWorkspace::default());
        let hands = {
            let (desk, sent, workspace) = (desk.clone(), sent.clone(), workspace.clone());
            let make = move || Runner::new(desk, OwnWindows::default(), Box::new(sent), Box::new(workspace));
            Rc::new(Hands::start(make).unwrap())
        };
        FakeMac {
            desk,
            sent,
            workspace,
            hands,
            watches: RefCell::default(),
            deaf: Cell::default(),
            guard: Rc::default(),
            takeovers: RefCell::default(),
            access: RefCell::default(),
            allowed: RefCell::default(),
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
}

/// It says only what the test has it say.
#[derive(Default)]
pub struct FakeBrain(RefCell<Vec<Attended>>);

struct Attended {
    app: Connection,
    refuse: oneshot::Sender<String>,
}

impl Brain for FakeBrain {
    fn attend(&self, app: Connection) -> LocalBoxFuture<'static, Result<(), String>> {
        let (refuse, refused) = oneshot::channel();
        self.0.borrow_mut().push(Attended { app, refuse });
        Box::pin(async move { refused.await.map_or(Ok(()), Err) })
    }
}

impl FakeBrain {
    /// How many sessions it had.
    pub fn sessions(&self) -> usize {
        self.0.borrow().len()
    }

    /// What the app told it since it was asked last, but for the reports,
    /// which come all the time.
    pub fn heard(&self) -> Vec<ClientEvent> {
        let mut attended = self.0.borrow_mut();
        let app = &mut attended.last_mut().unwrap().app;
        let event = |message| match message {
            Message::Text(text) => Some(Incoming::parse(&text).unwrap().event),
            Message::Media(_) => None,
        };
        let all = std::iter::from_fn(|| app.heard.try_recv().ok()).filter_map(event);
        all.filter(|event| !matches!(event, ClientEvent::ClientState(_)))
            .collect()
    }

    pub fn say(&self, kind: &str, data: Value) {
        let text = encode_brain(kind, "evt_1", "s_1", 0.0, &data).unwrap();
        let attended = self.0.borrow();
        attended.last().unwrap().app.told.send(Message::Text(text)).unwrap();
    }

    /// It ends the session.
    pub fn refuse(&self, why: &str) {
        let last = self.0.borrow_mut().pop().unwrap();
        last.refuse.send(why.into()).unwrap();
    }
}
