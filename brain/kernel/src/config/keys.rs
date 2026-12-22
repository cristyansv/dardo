//! Whose key a model needs, and which variable holds it.

use super::Config;

/// Which variables hold each vendor's key, tried in order.
pub(super) const KEY_ENVS: &[(&str, &[&str])] = &[
    ("openai", &["OPENAI_API_KEY"]),
    ("anthropic", &["ANTHROPIC_API_KEY", "CLAUDE_API_KEY"]),
    ("gemini", &["GEMINI_API_KEY", "GOOGLE_API_KEY"]),
    ("openrouter", &["OPENROUTER_API_KEY"]),
    ("deepseek", &["DEEPSEEK_API_KEY"]),
    ("vercel", &["AI_GATEWAY_API_KEY"]),
    ("openai-compatible", &["OPENAI_COMPATIBLE_API_KEY"]),
    // Only Ollama's own variable: a key meant for another server never goes to
    // Ollama's address.
    ("ollama", &["OLLAMA_API_KEY"]),
    ("typesafe", &["TYPESAFE_API_KEY"]),
    ("dashscope", &["DASHSCOPE_API_KEY"]),
];

impl Config {
    pub fn api_key(&self, vendor: &str) -> Option<&str> {
        self.api_key_source(vendor).and_then(|name| self.env.get(name))
    }

    /// The variable that supplies the key, never its value.
    pub fn api_key_source(&self, vendor: &str) -> Option<&str> {
        self.key_envs
            .get(vendor)?
            .iter()
            .map(String::as_str)
            .find(|name| self.env.get(name).is_some())
    }

    /// The vendor whose key `spec` needs and nobody set.
    pub fn missing_key(&self, spec: &str) -> Option<String> {
        key_vendor(spec).filter(|vendor| self.api_key(vendor).is_none())
    }

    /// Every variable that may hold a key: its value is scrubbed from messages.
    pub fn key_names(&self) -> impl Iterator<Item = &str> {
        self.key_envs.values().flatten().map(String::as_str)
    }
}

/// `"openrouter:google/gemini-3.1-flash-lite"` as `("openrouter", "google/gemini-3.1-flash-lite")`.
pub fn split_spec(spec: &str) -> (String, &str) {
    let (vendor, rest) = spec.split_once(':').unwrap_or((spec, ""));
    (vendor.trim().to_lowercase(), rest.trim())
}

/// The vendor whose key `spec` needs. `None`: it needs no key, because it runs
/// on this computer, its own program is signed in, or it is no model at all.
pub fn key_vendor(spec: &str) -> Option<String> {
    let (vendor, rest) = split_spec(spec);
    let key = match vendor.as_str() {
        "local" | "heuristic" | "none" | "fake" | "off" => return None,
        "parakeet" | "canary" | "whisper" | "cohere" | "nemotron" | "whisper-local" => return None,
        "ollama" | "lmstudio" | "vllm" | "openai-compatible" => return None,
        "chatgpt" | "codex" | "claude-code" => return None,
        "structured" => return key_vendor(rest),
        "jev" | "typesafe" if rest.starts_with("openrouter:") => "openrouter",
        "jev" => "typesafe",
        "openai-responses" | "openai-realtime" | "realtime" | "openai-decisions" | "decisions" => "openai",
        "claude" => "anthropic",
        "google" | "gemini-live" | "gemini-duplex" | "gemini-computer-use" | "gemini-decision" => "gemini",
        "qwen" | "qwen-omni" => "dashscope",
        _ => return Some(vendor),
    };
    Some(key.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spec_names_the_key_it_reads() {
        for (spec, vendor) in [
            ("openai-responses:gpt-5.4-mini", Some("openai")),
            ("structured:openai-responses:gpt-5.4-mini", Some("openai")),
            ("structured:ollama:qwen3-vl", None),
            ("Claude:claude-haiku-5-5", Some("anthropic")),
            ("gemini-live:gemini-live-1", Some("gemini")),
            ("jev:small", Some("typesafe")),
            ("jev:openrouter:some/model", Some("openrouter")),
            ("openrouter:x/y", Some("openrouter")),
            // Its key and address both come from the settings.
            ("groq:whisper-large", Some("groq")),
            ("cohere:transcribe-2-nano", None),
            ("claude-code:", None),
            ("fake:demo", None),
        ] {
            assert_eq!(key_vendor(spec).as_deref(), vendor, "{spec}");
        }
    }

    #[test]
    fn specs_split_at_the_first_colon() {
        assert_eq!(
            split_spec("OpenRouter: google/x:free"),
            ("openrouter".into(), "google/x:free")
        );
        assert_eq!(split_spec("local"), ("local".into(), ""));
    }
}
