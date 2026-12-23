//! Who may receive the screen and the voice.
//!
//! A client or an MCP caller can name a model for a task, and that names a
//! company that gets the screenshots. The brain allows what the user chose
//! (the model it runs with and `allowed_*` in the settings) and what stays on
//! this computer. Anything else is refused by name, never swapped for another.

use crate::config::{Config, is_loopback_url, split_spec};

/// What a spec is picked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Job {
    Planner,
    Decider,
    Live,
}

impl Job {
    fn name(self) -> &'static str {
        match self {
            Job::Planner => "provider",
            Job::Decider => "decider",
            Job::Live => "live provider",
        }
    }

    fn setting(self) -> &'static str {
        match self {
            Job::Decider => "allowed_deciders",
            Job::Planner | Job::Live => "allowed_providers",
        }
    }
}

/// Deciders that never call out: the offline word check and the test script.
const OFFLINE_DECIDERS: [&str; 4] = ["local", "heuristic", "none", "fake"];
/// What a job is set to that nobody does.
const OFF: &str = "off";
/// Speech-to-text that sends no audio: the test script, and push to talk off.
const OFFLINE_SPEECH: [&str; 2] = ["fake", OFF];
/// A server that only ever listens on this computer.
const WHISPER_SERVER: &str = "whisper-local";
/// Speech models the brain runs itself (`brain/speech`).
pub const ON_DEVICE_SPEECH: [&str; 4] = ["parakeet", "canary", "cohere", "whisper"];
/// Servers the user runs: local when their address is this computer's, but for
/// the models of Ollama's cloud.
const SELF_HOSTED: [&str; 5] = ["openai-compatible", "ollama", "lmstudio", "vllm", "nemotron"];
/// Where the Nemotron server listens when the settings do not say.
pub const NEMOTRON_DEFAULT_URL: &str = "http://127.0.0.1:8000/v1";
/// Vendors that hand the request to another company, named in the model id.
const ROUTERS: [&str; 2] = ["openrouter", "vercel"];
const MAX_SPEC: usize = 256;

/// Ollama runs these in its own cloud, although the Ollama on this computer is
/// asked for them: `gemma4:cloud`, `gpt-oss:120b-cloud`.
pub fn in_ollamas_cloud(model: &str) -> bool {
    let tag = model.rsplit_once(':').map(|(_, tag)| tag.to_ascii_lowercase());
    tag.is_some_and(|tag| tag.ends_with("cloud"))
}

fn on_this_computer(config: &Config, vendor: &str, model: &str) -> bool {
    if in_ollamas_cloud(model) {
        return false;
    }
    match config.base_url(vendor) {
        Ok(url) if url.is_empty() && vendor == "nemotron" => is_loopback_url(NEMOTRON_DEFAULT_URL),
        Ok(url) => is_loopback_url(&url),
        Err(_) => false,
    }
}

/// True when `spec` keeps everything on this computer.
pub fn is_local(job: Job, spec: &str, config: &Config) -> bool {
    let (vendor, rest) = split_spec(spec);
    if job == Job::Decider {
        if OFFLINE_DECIDERS.contains(&vendor.as_str()) {
            return true;
        }
        if vendor == "structured" {
            return !rest.is_empty() && is_local(Job::Planner, rest, config);
        }
    } else if vendor == "fake" {
        return true;
    }
    SELF_HOSTED.contains(&vendor.as_str()) && on_this_computer(config, &vendor, rest)
}

/// True when this speech-to-text keeps the voice on this computer.
pub fn speech_is_local(spec: &str, config: &Config) -> bool {
    let (vendor, model) = split_spec(spec);
    OFFLINE_SPEECH.contains(&vendor.as_str())
        || recognizes_here(&vendor)
        || (vendor == "openai-compatible" && on_this_computer(config, &vendor, model))
}

/// The user picked speech-to-text that never lets the voice leave this
/// computer, so a live conversation may not send it out either.
pub fn voice_stays_local(config: &Config) -> bool {
    config.named.contains("stt") && hears_here(config)
}

/// Push to talk is understood on this computer.
pub fn hears_here(config: &Config) -> bool {
    recognizes_here(&split_spec(&config.stt).0)
}

fn recognizes_here(vendor: &str) -> bool {
    vendor == WHISPER_SERVER || ON_DEVICE_SPEECH.contains(&vendor)
}

