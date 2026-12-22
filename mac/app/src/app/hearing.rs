//! What writes down on this Mac what they say: a speech model, which comes by
//! itself.

use std::time::Duration;

use freefall_kernel::egress::gets_words;
use freefall_kernel::{Config, Job};
use futures_util::StreamExt;
use futures_util::stream::{once, poll_fn};
use tokio::sync::mpsc::unbounded_channel;

use super::{App, Errand, then};
use crate::ports::SpeechModel;
use crate::view::Download;

/// Before one that did not come is fetched again. It goes on where it was.
const PAUSE: Duration = Duration::from_secs(10);

const OFFLINE: &str = "No internet. I go on when it is back.";

impl App {
    /// Once they have agreed, whatever else is missing: nothing takes so long.
    pub(super) fn fetch_speech_model(&mut self) {
        let is_missing = self.missing_speech_model().is_some() && !self.errands.is_under_way(&Errand::Download);
        let failed = self.why_it_did_not_come().is_some();
        if is_missing && !failed {
            self.fetch();
        }
        self.look_while(is_missing && failed, Errand::SpeechModel, PAUSE, App::fetch);
    }

    fn fetch(&mut self) {
        if let Some(model) = self.missing_speech_model() {
            self.download(model.spec.clone());
        }
    }

    /// The one that the settings name, for the talk keys or for Live. If they
    /// name none, Live takes any, and the first is the best.
    fn missing_speech_model(&self) -> Option<&SpeechModel> {
        let thinker = self.thinker.as_ref().filter(|_| self.agreed(false))?;
        let (config, models) = (&thinker.config, &self.view.speech);
        let is_named = |model: &SpeechModel| [&config.stt, &config.local_stt].contains(&&model.spec);
        let named = models.iter().find(|model| is_named(model) && !model.is_here);
        let goes_live = self.view.settings.live;
        named.or_else(|| models.first().filter(|_| goes_live && self.is_deaf_in_live(config)))
    }

    /// Live has nothing that writes down their words, and needs it.
    pub(super) fn is_deaf_in_live(&self, config: &Config) -> bool {
        gets_words(&config.live_provider) && !self.view.speech.iter().any(|model| model.is_here)
    }

    pub(super) fn why_it_did_not_come(&self) -> Option<&String> {
        self.view.download.as_ref()?.share.as_ref().err()
    }

    pub(super) fn download(&mut self, spec: String) {
        let (told, mut shares) = unbounded_channel();
        let tell = move |share| {
            let _ = told.send(share);
        };
        // What it told is heard before its end, which closes the channel.
        let download = Job::spawn(self.ports.brains.download(&spec, Box::new(tell)));
        let at = |spec: String, share| then(move |app| app.view.download = Some(Download { spec, share: Ok(share) }));
        // Why it did not come stays until something comes.
        if self.why_it_did_not_come().is_none() {
            at(spec.clone(), 0.0)(self);
        }
        let shares = poll_fn(move |cx| shares.poll_recv(cx));
        let shares = shares.map({
            let spec = spec.clone();
            move |share| at(spec.clone(), share)
        });
        let end = async move {
            let done = download.await;
            then(move |app| app.downloaded(spec, done))
        };
        self.errands.start(Errand::Download, shares.chain(once(end)));
    }

    /// The brain looks for it each time that it needs one.
    fn downloaded(&mut self, spec: String, done: Result<(), String>) {
        self.errands.cancel(&Errand::Download);
        self.view.speech = self.ports.brains.speech_models();
        let why = done.err().map(|why| match self.ports.mac.is_online() {
            true => format!("The speech model did not come: {why}. I try again by myself."),
            false => OFFLINE.into(),
        });
        self.view.download = why.map(|why| Download { spec, share: Err(why) });
    }
}
