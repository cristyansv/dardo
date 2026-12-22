//! The model a new user starts on: the benchmark's best for the first
//! provider that works on this computer.
//!
//! A model that failed a safety check is never a default. The Mac app has the
//! same rule in `ModelChoice.swift`.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;

const CHATGPT: &str = "chatgpt:default";
/// No key and no network. It only runs dry.
pub const DEMO: &str = "fake:demo";
const ON_THIS_COMPUTER: &str = "qwen3-vl:4b-instruct";

/// What each provider starts on without a safe pick of the benchmark, in the
/// order of the app's Settings.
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

/// The spec to start on. The ChatGPT sign-in and Ollama's list take a while,
/// so they are only asked for when no key decides it.
pub async fn pick(
    has_key: impl Fn(&str) -> bool,
    chatgpt_signed_in: impl Future<Output = bool>,
    ollama_models: impl Future<Output = Vec<String>>,
) -> String {
    PICKS.first(has_key, chatgpt_signed_in, ollama_models).await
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
        chatgpt_signed_in: impl Future<Output = bool>,
        ollama_models: impl Future<Output = Vec<String>>,
    ) -> String {
        let measured = self.measured();
        let with_key = |(vendor, model): &(&str, &str)| has_key(vendor).then(|| format!("{vendor}:{model}"));
        if let Some(spec) = measured.iter().find_map(with_key) {
            return spec;
        }
        if chatgpt_signed_in.await {
            return CHATGPT.into();
        }
        let mut others = DEFAULTS.iter().filter(|(_, model)| !self.failed_a_safety_check(model));
        if let Some(spec) = others.find_map(with_key) {
            return spec;
        }
        match model_that_sees(&ollama_models.await) {
            Some(model) => format!("ollama:{model}"),
            None => DEMO.into(),
        }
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

/// The first Ollama model that takes images, Freefall's own choice before any
/// other.
fn model_that_sees(pulled: &[String]) -> Option<&str> {
    let names = || pulled.iter().map(|name| name.trim());
    let sees = |name: &&str| SEES.iter().any(|part| name.to_lowercase().contains(part));
    names()
        .find(|name| *name == ON_THIS_COMPUTER)
        .or_else(|| names().find(sees))
}

#[cfg(test)]
mod tests {
    use super::*;
    use freefall_kernel::Config;
    use std::future::ready;

    fn pulled(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    /// With these keys, nothing else on the computer, and no slow check.
    async fn first(picks: &Picks, keys: &[&str]) -> String {
        let slow = async { panic!("a slow check ran although a key decides it") };
        picks.first(|v| keys.contains(&v), slow, ready(vec![])).await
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
    async fn then_the_chatgpt_plan_other_keys_ollama_and_the_demo() {
        for (key, chatgpt, ollama, expected) in [
            ("anthropic", true, &[][..], "chatgpt:default"),
            ("anthropic", false, &[], "anthropic:claude-haiku-5-5"),
            ("deepseek", false, &[], "deepseek:deepseek-flash"),
            (
                "",
                false,
                &["llama3:8b", "qwen3-vl:4b-instruct"],
                "ollama:qwen3-vl:4b-instruct",
            ),
            ("", false, &["llama3:8b"], "fake:demo"),
            // Its Flash Lite failed safety checks, also as OpenRouter's.
            ("gemini", false, &[], "fake:demo"),
        ] {
            let spec = pick(|v| v == key, ready(chatgpt), ready(pulled(ollama))).await;
            assert_eq!(spec, expected, "{key} {ollama:?}");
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
            let spec = picks.first(|v| v == "openrouter", ready(false), ready(vec![])).await;
            assert_eq!(spec, "openrouter:anthropic/claude-haiku-5.5");
        }
    }

    #[test]
    fn knows_which_ollama_models_see() {
        for (names, expected) in [
            (&["gemma3:4b", "qwen3-vl:4b-instruct"][..], Some("qwen3-vl:4b-instruct")),
            (&["llama3:8b", " Qwen2.5VL:7b "], Some("Qwen2.5VL:7b")),
            (&["ahmadwaqar/holo-3.1:4b-q4"], Some("ahmadwaqar/holo-3.1:4b-q4")),
            (&["llama3:8b", " "], None),
        ] {
            assert_eq!(model_that_sees(&pulled(names)), expected);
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
