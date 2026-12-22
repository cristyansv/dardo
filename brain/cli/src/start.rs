//! A brain that thinks, listens and talks with what the settings name.

use std::io;
use std::rc::Rc;

use freefall_kernel::{Config, Recognizer, SpeechError, redact};
use freefall_server::{Brain, Services};
use tokio::task::spawn_local;

use crate::adapters::Adapters;
use crate::tell;

/// `owner_token`: from the app that started this program, which is then the
/// only one it serves.
pub fn start(config: Rc<Config>, owner_token: Option<String>) -> io::Result<Brain> {
    redact::remember(redact::secrets_in(&config));
    let adapters = Rc::new(Adapters::new(config.clone()));
    spawn_local(warm(adapters.speech()));
    Brain::new(config, adapters, owner_token)
}

/// The first words the user says do not wait for the model.
async fn warm(speech: Rc<dyn Recognizer>) {
    match speech.warm().await {
        // Whoever turned it off knows.
        Ok(()) | Err(SpeechError::Off) => {}
        Err(why) => tell(format!("note: push to talk will not work yet. {why}")),
    }
}
