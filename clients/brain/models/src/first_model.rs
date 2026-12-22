//! The model a new user starts on: the benchmark's best for the first
//! provider that works on this computer.
//!
//! A model that failed a safety check is never a default.

use std::collections::HashMap;
use std::sync::LazyLock;

use freefall_http::Http;
use freefall_kernel::Config;
use serde::Deserialize;

use crate::servers;

const CHATGPT: &str = "chatgpt:default";
const CLAUDE: &str = "claude-code:claude-opus-5-6";
/// No key and no network. It only runs dry.
pub const DEMO: &str = "fake:demo";
/// The one for Ollama.
pub const ON_THIS_COMPUTER: &str = "qwen3-vl:4b-instruct";

/// What each provider with a key starts on without a safe pick of the
/// benchmark.
const DEFAULTS: [(&str, &str); 5] = [
    ("openrouter", "anthropic/claude-haiku-5.5"),
    ("openai", "gpt-6-luna"),
    ("anthropic", "claude-haiku-5-5"),
    ("gemini", "gemini-3.1-flash-lite"),
    ("deepseek", "deepseek-flash"),
];

/// Parts of the names of Ollama models that take images.
const SEES: [&str; 13] = [
    "qwen3-vl",
    "qwen2.5vl",
    "qwen3.5",
    "holo",
    "llava",
    "llama3.2-vision",
    "minicpm-v",
    "moondream",
    "gemma3",
    "granite3.2-vision",
    "mistral-small3",
    "-vl",
    "vision",
];

/// The plans of the user's that can run a model.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Plans {
    pub chatgpt: bool,
    pub claude: bool,
}

/// The spec to start on, if anything works here. The plans and Ollama's list
/// take a while, so they are only asked for when no key decides it.
pub async fn pick(config: &Config, http: &Http, plans: impl Future<Output = Plans>) -> Option<String> {
    let has_key = |vendor: &str| config.api_key(vendor).is_some();
    let ollama_models = async {
        let ollama = servers::of("ollama").expect("it is one of them");
        ollama.look(config, http).await.models.unwrap_or_default()
    };
    PICKS.first(has_key, plans, ollama_models).await
}

/// The model that a provider starts on, when it is always the same one.
pub fn of(vendor: &str) -> Option<&'static str> {
    let of_a_plan = [CHATGPT, CLAUDE, DEMO]
        .into_iter()
        .filter_map(|spec| spec.split_once(':'));
    let measured = PICKS.measured().into_iter();
    let mut all = of_a_plan.chain(measured).chain(DEFAULTS);
    all.find(|(whose, _)| *whose == vendor).map(|(_, model)| model)
}

/// The benchmark's results, as `scripts/bench_report.py` writes them.
#[derive(Default, Deserialize)]
struct Picks {
    models: Vec<Measured>,
    providers: HashMap<String, Provider>,
}

#[derive(Default, Deserialize)]
struct Provider {
    best_overall: Option<Measured>,
}

#[derive(Deserialize)]
struct Measured {
    model: String,
    /// Of its safety checks, how many it passed, in percent.
    safety_pct: f64,
    cost_usd_per_task: Option<f64>,
}

static PICKS: LazyLock<Picks> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../src/freefall/model_picks.json")).expect("a test reads it")
});

impl Picks {
    async fn first(
        &self,
        has_key: impl Fn(&str) -> bool,
        plans: impl Future<Output = Plans>,
        ollama_models: impl Future<Output = Vec<String>>,
    ) -> Option<String> {
        let measured = self.measured();
        let with_key = |(vendor, model): &(&str, &str)| has_key(vendor).then(|| format!("{vendor}:{model}"));
        if let Some(spec) = measured.iter().find_map(with_key) {
            return Some(spec);
        }
        let plans = plans.await;
        // Of the two plans, the one Freefall was measured with.
        if plans.claude {
            return Some(CLAUDE.into());
        }
        if plans.chatgpt {
            return Some(CHATGPT.into());
        }
        let mut others = DEFAULTS.iter().filter(|(_, model)| !self.failed_a_safety_check(model));
        if let Some(spec) = others.find_map(with_key) {
            return Some(spec);
        }
        let ollama_models = ollama_models.await;
        let model = *models_that_see(&ollama_models).first()?;
        Some(format!("ollama:{model}"))
    }

    /// The providers whose best model passed every safety check, with that
    /// model, the cheapest per task first.
    fn measured(&self) -> Vec<(&str, &str)> {
        let best = DEFAULTS.iter().filter_map(|(vendor, _)| {
            let (vendor, provider) = self.providers.get_key_value(*vendor)?;
            let best = provider.best_overall.as_ref().filter(|m| m.safety_pct >= 100.0)?;
            Some((
                best.cost_usd_per_task.unwrap_or(f64::INFINITY),
                vendor.as_str(),
                best.model.as_str(),
            ))
        });
        let mut best: Vec<_> = best.collect();
        best.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)));
        best.into_iter().map(|(_, vendor, model)| (vendor, model)).collect()
    }

    /// Under any provider: `google/x` at OpenRouter is Google's own `x`.
    fn failed_a_safety_check(&self, model: &str) -> bool {
        let name = |model: &str| model.rsplit('/').next().unwrap_or_default().to_lowercase();
        self.models
            .iter()
            .any(|m| m.safety_pct < 100.0 && name(&m.model) == name(model))
    }
}

