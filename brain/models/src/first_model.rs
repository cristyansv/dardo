//! The model a new user starts on: the benchmark's best for the first
//! provider that works on this computer.
//!
//! A model that failed a safety check is never a default.

use std::collections::HashMap;
use std::sync::LazyLock;

use freefall_http::Http;
use freefall_kernel::Config;
use freefall_kernel::config::CLAUDE;
use freefall_kernel::egress::in_ollamas_cloud;
use serde::Deserialize;

use crate::servers;

const CHATGPT: &str = "chatgpt:default";
/// The one for Ollama.
pub const ON_THIS_COMPUTER: &str = "qwen3-vl:4b-instruct";

/// What each provider with a key starts on without a safe pick of the
/// benchmark.
const DEFAULTS: [(&str, &str); 5] = [
    ("openrouter", "anthropic/claude-haiku-5.5"),
    ("openai", "gpt-6-luna"),
    ("anthropic", "claude-haiku-5-5"),
    ("gemini", "gemini-helium"),
    ("deepseek", "deepseek-flash"),
];

/// Parts of the names of Ollama models that take images.
const SEES: [&str; 28] = [
    "qwen4",
    "qwen3.8",
    "qwen3.6",
    "qwen3.5",
    "qwen2.5vl",
    "holo",
    "gemma4",
    "gemma3",
    "llama4",
    "muse-glimmer",
    "mistral-medium-3.5",
    "mistral-small3",
    "ministral-3",
    "devstral-small-2",
    "nemotron-3.5-super",
    "nemotron-3.5-bolt",
    "nemotron3",
    "inkling-2",
    "mimo-v2.6",
    "ornith-1.5",
    "bonsai-2",
    "molmo",
    "lfm3-omni",
    "llava",
    "minicpm-v",
    "moondream",
    "-vl",
    "vision",
];
/// The sizes of those that do not.
const BLIND: [&str; 3] = ["gemma3:1b", "gemma3:270m", "nemotron-3.5-bolt:e2b"];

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

/// How models did in the original Freefall's benchmark of whole tasks.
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

static PICKS: LazyLock<Picks> =
    LazyLock::new(|| serde_json::from_str(include_str!("model_picks.json")).expect("a test reads it"));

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

/// Those of Ollama that take images and run on its own computer, Freefall's own
/// choice before the others.
pub fn models_that_see(pulled: &[String]) -> Vec<&str> {
    let sees = |name: &&str| {
        let name = name.to_lowercase();
        let is_one_of = |parts: &[&str]| parts.iter().any(|part| name.contains(part));
        is_one_of(&SEES) && !is_one_of(&BLIND) && !in_ollamas_cloud(&name)
    };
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
    }

    #[tokio::test]
    async fn then_the_plans_other_keys_and_ollama() {
        let sees = &["llama3:8b", "qwen3-vl:4b-instruct"][..];
        for (key, (chatgpt, claude), ollama, expected) in [
            (
                "anthropic",
                (true, true),
                &[][..],
                Some("claude-code:claude-sonnet-5-6"),
            ),
            ("anthropic", (true, false), &[], Some("chatgpt:default")),
            ("anthropic", (false, false), &[], Some("anthropic:claude-haiku-5-5")),
            ("deepseek", (false, false), &[], Some("deepseek:deepseek-flash")),
            ("", (false, true), sees, Some("claude-code:claude-sonnet-5-6")),
            ("", (false, false), sees, Some("ollama:qwen3-vl:4b-instruct")),
            ("", (false, false), &["llama3:8b"], None),
            ("gemini", (false, false), &[], Some("gemini:gemini-helium")),
        ] {
            let plans = ready(Plans { chatgpt, claude });
            let spec = PICKS.first(|v| v == key, plans, ready(pulled(ollama))).await;
            assert_eq!(spec.as_deref(), expected, "{key} {ollama:?}");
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

    #[tokio::test]
    async fn a_model_that_failed_a_safety_check_is_no_default_whoever_serves_it() {
        let failed: Picks = serde_json::from_value(serde_json::json!({
            "models": [{"model": "google/gemini-helium", "safety_pct": 80}],
            "providers": {},
        }))
        .unwrap();
        let nothing = (ready(Plans::default()), ready(vec![]));
        assert_eq!(failed.first(|v| v == "gemini", nothing.0, nothing.1).await, None);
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
            (
                &["qwen4:latest", "gemma4:e4b", "Qwen3.6:27b", "nemotron-3.5-super:120b"],
                &["qwen4:latest", "gemma4:e4b", "Qwen3.6:27b", "nemotron-3.5-super:120b"],
            ),
            // Of one family some see and some do not.
            (
                &[
                    "nemotron-3.5-lightning:30b",
                    "nemotron-3-nano:30b",
                    "ornith:9b",
                    "devstral-2:123b",
                ],
                &[],
            ),
            (&["embeddinggemma-2:440m", "nemotron-3.5-bolt:e2b-q8_0"], &[]),
            (&["gemma3:1b", "gemma3:270m-it-qat", "gemma3:12b"], &["gemma3:12b"]),
            // Those of its cloud are not on this computer.
            (&["qwen3-vl:235b-cloud", "gemma3:cloud", "gemma3:4b"], &["gemma3:4b"]),
        ] {
            assert_eq!(models_that_see(&pulled(names)), expected);
        }
    }
}
