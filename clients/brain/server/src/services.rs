//! What the sessions get from the program they run in.

use std::rc::Rc;

use freefall_kernel::speech::Samples;
use freefall_kernel::{Decider, Model, Recognizer, SessionClock};
use freefall_live::{Finder, Live};
use freefall_planner::{AppNotes, Journal};
use futures_util::future::LocalBoxFuture;

/// Models by the specs of the settings, and what is kept between sessions.
pub trait Services {
    /// The error says what is wrong with the spec.
    fn model(&self, spec: &str) -> Result<Rc<dyn Model>, String>;

    /// Judges a line when no rule does. `None`: only the safety gate's own
    /// check on this computer.
    fn decider(&self, spec: &str) -> Option<Rc<dyn Decider>>;

    /// Hears push to talk.
    fn speech(&self) -> Rc<dyn Recognizer>;

    /// Begin a live conversation. The error says why nobody answers.
    fn live<'a>(
        &'a self,
        spec: &'a str,
        finder: Finder,
        clock: SessionClock,
    ) -> LocalBoxFuture<'a, Result<Box<dyn Call>, String>>;

    /// What earlier tasks learned about an app, when the user lets it be kept.
    fn app_notes(&self, app: &str) -> Option<AppNotes>;

    /// Where a session writes down what its tasks do.
    fn journal(&self, session: &str) -> Rc<dyn Journal>;
}

/// A live conversation with some model. It ends when this is dropped.
pub trait Call {
    /// What the microphone hears next, at [`freefall_live::RATE`].
    fn hear(&self, samples: Samples);

    /// The user stopped everything: what is under way ends here.
    fn stop(&self);
}

impl Call for Live {
    fn hear(&self, samples: Samples) {
        Live::hear(self, samples);
    }

    fn stop(&self) {
        Live::stop(self);
    }
}
