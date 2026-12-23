//! From a decider in the settings to its adapter.

use std::rc::Rc;

use freefall_http::Http;
use freefall_kernel::config::{ConfigError, split_spec};
use freefall_kernel::egress::NEMOTRON_DEFAULT_URL;
use freefall_kernel::{Config, Decider, Model};
use freefall_text::text::quoted;

use crate::fake::Fake;
use crate::gemini::{self, Gemini};
use crate::jev::{self, Jev};
use crate::nemotron::{self, Nemotron};
use crate::openai::{self, OpenAi};
use crate::structured::Structured;

const KINDS: [&str; 13] = [
    "decisions",
    "fake",
    "gemini",
    "gemini-decision",
    "heuristic",
    "jev",
    "local",
    "nemotron",
    "none",
    "openai",
    "openai-decisions",
    "structured",
    "typesafe",
];

/// The decider that `spec` names, such as `openai:gpt-6-luna` or
/// `structured:openrouter:x/y`, and nobody for `local`. `model` makes the model
/// of the last kind from what follows. A service without its key is made all the
/// same: each request says which key is missing, and nothing is sent.
pub fn make(
    spec: &str,
    config: &Config,
    http: &Http,
    model: impl FnOnce(&str) -> Result<Rc<dyn Model>, ConfigError>,
) -> Result<Option<Rc<dyn Decider>>, ConfigError> {
    let (kind, rest) = split_spec(spec);
    let service = |vendor| Ok::<_, ConfigError>((config.api_key(vendor), address(config, vendor)?));
    let decider: Rc<dyn Decider> = match kind.as_str() {
        "local" | "heuristic" | "none" => return Ok(None),
        "fake" => Rc::new(Fake::new(&config.env)?),
        "structured" => Rc::new(Structured::new(model(rest)?)),
        "openai" | "openai-decisions" | "decisions" => {
            if !matches!(rest, "" | openai::MODEL) {
                return Err(ConfigError::new(format!("Decisions requires {}", openai::MODEL)));
            }
            let (key, url) = service("openai")?;
            Rc::new(OpenAi::new(http, key, &url))
        }
        "gemini" | "gemini-decision" => {
            let model = or(rest, gemini::MODELS[0]);
            let model = model.strip_prefix("models/").unwrap_or(model);
            if !gemini::MODELS.contains(&model) {
                let known = gemini::MODELS.join(", ");
                return Err(ConfigError::new(format!("gemini-decision needs one of {known}")));
            }
            let (key, url) = service("gemini")?;
            Rc::new(Gemini::new(http, model, key, &url))
        }
        "jev" | "typesafe" => match rest.strip_prefix("openrouter:") {
            Some(model) => {
                let (key, url) = service("openrouter")?;
                Rc::new(Jev::through_openrouter(http, model, key, &url))
            }
            None => {
                let (key, url) = service("typesafe")?;
                Rc::new(Jev::direct(http, or(rest, jev::MODEL), key, &url))
            }
        },
        "nemotron" => {
            let url = address(config, "nemotron")?;
            Rc::new(Nemotron::new(http, or(rest, nemotron::MODEL), &url))
        }
        _ => {
            let known = KINDS.join(", ");
            let why = format!("unknown decider {}; known: {known}", quoted(&kind));
            return Err(ConfigError::new(why));
        }
    };
    Ok(Some(decider))
}

/// Where a service is, by the settings or else by default. The settings hold
/// the usual address of every other vendor themselves.
fn address(config: &Config, vendor: &str) -> Result<String, ConfigError> {
    let given = config.base_url(vendor)?;
    let default = match vendor {
        "typesafe" => jev::URL,
        "nemotron" => NEMOTRON_DEFAULT_URL,
        _ => "",
    };
    Ok(or(&given, default).to_owned())
}

fn or<'a>(given: &'a str, default: &'a str) -> &'a str {
    if given.is_empty() { default } else { given }
}

#[cfg(test)]
mod tests {
    use freefall_http::testing::{Answer, StubServer};
    use freefall_kernel::Observation;
    use freefall_kernel::egress::{Job, is_local};
    use freefall_kernel::testing::ScriptedModel;

    use super::*;
    use crate::testing::{env, judgments, predicate};

    fn made(spec: &str, config: &Config) -> Result<Option<Rc<dyn Decider>>, ConfigError> {
        make(spec, config, &Http::new(), |spec| match spec {
            "fake:scripted" => Ok(ScriptedModel::new([""])),
            _ => Err(ConfigError::new(format!("no model {spec:?}"))),
        })
    }

