//! A drag that its app can follow.

use std::time::{Duration, Instant};

use freefall_system::Desk;

use crate::brake::Ticket;
use crate::plan::To;

/// The longest that a drag waits, in all, for an app that never says anything.
const PATIENCE: Duration = Duration::from_secs(2);

const LOOK: Duration = Duration::from_millis(10);

/// An app that is busy finds all of a drag at once when it has time again, and sees only its end. A tab does not move
/// then, or not as far as it was dragged. A terminal is busy just when one of its tabs is pressed: it draws what is in
/// there. So the next step waits until the app has time, which it shows by answering at all.
pub struct Pace {
    /// `None`: nobody to wait for.
    app: Option<i32>,
    patience: Duration,
}

impl Pace {
    /// `to`: for whom the button went down, as the event said.
    pub fn of(app: To, clicked: impl FnOnce() -> Option<i32>) -> Pace {
        let app = match app {
            To::System => clicked(),
            To::Process(app) => Some(app),
            To::Nowhere => None,
        };
        // This may be the very thread that would answer for ourselves.
        let own = std::process::id() as i32;
        Pace {
            app: app.filter(|app| *app != own),
            patience: PATIENCE,
        }
    }

    /// Until the app has taken what came so far. Whether the drag goes on.
    pub fn wait(&mut self, desk: &dyn Desk, ticket: &Ticket) -> bool {
        let since = Instant::now();
        while let Some(app) = self.app
            && desk.glance(app).text("AXRole").is_none()
        {
            if since.elapsed() >= self.patience {
                self.app = None;
            } else if !ticket.rest(LOOK) {
                return false;
            }
        }
        self.patience = self.patience.saturating_sub(since.elapsed());
        ticket.holds()
    }
}

#[cfg(test)]
mod tests {
    use freefall_system::Unanswered;
    use freefall_system::testing::{FakeDesk, FakeElement};

    use super::*;
    use crate::brake::Brake;

    const APP: i32 = 500;

    fn deaf() -> FakeDesk {
        let desk = FakeDesk::new();
        let app = FakeElement::new("AXApplication").of(APP);
        desk.describe(APP, app.silent_on("AXRole", Unanswered::NoReply));
        desk
    }

    #[test]
    fn waits_for_whoever_the_button_went_down_in() {
        let app = |to| Pace::of(to, || Some(APP)).app;
        assert_eq!(app(To::System), Some(APP));
        assert_eq!(app(To::Process(7)), Some(7));
        assert_eq!(app(To::Nowhere), None);
        assert_eq!(app(To::Process(std::process::id() as i32)), None);
    }

    #[test]
    fn an_app_that_never_answers_is_waited_for_once() {
        let (desk, ticket) = (deaf(), Brake::default().ticket());
        let mut pace = Pace::of(To::Process(APP), || None);
        pace.patience = 3 * LOOK;
        let start = Instant::now();
        assert!(pace.wait(&desk, &ticket));
        assert!(start.elapsed() >= 3 * LOOK && pace.app.is_none());
        assert!(pace.wait(&desk, &ticket), "and the drag goes on without it");
    }

    #[test]
    fn a_stop_ends_the_wait() {
        let (desk, brake) = (deaf(), Brake::default());
        let ticket = brake.ticket();
        brake.pull();
        let mut pace = Pace::of(To::Process(APP), || None);
        assert!(!pace.wait(&desk, &ticket));
        assert_eq!(pace.app, Some(APP));
    }
}
