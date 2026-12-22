//! A session that is open, and what goes on for as long as it is.

use std::future::pending;
use std::rc::Rc;
use std::time::Duration;

use freefall_eyes::{Seen, Sight};
use freefall_hands::{Takeover, Tolerance};
use freefall_kernel::Job;
use freefall_kernel::connection::Connection;
use freefall_kernel::job::unless;
use freefall_protocol::Mode;
use freefall_system::Desk;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::sleep;

use crate::ports::{Brain, Guard, Mac};
use crate::session::{Devices, Plan, Session, Told};

/// Before it looks once more at what it could not see.
const AGAIN: Duration = Duration::from_secs(1);

pub struct Open {
    pub plan: Plan,
    pub session: Rc<Session>,
    told: UnboundedReceiver<Told>,
    takeovers: UnboundedReceiver<Takeover>,
    guard: Option<Rc<dyn Guard>>,
    mac: Rc<dyn Mac>,
    sight: Sight,
    seen: UnboundedSender<Seen>,
    eyes: Job<()>,
    brain: Job<Result<(), String>>,
    _work: Job<()>,
}

pub enum News {
    Told(Told),
    /// The user touched the mouse or the keyboard.
    Takeover(Takeover),
}

impl Open {
    /// An error is why nobody would hear the user take over, while the agent
    /// uses their mouse.
    pub fn new(plan: Plan, brain: &dyn Brain, mac: Rc<dyn Mac>, tolerance: Tolerance) -> Result<Open, String> {
        let (guard, takeovers) = match mac.guard() {
            Ok((guard, takeovers)) => (Some(guard), takeovers),
            Err(why) if plan.mode == Mode::Drive => return Err(why),
            Err(_) => (None, unbounded_channel().1),
        };
        let (app, other) = Connection::pair();
        let devices = Devices {
            desk: mac.desk(),
            hands: mac.hands(),
            heed: match guard.clone() {
                Some(guard) => Box::new(move |is_busy| guard.heed(is_busy)),
                None => Box::new(|_| {}),
            },
        };
        let (session, told) = Session::open(plan.clone(), app.told, devices);
        let session = Rc::new(session);
        let (seen, sees) = unbounded_channel();
        let sight = sight(&plan, &*mac.desk());
        let open = Open {
            told,
            takeovers,
            guard,
            eyes: Job::spawn(watch(mac.clone(), sight.clone(), seen.clone())),
            brain: Job::spawn(brain.attend(other)),
            _work: Job::spawn({
                let session = session.clone();
                async move { session.work(app.heard, sees).await }
            }),
            plan,
            session,
            mac,
            sight,
            seen,
        };
        open.tolerate(tolerance);
        Ok(open)
    }

    /// How much of touching the mouse stops the agent.
    pub fn tolerate(&self, tolerance: Tolerance) {
        if let Some(guard) = &self.guard {
            guard.tolerate(tolerance);
        }
    }

    /// The user wants something, and means the display they are at.
    pub fn look(&mut self) {
        let sight = sight(&self.plan, &*self.mac.desk());
        if sight != self.sight || self.eyes.is_finished() {
            self.eyes = Job::spawn(watch(self.mac.clone(), sight.clone(), self.seen.clone()));
            self.sight = sight;
        }
    }

    pub async fn next(&mut self) -> News {
        let takeover = async {
            match self.takeovers.recv().await {
                Some(takeover) => takeover,
                None => pending().await,
            }
        };
        match unless(takeover, self.told.recv()).await {
            Err(takeover) => News::Takeover(takeover),
            Ok(told) => News::Told(told.unwrap_or(Told::Ended)),
        }
    }

    /// It has ended by itself. Why, when the brain says so.
    pub async fn why(self) -> Option<String> {
        self.brain.await.err()
    }

    pub async fn close(self) {
        self.session.close().await;
    }
}

fn sight(plan: &Plan, desk: &dyn Desk) -> Sight {
    match &plan.only_app {
        Some(app) => Sight::App(app.clone()),
        None => Sight::Screen(desk.display_at(desk.pointer()).map(|display| display.id)),
    }
}