/// The live model gets what the user says in words, which are written down on
/// this computer, and never their voice.
pub fn gets_words(live: &str) -> bool {
    split_spec(live).0 == "claude-code"
}

/// No model runs Live.
pub fn is_off(live: &str) -> bool {
    split_spec(live).0 == OFF
}

/// A planner on this computer keeps every job the user did not name on it:
/// a key in the environment alone never sends the screen or the voice to its
/// company.
pub fn keep_local(config: &mut Config) {
    if is_local(Job::Planner, &config.provider, config) {
        let why = format!("your model {} runs on this computer", config.provider);
        keep_unnamed_local(config, &why);
    }
}

/// The same for a reason of the caller's; `why` starts each note.
pub fn keep_unnamed_local(config: &mut Config, why: &str) {
    if !config.named.contains("stt") && !speech_is_local(&config.stt, config) {
        config.notes.push(format!(
            "{why}, so push to talk does not send your voice to {} (pick a speech model on this computer, or set \
             stt to choose a hosted one)",
            config.stt
        ));
        config.stt = OFF.into();
    }
    let live = &config.live_provider;
    if !config.named.contains("live_provider") && !is_off(live) && service(live) != service(&config.provider) {
        config.notes.push(format!(
            "{why}, so Live is off (set live_provider to choose who runs it)"
        ));
        config.live_provider = OFF.into();
    }
}

/// Who receives the screen for `spec`: equal for two specs only when they
/// reach the same company.
pub fn service(spec: &str) -> Vec<String> {
    let (vendor, rest) = split_spec(spec);
    match vendor.as_str() {
        // Specs that wrap another one.
        "structured" | "jev" | "typesafe" => {
            let outer = if vendor == "structured" { vendor } else { "jev".into() };
            let inner = if rest.contains(':') { service(rest) } else { vec![] };
            std::iter::once(outer).chain(inner).collect()
        }
        v if ROUTERS.contains(&v) => {
            let company = rest.split('/').next().unwrap_or(rest).trim().to_lowercase();
            vec![vendor, company]
        }
        _ => vec![vendor],
    }
}

fn allows(allowed: &str, spec: &str) -> bool {
    if allowed.trim() == "*" {
        return true;
    }
    let (vendor, model) = split_spec(spec);
    let (allowed_vendor, allowed_model) = split_spec(allowed);
    !allowed_vendor.is_empty() && vendor == allowed_vendor && (allowed_model.is_empty() || model == allowed_model)
}

