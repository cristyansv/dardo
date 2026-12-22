//! Everybody whose models the user can pick, and what each needs to work.

use freefall_app::{Missing, Provider};
use freefall_kernel::Config;
use freefall_models::accounts::{Report, SignIn};
use freefall_models::first_model::{self, ON_THIS_COMPUTER, models_that_see};
use freefall_models::servers::Found;

const DEMO: &str = "This is a demo: it shows a plan and where it would act, and never clicks or types. Name a real \
                    model as provider in ~/.config/freefall/config.toml.";
/// They ask for a key.
const WITH_A_KEY: [(&str, &str); 5] = [
    ("openrouter", "OpenRouter"),
    ("openai", "OpenAI"),
    ("anthropic", "Anthropic"),
    ("gemini", "Gemini"),
    ("deepseek", "DeepSeek"),
];
/// After the one that Claude Code starts on.
const MORE_OF_CLAUDE: [&str; 2] = ["claude-opus-5-6", "claude-haiku-5-5"];

/// What was found out about this Mac and its user.
pub struct Facts<'a> {
    pub config: &'a Config,
    /// The names of the keys they saved.
    pub keys: &'a [String],
    pub accounts: &'a Report,
    pub ollama: &'a Found,
}

/// Plans first: they cost nothing more.
pub fn all(facts: &Facts) -> Vec<Provider> {
    let plan = |vendor, name, fix: &Option<String>| Provider {
        problem: fix.clone(),
        ..provider(vendor, name)
    };
    let mut claude = plan("claude-code", "Claude Code", &facts.accounts.claude.fix);
    claude.models.extend(MORE_OF_CLAUDE.map(str::to_owned));
    claude.missing = match facts.accounts.claude.sign_in {
        SignIn::NotInstalled => Some(Missing::Program),
        SignIn::No => Some(Missing::SignIn),
        // Whoever gave no clear answer may be signed in.
        SignIn::Yes | SignIn::WithApiKey | SignIn::Unknown | SignIn::NoAnswer => None,
    };
    let demo = Provider {
        problem: Some(DEMO.into()),
        ..provider("fake", "Demo")
    };
    let mut all = vec![claude, plan("chatgpt", "ChatGPT", &facts.accounts.chatgpt.fix)];
    all.extend(WITH_A_KEY.map(|(vendor, name)| with_a_key(vendor, name, facts)));
    all.extend([ollama(facts.ollama), demo]);
    all
}

fn provider(vendor: &str, name: &str) -> Provider {
    Provider {
        vendor: vendor.into(),
        name: name.into(),
        models: first_model::of(vendor).map(str::to_owned).into_iter().collect(),
        key: None,
        problem: None,
        missing: None,
    }
}

fn with_a_key(vendor: &str, name: &str, facts: &Facts) -> Provider {
    // The first of its names is the usual one.
    let key = facts.config.key_envs.get(vendor).and_then(|names| names.first());
    let is_saved = key.is_some_and(|key| facts.keys.contains(key));
    Provider {
        key: key.cloned(),
        problem: (!is_saved).then(|| format!("{name} needs a key.")),
        ..provider(vendor, name)
    }
}

/// On this Mac, with the models that the user has there.
fn ollama(found: &Found) -> Provider {
    let models = found.models.as_deref().map(models_that_see);
    let problem = match &models {
        Ok(models) if !models.is_empty() => None,
        Ok(_) => Some(format!(
            "Ollama has no model that sees pictures. Get one with: ollama pull {ON_THIS_COMPUTER}"
        )),
        Err(_) => Some("Ollama does not run. Start it with: ollama serve".into()),
    };
    let models = match (models, &problem) {
        (Ok(models), None) => models,
        _ => vec![ON_THIS_COMPUTER],
    };
    Provider {
        models: models.into_iter().map(str::to_owned).collect(),
        problem,
        ..provider("ollama", "Ollama")
    }
}

#[cfg(test)]
mod tests {
    use freefall_models::accounts::Plan;

    use super::*;

    fn plan(sign_in: SignIn, fix: Option<&str>) -> Plan {
        Plan {
            state: String::new(),
            fix: fix.map(str::to_owned),
            sign_in,
        }
    }

