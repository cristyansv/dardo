//! Why the app, or another program, does not get what it asks for.

use std::fmt;

use freefall_gate::acting::ActingError;
use freefall_kernel::config::split_spec;
use freefall_kernel::{Config, Platform};
pub use freefall_live::BUSY;

use super::terms::Terms;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The model replays a script, and here it could act on a real app.
    Scripted,
    /// The model needs a key that is not set. Where to put it.
    MissingKey(String),
    /// Another agent acts on this computer, or may do.
    Acting(ActingError),
    Bad(String),
}

impl Refusal {
    /// The `code` of an `error` event.
    pub fn code(&self) -> &'static str {
        match self {
            Refusal::Scripted => "dry_run_only",
            Refusal::MissingKey(_) => "missing_key",
            Refusal::Acting(ActingError::AnotherAgent) => "agent_acting",
            Refusal::Acting(ActingError::Unavailable(_)) => "acting_lock",
            Refusal::Bad(_) => "bad_event",
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::Scripted => f.write_str(
                "This model only replays a script, and does so in a dry run. Name a real one as provider in \
                 ~/.config/freefall/config.toml.",
            ),
            Refusal::Acting(error) => error.fmt(f),
            Refusal::MissingKey(text) | Refusal::Bad(text) => f.write_str(text),
        }
    }
}

impl From<String> for Refusal {
    fn from(why: String) -> Refusal {
        Refusal::Bad(why)
    }
}

impl From<&str> for Refusal {
    fn from(why: &str) -> Refusal {
        Refusal::Bad(why.into())
    }
}

impl From<ActingError> for Refusal {
    fn from(error: ActingError) -> Refusal {
        Refusal::Acting(error)
    }
}

/// Models that replay a script instead of looking at the screen.
pub fn is_scripted(spec: &str) -> bool {
    split_spec(spec).0 == "fake"
}

/// `Err`: the model needs a key and there is none. The text starts with whose
/// key it is, because the Mac overlay shows 40 characters.
pub fn check_key(spec: &str, config: &Config, terms: &Terms) -> Result<(), Refusal> {
    let Some(vendor) = config.missing_key(spec) else {
        return Ok(());
    };
    let variable = match config.key_envs.get(&vendor).and_then(|names| names.first()) {
        Some(name) => name.clone(),
        None => format!("{}_API_KEY", vendor.to_uppercase()),
    };
    let where_to = match terms.platform {
        // The Mac app gives its brain nothing of the user's shell, and has no
        // place for a key.
        Platform::Macos if terms.ours => "Name another model in ~/.config/freefall/config.toml.".into(),
        Platform::Windows => format!("Run setx {variable} <your key> in a terminal, then start Freefall again."),
        _ => format!("Run export {variable}=<your key>, then start Freefall from that terminal."),
    };
    Err(Refusal::MissingKey(format!("No key for {}. {where_to}", name(&vendor))))
}

/// A company as the apps write it.
fn name(vendor: &str) -> &str {
    match vendor {
        "openrouter" => "OpenRouter",
        "openai" => "OpenAI",
        "anthropic" => "Anthropic",
        "gemini" => "Gemini",
        "deepseek" => "DeepSeek",
        "vercel" => "Vercel AI Gateway",
        "typesafe" => "Typesafe",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn config(env: &[(&str, &str)]) -> Config {
        Config {
            env: env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            ..Config::default()
        }
    }

    fn terms(platform: &str, ours: bool) -> Terms {
        let asked = json!({"mode": "dry-run", "modes": [], "platform": platform});
        Terms::agree(serde_json::from_value(asked).unwrap(), ours, &Config::default()).unwrap()
    }

    #[test]
    fn says_whose_key_is_missing_and_where_it_goes() {
        let missing = |spec, platform, ours| {
            let refusal = check_key(spec, &config(&[]), &terms(platform, ours)).unwrap_err();
            assert_eq!(refusal.code(), "missing_key");
            refusal.to_string()
        };
        let model = "openrouter:a/b";
        assert_eq!(
            missing(model, "macos", true),
            "No key for OpenRouter. Name another model in ~/.config/freefall/config.toml."
        );
        for (platform, ours, how) in [
            ("macos", false, "Run export OPENROUTER_API_KEY=<your key>"),
            ("linux", true, "Run export OPENROUTER_API_KEY=<your key>"),
            ("windows", true, "Run setx OPENROUTER_API_KEY <your key>"),
        ] {
            let why = missing(model, platform, ours);
            assert!(why.starts_with(&format!("No key for OpenRouter. {how}")), "{why}");
        }
        let unknown = missing("acme:x", "linux", true);
        assert!(
            unknown.starts_with("No key for acme. Run export ACME_API_KEY="),
            "{unknown}"
        );
    }

    #[test]
    fn a_model_with_its_key_or_without_need_of_one_is_fine() {
        let config = config(&[("OPENROUTER_API_KEY", "k")]);
        for spec in [
            "openrouter:a/b",
            "claude-code:claude-opus-5-5",
            "fake:demo",
            "ollama:qwen",
        ] {
            assert_eq!(check_key(spec, &config, &terms("macos", true)), Ok(()), "{spec}");
        }
    }

    #[test]
    fn knows_a_script() {
        assert!(is_scripted("fake:demo") && is_scripted(" Fake ") && !is_scripted("openai:gpt"));
    }
}
