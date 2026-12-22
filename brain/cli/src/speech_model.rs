//! `freefall speech-model`: the speech models on this computer. The Mac app
//! reads these lines, so each says one thing in one or two words.

use freefall_http::Http;
use freefall_kernel::config::Env;
use freefall_speech::{MODELS, SpeechModel, Store, find};

use crate::args::SpeechModel as Action;
use crate::{Failure, runtime, tell};

pub fn run(action: Action, env: Env) -> Result<(), Failure> {
    let store = Store::new(&env);
    let done = match action {
        Action::Status => {
            for model in MODELS {
                let state = if store.has(model) { "ready" } else { "missing" };
                tell(format!("{} {state}", model.spec));
            }
            return Ok(());
        }
        Action::Remove(spec) => {
            let model = named(spec)?;
            store.remove(model).map(|()| "missing")
        }
        Action::Install(spec) => {
            let model = named(spec)?;
            let http = Http::new();
            let mut shown = None;
            let install = store.install(model, &http, |share| {
                let percent = (share * 100.0) as u32;
                if shown.replace(percent) != Some(percent) {
                    tell(format!("progress {share:.2}"));
                }
            });
            // Somebody who ends it wants no part of a model to stay.
            let Some(installed) = runtime::run(install)? else {
                return Ok(());
            };
            installed.map(|()| "ready")
        }
    };
    match done {
        Ok(state) => tell(state),
        Err(why) => {
            tell(format!("error {why}"));
            return Err(Failure::Told);
        }
    }
    Ok(())
}

/// The first one when the user named none.
fn named(spec: Option<String>) -> Result<&'static SpeechModel, Failure> {
    let first = || MODELS.first().map_or("", |model| model.spec).to_owned();
    find(&spec.unwrap_or_else(first)).map_err(|e| Failure::Usage(e.to_string()))
}