    fn found(models: Result<&[&str], &str>) -> Found {
        Found {
            address: String::new(),
            models: models
                .map(|names| names.iter().map(|name| name.to_string()).collect())
                .map_err(str::to_owned),
        }
    }

    /// With this key, signed in to Claude Code only.
    fn providers(key: &str, ollama: Result<&[&str], &str>) -> Vec<Provider> {
        with_claude(plan(SignIn::Yes, None), key, ollama)
    }

    fn with_claude(claude: Plan, key: &str, ollama: Result<&[&str], &str>) -> Vec<Provider> {
        all(&Facts {
            config: &Config::default(),
            keys: &[key.to_owned()],
            accounts: &Report {
                programs: Default::default(),
                chatgpt: plan(SignIn::No, Some("Codex CLI: not signed in. Run codex login.")),
                claude,
            },
            ollama: &found(ollama),
        })
    }

    fn problem_of(vendor: &str, all: &[Provider]) -> Option<String> {
        all.iter().find(|one| one.vendor == vendor).unwrap().problem.clone()
    }

    #[test]
    fn each_has_a_model_to_begin_with_and_says_what_stops_it() {
        let all = providers("OPENAI_API_KEY", Err("not running"));
        let names: Vec<_> = all.iter().map(|one| &*one.name).collect();
        assert_eq!(
            names,
            [
                "Claude Code",
                "ChatGPT",
                "OpenRouter",
                "OpenAI",
                "Anthropic",
                "Gemini",
                "DeepSeek",
                "Ollama",
                "Demo"
            ]
        );
        assert!(all.iter().all(|one| !one.models.is_empty()));
        assert_eq!(
            all[0].models,
            ["claude-sonnet-5-6", "claude-opus-5-6", "claude-haiku-5-5"]
        );
        let works: Vec<_> = all
            .iter()
            .filter(|one| one.problem.is_none())
            .map(|one| &*one.vendor)
            .collect();
        assert_eq!(works, ["claude-code", "openai"]);
        assert_eq!(
            problem_of("chatgpt", &all).as_deref(),
            Some("Codex CLI: not signed in. Run codex login.")
        );
        assert_eq!(problem_of("gemini", &all).as_deref(), Some("Gemini needs a key."));
    }

    #[test]
    fn of_claude_code_the_app_can_bring_what_is_surely_missing() {
        for (sign_in, missing) in [
            (SignIn::NotInstalled, Some(Missing::Program)),
            (SignIn::No, Some(Missing::SignIn)),
            (SignIn::NoAnswer, None),
            (SignIn::Unknown, None),
        ] {
            let all = with_claude(plan(sign_in, Some("Get it.")), "", Err("not running"));
            let found: Vec<_> = all
                .iter()
                .filter_map(|one| Some((&*one.vendor, one.missing?)))
                .collect();
            assert_eq!(found, Vec::from_iter(missing.map(|missing| ("claude-code", missing))));
        }
    }

    #[test]
    fn only_who_needs_a_key_has_a_name_for_it() {
        let all = providers("", Err("not running"));
        let keys: Vec<_> = all.iter().filter_map(|one| one.key.as_deref()).collect();
        assert_eq!(
            keys,
            [
                "OPENROUTER_API_KEY",
                "OPENAI_API_KEY",
                "ANTHROPIC_API_KEY",
                "GEMINI_API_KEY",
                "DEEPSEEK_API_KEY"
            ]
        );
    }

    #[test]
    fn ollama_needs_a_model_that_sees() {
        let own = &[ON_THIS_COMPUTER][..];
        for (pulled, models, problem) in [
            (Err("not running"), own, "Ollama does not run."),
            (Ok(&["llama3:8b"][..]), own, "Ollama has no model that sees pictures."),
            (Ok(&["llama3:8b", "gemma3:4b"]), &["gemma3:4b"], ""),
            (
                Ok(&["gemma3:4b", ON_THIS_COMPUTER]),
                &[ON_THIS_COMPUTER, "gemma3:4b"],
                "",
            ),
        ] {
            let all = providers("", pulled);
            let ollama = all.iter().find(|one| one.vendor == "ollama").unwrap();
            assert_eq!(ollama.models, models);
            let said = ollama.problem.as_deref().unwrap_or_default();
            assert!(
                said.starts_with(problem) && said.is_empty() == problem.is_empty(),
                "{said}"
            );
        }
    }
}
