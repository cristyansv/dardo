//! Why the app, or another program, does not get what it asks for.

use std::fmt;

use freefall_gate::acting::ActingError;
use freefall_kernel::config::{key_vendor, split_spec};
use freefall_kernel::{Config, Platform};

pub const BUSY: &str = "busy, stop the active task first";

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
                "The Demo model is scripted and runs in dry-run only. Switch to Dry-run, or pick a real model for \
                 Background or Drive.",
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
pub fn check_key(spec: &str, config: &Config, platform: Platform) -> Result<(), Refusal> {
    let Some(vendor) = key_vendor(spec).filter(|vendor| config.api_key(vendor).is_none()) else {
        return Ok(());
    };
    let variable = match config.key_envs.get(&vendor).and_then(|names| names.first()) {
        Some(name) => name.clone(),
        None => format!("{}_API_KEY", vendor.to_uppercase()),
    };
    // The Mac app gives its brain the keys from its own settings and nothing
    // from the user's shell.
    let where_to = if config.env.get("FREEFALL_APP_KEYS").is_some() {
        "Paste it in Settings > Models.".into()
    } else {
        match platform {
            Platform::Windows => {
                format!("Run setx {variable} <your key> in a terminal, then start Freefall again.")
            }
            Platform::Linux => format!("Run export {variable}=<your key>, then start Freefall from that terminal."),
            Platform::Macos => format!("Add it in Settings > Models, or export {variable}=<your key>."),
        }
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
    use super::*;

    fn config(env: &[(&str, &str)]) -> Config {
        Config {
            env: env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            ..Config::default()
        }
    }

    #[test]
    fn says_whose_key_is_missing_and_where_it_goes() {
        let missing = |env: &[(&str, &str)], platform| {
            let refusal = check_key("openrouter:a/b", &config(env), platform).unwrap_err();
            assert_eq!(refusal.code(), "missing_key");
            refusal.to_string()
        };
        assert_eq!(
            missing(&[], Platform::Macos),
            "No key for OpenRouter. Add it in Settings > Models, or export OPENROUTER_API_KEY=<your key>."
        );
        assert_eq!(
            missing(&[("FREEFALL_APP_KEYS", "1")], Platform::Macos),
            "No key for OpenRouter. Paste it in Settings > Models."
        );
        assert!(missing(&[], Platform::Windows).contains("Run setx OPENROUTER_API_KEY <your key>"));
        assert!(missing(&[], Platform::Linux).contains("Run export OPENROUTER_API_KEY=<your key>"));
        let unknown = check_key("acme:x", &config(&[]), Platform::Macos).unwrap_err();
        assert!(unknown.to_string().starts_with("No key for acme. ") && unknown.to_string().contains("ACME_API_KEY"));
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
            assert_eq!(check_key(spec, &config, Platform::Macos), Ok(()), "{spec}");
        }
    }

    #[test]
    fn knows_a_script() {
        assert!(is_scripted("fake:demo") && is_scripted(" Fake ") && !is_scripted("openai:gpt"));
    }
}