/// `spec` when the user configured it or it stays on this computer.
pub fn check<'a>(job: Job, spec: &'a str, config: &Config) -> Result<&'a str, String> {
    let spec = spec.trim();
    if spec.is_empty() || spec.chars().count() > MAX_SPEC {
        return Err(format!("invalid {}", job.name()));
    }
    let (own, more) = match job {
        Job::Planner => (&config.provider, &config.allowed_providers),
        Job::Decider => (&config.decider, &config.allowed_deciders),
        Job::Live => (&config.live_provider, &config.allowed_providers),
    };
    let allowed: Vec<&String> = std::iter::once(own)
        .chain(more)
        .filter(|s| !s.trim().is_empty())
        .collect();
    if allowed.iter().any(|a| allows(a, spec)) || is_local(job, spec, config) {
        return Ok(spec);
    }
    let names: Vec<String> = allowed.iter().map(|a| format!("'{a}'")).collect();
    Err(format!(
        "{} '{spec}' is not allowed: a caller can choose only {} (add others to {} in your config) or one that stays \
         on this computer",
        job.name(),
        names.join(", "),
        job.setting()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(provider: &str) -> Config {
        Config {
            provider: provider.into(),
            ..Config::default()
        }
    }

    #[test]
    fn only_what_the_user_chose_or_what_stays_here() {
        let mut c = config("openai:gpt-6-luna");
        assert!(check(Job::Planner, "openai:gpt-6-luna", &c).is_ok());
        assert!(check(Job::Planner, "fake:demo", &c).is_ok());
        assert!(check(Job::Planner, "ollama:llava", &c).is_ok());
        let e = check(Job::Planner, "gemini:x", &c).unwrap_err();
        assert!(
            e.contains("'gemini:x' is not allowed") && e.contains("allowed_providers"),
            "{e}"
        );
        c.allowed_providers = vec!["gemini".into()];
        assert!(check(Job::Planner, "gemini:anything", &c).is_ok());
        assert!(check(Job::Decider, "gemini:anything", &c).is_err());
        c.allowed_deciders = vec!["*".into()];
        assert!(check(Job::Decider, "gemini:anything", &c).is_ok());
        assert!(check(Job::Planner, " ", &c).is_err());
        assert!(check(Job::Planner, &"x".repeat(300), &c).is_err());
    }

    #[test]
    fn a_self_hosted_server_elsewhere_is_not_local() {
        let mut c = config("ollama:llava");
        assert!(is_local(Job::Planner, "ollama:llava", &c));
        c.base_urls.insert("ollama".into(), "https://gpu.example/v1".into());
        assert!(!is_local(Job::Planner, "ollama:llava", &c));
        assert!(!is_local(Job::Decider, "structured:ollama:llava", &c));
        assert!(is_local(Job::Decider, "structured:vllm:x", &c));
        assert!(is_local(Job::Decider, "nemotron", &c));
    }

    #[test]
    fn a_model_of_ollamas_cloud_is_not_local() {
        let c = Config::default();
        let local = |spec: &str| {
            let decider = is_local(Job::Decider, &format!("structured:{spec}"), &c);
            assert_eq!(is_local(Job::Planner, spec, &c), decider, "{spec}");
            decider
        };
        for spec in [
            "ollama:gemma4:cloud",
            "ollama:gemma4:31b-cloud",
            "ollama:GPT-OSS:120B-Cloud",
            "openai-compatible:gemma4:cloud",
        ] {
            assert!(!local(spec), "{spec}");
        }
        for spec in [
            "ollama:gemma4:e4b",
            "ollama:cloud",
            "ollama:me/my-cloud",
            "ollama:my-cloud:4b",
        ] {
            assert!(local(spec), "{spec}");
        }
    }

    #[test]
    fn a_local_planner_keeps_the_other_jobs_here() {
        let voice_leaves = |provider: &str| Config {
            stt: "openai:whisper-1".into(),
            ..config(provider)
        };
        let mut c = voice_leaves("ollama:llava");
        keep_local(&mut c);
        assert_eq!((&*c.stt, &*c.live_provider), ("off", "off"));
        assert_eq!(c.notes.len(), 2, "{:?}", c.notes);
        let mut named = voice_leaves("ollama:llava");
        named.named = ["stt", "live_provider"].map(str::to_owned).into();
        for mut c in [named, voice_leaves("openai:gpt-6-luna")] {
            keep_local(&mut c);
            assert_eq!((&*c.stt, c.notes.len()), ("openai:whisper-1", 0));
            assert_eq!(c.live_provider, Config::default().live_provider);
        }
    }

    #[test]
    fn whoever_plans_may_talk_too() {
        for (provider, talks) in [("claude-code:claude-opus-5-6", true), ("anthropic:claude-x", false)] {
            let mut c = config(provider);
            keep_unnamed_local(&mut c, "you did not name them");
            assert_eq!(!is_off(&c.live_provider), talks, "{provider}");
        }
    }

    #[test]
    fn the_voice_stays_when_the_user_picked_that() {
        let mut c = Config::default();
        assert!(hears_here(&c) && !voice_stays_local(&c), "it is only the default");
        c.named.insert("stt".into());
        assert!(voice_stays_local(&c));
        c.stt = "openai:whisper-1".into();
        assert!(!hears_here(&c) && !voice_stays_local(&c));
    }

    #[test]
    fn the_company_behind_a_router_counts() {
        assert_eq!(
            service("openrouter:google/gemini-3"),
            service("OpenRouter:Google/other")
        );
        assert_ne!(
            service("openrouter:google/gemini-3"),
            service("openrouter:anthropic/claude")
        );
        assert_eq!(service("structured:openrouter:x/y"), ["structured", "openrouter", "x"]);
        assert_eq!(service("typesafe:model"), ["jev"]);
    }

    #[test]
    fn speech_on_this_computer() {
        let c = Config::default();
        for spec in [
            "off",
            "fake:hi",
            "whisper-local",
            "parakeet:v3",
            "cohere:transcribe-2-nano",
            "openai-compatible:x",
        ] {
            assert!(speech_is_local(spec, &c), "{spec}");
        }
        for spec in ["openai:gpt-4o-mini-transcribe", "gemini:x", "deepseek:asr"] {
            assert!(!speech_is_local(spec, &c), "{spec}");
        }
    }
}