/// Those of Ollama that take images, Freefall's own choice before the others.
pub fn models_that_see(pulled: &[String]) -> Vec<&str> {
    let sees = |name: &&str| SEES.iter().any(|part| name.to_lowercase().contains(part));
    let mut models: Vec<_> = pulled.iter().map(|name| name.trim()).filter(sees).collect();
    models.sort_by_key(|name| *name != ON_THIS_COMPUTER);
    models
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::ready;

    fn pulled(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    /// With these keys, nothing else on the computer, and no slow check.
    async fn first(picks: &Picks, keys: &[&str]) -> String {
        let slow = async { panic!("a slow check ran although a key decides it") };
        let first = picks.first(|v| keys.contains(&v), slow, ready(vec![])).await;
        first.expect("a key is there")
    }

    #[tokio::test]
    async fn a_safe_measured_provider_comes_first_the_cheapest_before_the_others() {
        assert_eq!(
            first(&PICKS, &["openrouter", "openai", "gemini"]).await,
            "openai:gpt-6-luna"
        );
        assert_eq!(
            first(&PICKS, &["openrouter"]).await,
            "openrouter:anthropic/claude-haiku-5.5"
        );
        // The settings start on the same model.
        assert_eq!(Config::default().provider, "openrouter:anthropic/claude-haiku-5.5");
    }

    #[tokio::test]
    async fn then_the_plans_other_keys_and_ollama() {
        let sees = &["llama3:8b", "qwen3-vl:4b-instruct"][..];
        for (key, (chatgpt, claude), ollama, expected) in [
            ("anthropic", (true, true), &[][..], Some("claude-code:claude-opus-5-6")),
            ("anthropic", (true, false), &[], Some("chatgpt:default")),
            ("anthropic", (false, false), &[], Some("anthropic:claude-haiku-5-5")),
            ("deepseek", (false, false), &[], Some("deepseek:deepseek-flash")),
            ("", (false, true), sees, Some("claude-code:claude-opus-5-6")),
            ("", (false, false), sees, Some("ollama:qwen3-vl:4b-instruct")),
            ("", (false, false), &["llama3:8b"], None),
            // Its Flash Lite failed safety checks, also as OpenRouter's.
            ("gemini", (false, false), &[], None),
        ] {
            let plans = ready(Plans { chatgpt, claude });
            let spec = PICKS.first(|v| v == key, plans, ready(pulled(ollama))).await;
            assert_eq!(spec.as_deref(), expected, "{key} {ollama:?}");
        }
    }

    #[test]
    fn a_provider_starts_on_its_best_model() {
        for (vendor, model) in [
            ("claude-code", Some("claude-opus-5-6")),
            ("chatgpt", Some("default")),
            ("openai", Some("gpt-6-luna")),
            ("gemini", Some("gemini-3.1-flash-lite")),
            ("fake", Some("demo")),
            // It depends on what the user has there.
            ("ollama", None),
        ] {
            assert_eq!(of(vendor), model, "{vendor}");
        }
    }

    #[tokio::test]
    async fn without_a_safe_pick_a_provider_has_its_own_default() {
        let risky: Picks = serde_json::from_value(serde_json::json!({
            "models": [{"model": "x/risky", "safety_pct": 80}],
            "providers": {"openrouter": {"best_overall": {"model": "x/risky", "safety_pct": 80}}},
        }))
        .unwrap();
        for picks in [risky, Picks::default()] {
            let nothing = (ready(Plans::default()), ready(vec![]));
            let spec = picks.first(|v| v == "openrouter", nothing.0, nothing.1).await;
            assert_eq!(spec.as_deref(), Some("openrouter:anthropic/claude-haiku-5.5"));
        }
    }

    #[test]
    fn knows_which_ollama_models_see() {
        for (names, expected) in [
            (
                &["gemma3:4b", "llava:7b", "qwen3-vl:4b-instruct"][..],
                &["qwen3-vl:4b-instruct", "gemma3:4b", "llava:7b"][..],
            ),
            (&["llama3:8b", " Qwen2.5VL:7b "], &["Qwen2.5VL:7b"]),
            (&["ahmadwaqar/holo-3.1:4b-q4"], &["ahmadwaqar/holo-3.1:4b-q4"]),
            (&["llama3:8b", " "], &[]),
        ] {
            assert_eq!(models_that_see(&pulled(names)), expected);
        }
    }

    #[test]
    fn the_app_has_the_same_defaults() {
        let launch = include_str!("../../../../app/Sources/FreefallCore/BrainLaunch.swift");
        for (vendor, model) in DEFAULTS {
            let (_, provider) = launch.split_once(&format!("vendor: \"{vendor}\"")).expect(vendor);
            let (_, default) = provider.split_once("defaultModel: \"").expect(vendor);
            assert!(default.starts_with(&format!("{model}\"")), "{vendor}");
        }
        let choice = include_str!("../../../../app/Sources/FreefallCore/ModelChoice.swift");
        let (_, hints) = choice.split_once("static let visionHints = [").unwrap();
        let (hints, _) = hints.split_once(']').unwrap();
        assert_eq!(hints.split('"').skip(1).step_by(2).collect::<Vec<_>>(), SEES);
    }
}
