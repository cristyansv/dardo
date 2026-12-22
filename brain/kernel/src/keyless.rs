//! What the brain does instead of what the settings ask for when a key is
//! missing.

use crate::config::{Config, key_vendor, split_spec};

/// Changes the settings to what can run, and notes it.
pub fn leave_out(config: &mut Config) {
    if config.missing_key(&config.decider).is_some() {
        let decider = &config.decider;
        config.notes.push(format!(
            "safety checker {decider} has no key, using the offline 'local' checker"
        ));
        config.decider = "local".into();
    }
    let asked = config.stt.clone();
    if let Some(spec) = who_listens(config) {
        config
            .notes
            .push(format!("speech-to-text {asked} has no key, using {spec}"));
        config.stt = spec.into();
    } else if config.missing_key(&asked).is_some() {
        config.notes.push(format!(
            "speech-to-text {asked} has no key, so push to talk uses a speech model on this computer, if there is one"
        ));
        config.stt = "off".into();
    }
    let asked = config.live_provider.clone();
    if let Some(spec) = who_talks(config) {
        config.notes.push(format!("Live with {asked} has no key, using {spec}"));
        config.live_provider = spec;
    }
}

/// Who hears push to talk when the model of the settings has no key. DeepSeek
/// does when it plans: it gets the screen already. No other company hears the
/// user because of a key they saved for something else.
pub fn who_listens(config: &Config) -> Option<&'static str> {
    let deepseek_plans = key_vendor(&config.provider).as_deref() == Some("deepseek");
    let can = config.missing_key(&config.provider).is_none() && config.missing_key(&config.stt).is_some();
    (deepseek_plans && can).then_some("deepseek:asr")
}

/// Who runs Live when the model of the settings has no key: Claude Code, when
/// it plans.
pub fn who_talks(config: &Config) -> Option<String> {
    let claude_plans = split_spec(&config.provider).0 == "claude-code";
    let can = claude_plans && config.missing_key(&config.live_provider).is_some();
    can.then(|| config.provider.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everybody but who plans is a service.
    fn config(env: &[(&str, &str)]) -> Config {
        Config {
            provider: "openai:x".into(),
            stt: "openai:whisper-1".into(),
            live_provider: "gemini-live:gemini-live-1".into(),
            env: env.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            ..Config::default()
        }
    }

    #[test]
    fn what_has_no_key_is_left_out_and_said() {
        let mut nothing = config(&[]);
        leave_out(&mut nothing);
        assert_eq!((&nothing.decider[..], &nothing.stt[..]), ("local", "off"));
        assert_eq!(nothing.notes.len(), 2);
        assert!(nothing.notes[0].starts_with("safety checker openai:gpt-6-luna has no key"));
        let mut openai = config(&[("OPENAI_API_KEY", "x")]);
        leave_out(&mut openai);
        assert_eq!((&*openai.stt, openai.notes.len()), ("openai:whisper-1", 0));
        let mut new = Config::default();
        leave_out(&mut new);
        let usual = Config::default();
        assert_eq!((new.stt, new.live_provider), (usual.stt, usual.live_provider));
        assert_eq!(
            new.notes.len(),
            1,
            "only the safety checker has no key: {:?}",
            new.notes
        );
    }

    #[test]
    fn deepseek_hears_only_who_it_plans_for() {
        let key = [("DEEPSEEK_API_KEY", "x")];
        for (provider, stt) in [("deepseek:deepseek-flash", "deepseek:asr"), ("openai:x", "off")] {
            let mut config = config(&key);
            config.provider = provider.into();
            leave_out(&mut config);
            assert_eq!(config.stt, stt);
        }
    }

    #[test]
    fn whoever_plans_with_claude_code_talks_with_it_too() {
        let mut claude = config(&[]);
        claude.provider = "claude-code:claude-opus-5-6".into();
        leave_out(&mut claude);
        assert_eq!(claude.live_provider, "claude-code:claude-opus-5-6");
        let mut gemini = config(&[("GEMINI_API_KEY", "x")]);
        gemini.provider = "claude-code:claude-opus-5-6".into();
        leave_out(&mut gemini);
        assert_eq!(gemini.live_provider, "gemini-live:gemini-live-1");
        assert_eq!(who_talks(&config(&[])), None, "a planner without a key cannot either");
    }
}
