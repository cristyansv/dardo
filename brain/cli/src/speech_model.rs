//! `freefall speech-model`: the speech models that run on this computer.

use freefall_http::Http;
use freefall_kernel::config::Env;
use freefall_speech::{HOW_TO_GET_ONE, MODELS, SpeechModel, Store, find};

use crate::args::SpeechModel as Action;
use crate::{Failure, runtime, tell};

pub fn run(action: Action, env: Env) -> Result<(), Failure> {
    let store = Store::new(&env);
    match action {
        Action::List if MODELS.is_empty() => tell(HOW_TO_GET_ONE),
        Action::List => {
            for model in MODELS {
                tell(line(model, store.has(model)));
            }
        }
        Action::Install(spec) => {
            let best = || MODELS.first().map_or("", |model| model.spec).to_owned();
            install(named(&spec.unwrap_or_else(best))?, &store)?;
        }
        Action::Remove(spec) => {
            let model = named(&spec)?;
            store.remove(model).map_err(|why| Failure::Other(why.to_string()))?;
            tell(format!("{} is gone", model.spec));
        }
    }
    Ok(())
}

fn install(model: &'static SpeechModel, store: &Store) -> Result<(), Failure> {
    let mut told = 0;
    let http = Http::new();
    let install = store.install(model, &http, |share| {
        let tenths = (share * 10.0) as u32;
        if tenths > told {
            told = tenths;
            tell(format!("{tenths}0 % of {}", size(model)));
        }
    });
    // Somebody who ends it wants no part of a model to stay.
    if let Some(installed) = runtime::run(install)? {
        installed.map_err(|why| Failure::Other(why.to_string()))?;
        tell(format!("{} is here", model.spec));
    }
    Ok(())
}

fn named(spec: &str) -> Result<&'static SpeechModel, Failure> {
    find(spec).map_err(|e| Failure::Usage(e.to_string()))
}

fn line(model: &SpeechModel, is_here: bool) -> String {
    let state = if is_here { "here" } else { "not here" };
    format!("{:<26}{:>7}  {state:<10}{}", model.spec, size(model), model.about)
}

fn size(model: &SpeechModel) -> String {
    format!("{} MB", model.bytes() / 1_000_000)
}
