//! Everybody whose models the user can name, and what each needs to work.

use freefall_app::{Missing, Provider};
use freefall_kernel::Config;
use freefall_kernel::config::split_spec;
use freefall_kernel::recipient::recipients;
use freefall_models::accounts::{Report, SignIn};
use freefall_models::first_model::{ON_THIS_COMPUTER, models_that_see};
use freefall_models::servers::Found;

const DEMO: &str = "This is a demo: it shows a plan and where it would act, and never clicks or types. Name a real \
                    model as provider in ~/.config/freefall/config.toml.";

/// What was found out about this Mac and its user.
pub struct Facts<'a> {
    pub config: &'a Config,
    pub accounts: &'a Report,
    pub ollama: &'a Found,
}

pub fn all(facts: &Facts) -> Vec<Provider> {
    let plan = |vendor, name, fix: &Option<String>| Provider {
        problem: fix.clone(),
        ..provider(vendor, name)
    };
    let mut claude = plan("claude-code", "Claude Code", &facts.accounts.claude.fix);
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
    let chatgpt = plan("chatgpt", "ChatGPT", &facts.accounts.chatgpt.fix);
    let mut all = vec![claude, chatgpt, ollama(facts.ollama), demo];
    let named = [&facts.config.provider, &facts.config.live_provider];
    all.extend(named.into_iter().filter_map(|model| without_a_key(model, facts.config)));
    all
}

fn provider(vendor: &str, name: &str) -> Provider {
    Provider {
        vendor: vendor.into(),
        name: name.into(),
        problem: None,
        missing: None,
    }
}

/// Whose model this is, if they ask for a key.
fn without_a_key(model: &str, config: &Config) -> Option<Provider> {
    config.missing_key(model)?;
    let (vendor, name) = (split_spec(model).0, recipients([model], config).concat());
    let problem = format!(
        "{name} needs an API key, and this app uses none: name another model in ~/.config/freefall/config.toml."
    );
    Some(Provider {
        problem: Some(problem),
        ..provider(&vendor, &name)
    })
}

/// On this Mac, where the user has the models.
fn ollama(found: &Found) -> Provider {
    let problem = match found.models.as_deref().map(models_that_see) {
        Ok(models) if !models.is_empty() => None,
        Ok(_) => Some(format!(
            "Ollama has no model that sees pictures. Get one with: ollama pull {ON_THIS_COMPUTER}"
        )),
        Err(_) => Some("Ollama does not run. Start it with: ollama serve".into()),
    };
    Provider {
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

    /// Signed in to Claude Code only.
    fn providers(config: &Config, ollama: Result<&[&str], &str>) -> Vec<Provider> {
        with_claude(plan(SignIn::Yes, None), config, ollama)
    }

    fn with_claude(claude: Plan, config: &Config, ollama: Result<&[&str], &str>) -> Vec<Provider> {
        all(&Facts {
            config,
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
    fn each_says_what_stops_it() {
        let all = providers(&Config::default(), Err("not running"));
        let names: Vec<_> = all.iter().map(|one| &*one.name).collect();
        assert_eq!(names, ["Claude Code", "ChatGPT", "Ollama", "Demo"]);
        let works: Vec<_> = all
            .iter()
            .filter(|one| one.problem.is_none())
            .map(|one| &*one.vendor)
            .collect();
        assert_eq!(works, ["claude-code"]);
        assert_eq!(
            problem_of("chatgpt", &all).as_deref(),
            Some("Codex CLI: not signed in. Run codex login.")
        );
    }

    #[test]
    fn whoever_they_name_and_who_needs_a_key_is_said_with_what_to_do() {
        let named = |provider: &str, live: &str| Config {
            provider: provider.into(),
            live_provider: live.into(),
            ..Config::default()
        };
        let what = "needs an API key, and this app uses none: name another model in ~/.config/freefall/config.toml.";
        for (provider, live, vendor, name) in [
            ("openai:gpt-6-luna", "off", "openai", "OpenAI"),
            ("vercel:some/model", "off", "vercel", "Vercel"),
            (
                "ollama:qwen3-vl:4b",
                "gemini-live:gemini-live-1",
                "gemini-live",
                "Google",
            ),
        ] {
            let all = providers(&named(provider, live), Err("not running"));
            assert_eq!(problem_of(vendor, &all), Some(format!("{name} {what}")));
            assert_eq!(all.len(), 5, "{all:?}");
        }
        let mut with_a_key = named("openai:gpt-6-luna", "off");
        with_a_key.env = [("OPENAI_API_KEY".to_owned(), "k".to_owned())].into_iter().collect();
        assert_eq!(providers(&with_a_key, Err("not running")).len(), 4, "it is there");
    }

    #[test]
    fn of_claude_code_the_app_can_bring_what_is_surely_missing() {
        for (sign_in, missing) in [
            (SignIn::NotInstalled, Some(Missing::Program)),
            (SignIn::No, Some(Missing::SignIn)),
            (SignIn::NoAnswer, None),
            (SignIn::Unknown, None),
        ] {
            let all = with_claude(plan(sign_in, Some("Get it.")), &Config::default(), Err("not running"));
            let found: Vec<_> = all
                .iter()
                .filter_map(|one| Some((&*one.vendor, one.missing?)))
                .collect();
            assert_eq!(found, Vec::from_iter(missing.map(|missing| ("claude-code", missing))));
        }
    }

    #[test]
    fn ollama_needs_a_model_that_sees() {
        for (pulled, problem) in [
            (Err("not running"), "Ollama does not run."),
            (Ok(&["llama3:8b"][..]), "Ollama has no model that sees pictures."),
            (Ok(&["llama3:8b", "gemma3:4b"]), ""),
        ] {
            let all = providers(&Config::default(), pulled);
            let ollama = all.iter().find(|one| one.vendor == "ollama").unwrap();
            let said = ollama.problem.as_deref().unwrap_or_default();
            assert!(
                said.starts_with(problem) && said.is_empty() == problem.is_empty(),
                "{said}"
            );
        }
    }
}