    #[test]
    fn every_kind_is_made_and_named() {
        for nobody in ["local", " Local ", "heuristic", "none", &Config::default().decider] {
            assert!(made(nobody, &Config::default()).unwrap().is_none(), "{nobody}");
        }
        for (spec, name) in [
            ("fake", "fake"),
            ("openai", "openai:gpt-6-luna"),
            ("openai:gpt-6-luna", "openai:gpt-6-luna"),
            ("openai-decisions", "openai:gpt-6-luna"),
            ("decisions:", "openai:gpt-6-luna"),
            ("gemini", "gemini-decision:gemini-decision-2"),
            ("gemini-decision", "gemini-decision:gemini-decision-2"),
            ("gemini:gemini-decision-2", "gemini-decision:gemini-decision-2"),
            (
                "gemini-decision:models/gemini-decision-1",
                "gemini-decision:gemini-decision-1",
            ),
            ("jev", "typesafe:jev-latest"),
            ("typesafe:jev-1.14", "typesafe:jev-1.14"),
            ("jev:openrouter:typesafe/jev-1.14", "openrouter:typesafe/jev-1.14"),
            ("nemotron", "nemotron:nvidia/NVIDIA-Nemotron-3.5-Decision-8B-NVFP4"),
            ("nemotron:my/copy", "nemotron:my/copy"),
            ("structured:fake:scripted", "structured:fake:scripted"),
        ] {
            let decider = made(spec, &Config::default()).unwrap().expect(spec);
            assert_eq!(decider.name(), name);
        }
        assert!(KINDS.is_sorted());
        for kind in KINDS.into_iter().filter(|kind| *kind != "structured") {
            assert!(made(kind, &Config::default()).is_ok(), "{kind}");
        }
    }

    #[test]
    fn a_decider_nobody_knows_is_an_error_of_the_settings() {
        let known = "decisions, fake, gemini, gemini-decision, heuristic, jev, local, nemotron, none, openai, \
                     openai-decisions, structured, typesafe";
        for (spec, why) in [
            ("nope", format!("unknown decider 'nope'; known: {known}")),
            ("", format!("unknown decider ''; known: {known}")),
            (
                "anthropic:claude",
                format!("unknown decider 'anthropic'; known: {known}"),
            ),
            ("openai:gpt-4o", "Decisions requires gpt-6-luna".into()),
            (
                "gemini:gemini-3.1-flash-lite",
                "gemini-decision needs one of gemini-decision-2, gemini-decision-1".into(),
            ),
            ("structured:nope:x", "no model \"nope:x\"".into()),
        ] {
            assert_eq!(made(spec, &Config::default()).err().expect(spec).to_string(), why);
        }
        let away = Config {
            env: env(&[("FREEFALL_NEMOTRON_BASE_URL", "http://example.com/v1")]),
            ..Config::default()
        };
        assert!(made("nemotron", &away).is_err(), "its address is not this computer's");
    }

    /// Each service gets its own key at its own address, and no other key.
    #[tokio::test]
    async fn the_settings_say_where_a_service_is_and_which_key_it_gets() {
        for (spec, vendor, path, header, key) in [
            (
                "openai",
                "openai",
                "/v1/decisions",
                "authorization",
                Some("Bearer openai-key"),
            ),
            (
                "gemini",
                "gemini",
                "/v1/decisions",
                "x-goog-api-key",
                Some("gemini-key"),
            ),
            (
                "jev",
                "typesafe",
                "/v1/systemone",
                "authorization",
                Some("Bearer typesafe-key"),
            ),
            (
                "jev:openrouter:x",
                "openrouter",
                "/v1/decisions",
                "authorization",
                Some("Bearer openrouter-key"),
            ),
            ("nemotron", "nemotron", "/v1/systemone", "authorization", None),
        ] {
            let server = StubServer::start([Answer::ok("{}")]);
            let config = Config {
                base_urls: [(vendor.to_owned(), server.url("/v1/"))].into(),
                env: env(&[
                    ("OPENAI_API_KEY", "openai-key"),
                    ("GEMINI_API_KEY", "gemini-key"),
                    ("TYPESAFE_API_KEY", "typesafe-key"),
                    ("OPENROUTER_API_KEY", "openrouter-key"),
                ]),
                ..Config::default()
            };
            let decider = made(spec, &config).unwrap().unwrap();
            let about = Observation {
                text: "hi",
                ..Observation::default()
            };
            assert!(judgments(&*decider, &[predicate("done")], about).await.is_err());
            let sent = server.requests().pop().expect(spec);
            assert_eq!((sent.path.as_str(), sent.header(header)), (path, key), "{spec}");
        }
    }

    #[test]
    fn every_service_has_an_address() {
        let config = Config::default();
        for (vendor, url) in [
            ("openai", "https://api.openai.com/v1"),
            ("gemini", "https://generativelanguage.googleapis.com/v1beta"),
            ("typesafe", "https://api.typesafe.ai/v1"),
            ("openrouter", "https://openrouter.ai/api/v1"),
            ("nemotron", "http://127.0.0.1:8000/v1"),
        ] {
            assert_eq!(address(&config, vendor).unwrap(), url);
        }
        // What leaves this computer is not called local.
        for (spec, local) in [
            ("nemotron", true),
            ("local", true),
            ("gemini", false),
            ("openai", false),
            ("jev", false),
            ("jev:openrouter:x", false),
        ] {
            assert_eq!(is_local(Job::Decider, spec, &config), local, "{spec}");
        }
    }
}
