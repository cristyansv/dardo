//! Who gets what a model is sent, by the name people know.

use url::Url;

use crate::config::{Config, split_spec};
use crate::egress::{Job, in_ollamas_cloud, is_local, speech_is_local};

/// Everybody who gets something from these models, once each.
pub fn recipients<'a>(specs: impl IntoIterator<Item = &'a str>, config: &Config) -> Vec<String> {
    let mut all: Vec<String> = vec![];
    for name in specs.into_iter().filter_map(|spec| recipient(spec, config)) {
        if !all.contains(&name) {
            all.push(name);
        }
    }
    all
}

/// A company, or a server on another computer. `None`: it stays on this one.
/// A vendor nobody knows here is named as the settings name it.
fn recipient(spec: &str, config: &Config) -> Option<String> {
    let (vendor, rest) = split_spec(spec);
    if vendor.is_empty() || is_local(Job::Decider, spec, config) || speech_is_local(spec, config) {
        return None;
    }
    if vendor == "structured" {
        return recipient(rest, config);
    }
    if matches!(vendor.as_str(), "jev" | "typesafe") && split_spec(rest).0 == "openrouter" {
        return Some("OpenRouter".into());
    }
    if let Some(server) = server(&vendor) {
        if in_ollamas_cloud(rest) {
            return Some("Ollama".into());
        }
        let address = config.base_url_unchecked(&vendor);
        let host = Url::parse(&address).ok()?.host_str()?.to_owned();
        return Some(format!("the {server} server at {host}"));
    }
    let Some(company) = company(&vendor) else {
        return Some(vendor);
    };
    match maker(rest) {
        Some(maker) if maker != company => Some(format!("{company} ({maker} model)")),
        _ => Some(company.into()),
    }
}

fn company(vendor: &str) -> Option<&'static str> {
    Some(match vendor {
        "openrouter" => "OpenRouter",
        "openai" | "openai-responses" | "openai-realtime" | "realtime" | "openai-decisions" | "decisions"
        | "chatgpt" | "codex" => "OpenAI",
        "anthropic" | "claude" | "claude-code" => "Anthropic",
        "gemini" | "google" | "gemini-live" | "gemini-duplex" | "gemini-computer-use" | "gemini-decision" => "Google",
        "deepseek" => "DeepSeek",
        "dashscope" | "qwen" | "qwen-omni" => "Alibaba Cloud",
        "vercel" => "Vercel",
        "groq" => "Groq",
        "jev" | "typesafe" => "TypeSafe",
        _ => return None,
    })
}

/// Who made a model that somebody else passes on: `google/gemini-3.1-flash-lite`.
fn maker(model: &str) -> Option<&'static str> {
    let (maker, _) = model.split_once('/')?;
    Some(match maker.to_ascii_lowercase().as_str() {
        "google" => "Google",
        "openai" => "OpenAI",
        "anthropic" => "Anthropic",
        "meta-llama" | "meta" => "Meta",
        "mistralai" | "mistral" => "Mistral",
        "qwen" => "Alibaba Cloud",
        "x-ai" | "xai" => "xAI",
        "deepseek" => "DeepSeek",
        "moonshotai" => "Moonshot AI",
        "z-ai" => "Zhipu AI",
        "amazon" => "Amazon",
        "microsoft" => "Microsoft",
        "cohere" => "Cohere",
        _ => return None,
    })
}

/// Programs that the user runs, here or on another computer.
fn server(vendor: &str) -> Option<&'static str> {
    Some(match vendor {
        "ollama" => "Ollama",
        "lmstudio" => "LM Studio",
        "vllm" => "vLLM",
        "nemotron" => "Nemotron",
        "openai-compatible" => "OpenAI-compatible",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(spec: &str, urls: &[(&str, &str)]) -> Option<String> {
        let mut config = Config::default();
        let urls = urls.iter().map(|(vendor, url)| (vendor.to_string(), url.to_string()));
        config.base_urls.extend(urls);
        recipient(spec, &config)
    }

    #[test]
    fn a_company_is_named_as_people_know_it() {
        for (spec, name) in [
            ("openai:gpt-6-luna", "OpenAI"),
            ("claude-code:opus", "Anthropic"),
            ("gemini-decision:x", "Google"),
            ("groq:whisper-large-v3", "Groq"),
            ("jev", "TypeSafe"),
            ("someco:model", "someco"),
            // Who passes it on, and who made it.
            ("openrouter:google/gemini-3.1-flash-lite", "OpenRouter (Google model)"),
            (
                "structured:openrouter:google/gemini-2.5-flash",
                "OpenRouter (Google model)",
            ),
            ("jev:openrouter:typesafe/jev-1.14", "OpenRouter"),
            // Asked of the Ollama on this computer, which passes it on.
            ("ollama:gemma4:cloud", "Ollama"),
            ("structured:ollama:gemma4:31b-cloud", "Ollama"),
            ("openai-compatible:gemma4:cloud", "Ollama"),
        ] {
            assert_eq!(named(spec, &[]).as_deref(), Some(name), "{spec}");
        }
    }

    #[test]
    fn whoever_names_nobody_sends_something_to_anthropic_alone() {
        let config = Config::default();
        let Config {
            provider,
            decider,
            stt,
            live_provider,
            grounder,
            ..
        } = &config;
        let all = [provider, decider, stt, live_provider, grounder].map(String::as_str);
        assert_eq!(recipients(all, &config), ["Anthropic"]);
    }

    #[test]
    fn what_stays_on_this_computer_has_no_recipient() {
        for spec in [
            "",
            "local",
            "fake:demo",
            "off",
            "whisper-local",
            "parakeet:v3",
            "cohere:transcribe-2-nano",
            "ollama:qwen2.5vl:7b",
            "nemotron",
        ] {
            assert_eq!(named(spec, &[]), None, "{spec}");
        }
        assert_eq!(named("vllm:x", &[("vllm", "http://[::1]:8000/v1")]), None);
    }

    #[test]
    fn a_server_on_another_computer_is_named_with_its_address() {
        let at = |vendor| [(vendor, "http://gpu-box.lan:8000/v1")];
        assert_eq!(
            named("nemotron", &at("nemotron")).as_deref(),
            Some("the Nemotron server at gpu-box.lan")
        );
        assert_eq!(
            named("structured:ollama:x", &at("ollama")).as_deref(),
            Some("the Ollama server at gpu-box.lan")
        );
    }

    #[test]
    fn nobody_is_named_twice() {
        let specs = ["claude-code:a", "openai:b", "local", "anthropic:c", "openai:d"];
        assert_eq!(recipients(specs, &Config::default()), ["Anthropic", "OpenAI"]);
    }
}
