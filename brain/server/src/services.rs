//! What the sessions get from the program they run in.

use std::future::pending;
use std::rc::Rc;

use freefall_data::Record;
use freefall_kernel::speech::Samples;
use freefall_kernel::{Conversation, Decider, Model, Platform, Recognizer, Tokens};
use freefall_live::{Finder, Live};
use freefall_planner::{AppNotes, Journal};
use futures_util::future::LocalBoxFuture;
use tokio::sync::watch;

/// Whoever judges, if anybody does.
pub type Judge = Result<Option<Rc<dyn Decider>>, String>;

/// Models by the specs of the settings, and what is kept between sessions.
pub trait Services {
    /// The error says what is wrong with the spec.
    fn model(&self, spec: &str) -> Result<Rc<dyn Model>, String>;

    /// One that is kept running and remembers what it was told, after the
    /// instructions in `system`. `None`: this one is asked anew each time.
    fn conversation(&self, spec: &str, system: &str) -> Option<Box<dyn Conversation>>;

    /// Judges a line when no rule does. `None`: only the safety gate's own
    /// check on this computer. The error says what is wrong with the spec.
    fn decider(&self, spec: &str) -> Judge;

    /// Hears push to talk.
    fn speech(&self) -> Rc<dyn Recognizer>;

    /// Begin a live conversation. The error says why nobody answers.
    fn live<'a>(&'a self, spec: &'a str, parts: LiveParts) -> LocalBoxFuture<'a, Result<Box<dyn Call>, String>>;

    /// What earlier tasks learned about an app, when the user lets it be kept.
    fn app_notes(&self, app: &str) -> Option<AppNotes>;

    /// Where a session writes down what its tasks do.
    fn journal(&self, session: &str) -> Rc<dyn Journal>;

    /// What the user asked for and what came of it, if they want that kept.
    fn record(&self) -> Rc<Record>;

    /// What all of them have read and written today.
    fn tokens(&self) -> watch::Receiver<Tokens>;
}

/// What a live conversation works with.
pub struct LiveParts {
    pub finder: Finder,
    /// Of the computer the app is on.
    pub platform: Platform,
    /// The app plays the voice of the model.
    pub speak: bool,
    /// See [`freefall_live::Parts::ultra_fast`].
    pub ultra_fast: bool,
    /// The app of this program asks. Any other one talks only with the models
    /// that the settings allow.
    pub ours: bool,
}

/// A live conversation with some model. It ends when this is dropped.
pub trait Call {
    /// What the microphone hears next, at [`RATE`](freefall_protocol::media::RATE).
    fn hear(&self, samples: Samples);

    /// The user stopped everything: what is under way ends here.
    fn stop(&self);

    /// Whether something is under way in it, or was asked. One that cannot tell
    /// says yes.
    fn is_at_work(&self) -> bool {
        true
    }

    /// The model it is with, when that may not be the one that was asked for.
    fn provider(&self) -> Option<&str> {
        None
    }

    /// Screenshots a second that go to a service.
    fn fps(&self) -> Option<f64> {
        None
    }

    /// Wait until the other side ends it. The answer is why.
    fn ended(&self) -> LocalBoxFuture<'static, String> {
        Box::pin(pending())
    }
}

impl Call for Live {
    fn hear(&self, samples: Samples) {
        Live::hear(self, samples);
    }

    fn stop(&self) {
        Live::stop(self);
    }

    fn is_at_work(&self) -> bool {
        Live::is_at_work(self)
    }
}