/// Looks for as long as it is of any use.
async fn watch(mac: Rc<dyn Mac>, sight: Sight, seen: UnboundedSender<Seen>) {
    loop {
        let (_running, mut sees) = mac.watch(sight.clone());
        let mut again = false;
        while let Some(news) = sees.recv().await {
            again = matches!(news, Seen::Lost { again: true, .. });
            if seen.send(news).is_err() {
                return;
            }
        }
        if !again {
            return;
        }
        sleep(AGAIN).await;
    }
}

#[cfg(test)]
mod tests {
    use freefall_protocol::NackScope;
    use freefall_protocol::brain::ClientEvent;
    use freefall_system::Point;

    use super::*;
    use crate::settings::Settings;
    use crate::testing::{FakeBrain, FakeMac, LEFT, RIGHT, settle, soon};

    fn plan(mode: Mode) -> Plan {
        Plan::of(&Settings {
            mode,
            drive: true,
            ..Settings::default()
        })
    }

    fn open(plan: Plan, mac: &Rc<FakeMac>) -> (Open, Rc<FakeBrain>) {
        let brain = Rc::new(FakeBrain::default());
        (
            Open::new(plan, &*brain, mac.clone(), Tolerance::default()).unwrap(),
            brain,
        )
    }

    fn lost(again: bool) -> Seen {
        Seen::Lost {
            why: "it is asleep".into(),
            again,
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn it_looks_at_the_display_of_the_pointer_when_the_user_wants_something() {
        let mac = Rc::new(FakeMac::new());
        let (mut open, _brain) = open(plan(Mode::Background), &mac);
        settle().await;
        assert_eq!(mac.looks_at(), Some(Sight::Screen(Some(LEFT))));
        mac.desk.point(Point::new(600.0, 10.0));
        settle().await;
        assert_eq!(mac.looks_at(), Some(Sight::Screen(Some(LEFT))), "not before they do");
        open.look();
        settle().await;
        assert_eq!(mac.looks_at(), Some(Sight::Screen(Some(RIGHT))));
        open.look();
        settle().await;
        assert_eq!(mac.looked(), 2, "the same one goes on");
        open.close().await;
        settle().await;
        assert_eq!(mac.looks_at(), None);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn it_looks_again_when_that_can_help() {
        let mac = Rc::new(FakeMac::new());
        let (mut open, _brain) = open(plan(Mode::Background), &mac);
        settle().await;
        mac.see(lost(true));
        sleep(AGAIN - Duration::from_millis(1)).await;
        assert_eq!((mac.looks_at(), mac.looked()), (None, 1));
        sleep(Duration::from_millis(2)).await;
        assert_eq!(mac.looked(), 2);
        mac.see(lost(false));
        sleep(AGAIN * 9).await;
        assert_eq!((mac.looks_at(), mac.looked()), (None, 2));
        open.look();
        settle().await;
        assert_eq!(mac.looked(), 3, "the user may have changed something");
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn nobody_uses_the_mouse_when_nobody_would_hear_the_user() {
        let mac = Rc::new(FakeMac::new());
        mac.deaf.set(true);
        let brain = FakeBrain::default();
        let drive = Open::new(plan(Mode::Drive), &brain, mac.clone(), Tolerance::default());
        assert!(drive.is_err());
        assert!(Open::new(plan(Mode::Background), &brain, mac, Tolerance::default()).is_ok());
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn the_brain_hears_the_session_and_the_app_hears_the_user() {
        let mac = Rc::new(FakeMac::new());
        let (mut open, brain) = open(plan(Mode::Drive), &mac);
        open.session.stop(NackScope::UserInput);
        settle().await;
        let heard = brain.heard();
        assert!(matches!(
            heard[..],
            [ClientEvent::SessionCreate(_), ClientEvent::InputNack(_)]
        ));
        mac.touch(Takeover::Escape);
        assert!(matches!(soon(open.next()).await, News::Takeover(Takeover::Escape)));
        brain.refuse("not today");
        assert!(matches!(soon(open.next()).await, News::Told(Told::Ended)));
        assert_eq!(open.why().await.as_deref(), Some("not today"));
    }
}
