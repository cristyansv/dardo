//! The settings of the brain: what the user chose here, and their own file.

use freefall_kernel::config::{Env, Sources};
use freefall_kernel::{Config, keyless};
use toml::Table;

/// What a brain is started with. Another choice needs another brain.
#[derive(Clone, PartialEq, Default)]
pub struct Choice {
    /// `vendor:model`.
    pub model: Option<String>,
    /// Who writes down what the user says, in the same form.
    pub speech: Option<String>,
    pub language: String,
}

impl Choice {
    /// An error is what is wrong with the user's file.
    pub fn config(&self, env: &Env) -> Result<Config, String> {
        let sources = Sources {
            env: env.clone(),
            overrides: self.voice(),
            app_provider: self.model.clone(),
            ..Sources::default()
        };
        let mut config = Config::load(sources).map_err(|why| why.to_string())?;
        keyless::leave_out(&mut config);
        Ok(config)
    }

    fn voice(&self) -> Table {
        let mut table = Table::new();
        if let Some(speech) = &self.speech {
            // With the talk keys and in Live alike.
            table.insert("stt".into(), speech.clone().into());
            table.insert("local_stt".into(), speech.clone().into());
        }
        if !self.language.is_empty() {
            table.insert("stt_language".into(), self.language.clone().into());
        }
        table
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;

    use super::*;

    /// A user, with what they wrote in their file.
    fn user(file: &str) -> (TempDir, Env) {
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join(".config/freefall");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("config.toml"), file).unwrap();
        let place = home.path().to_str().unwrap().to_owned();
        (home, [("HOME".to_owned(), place)].into_iter().collect())
    }

    fn model(spec: &str) -> Choice {
        Choice {
            model: Some(spec.into()),
            ..Choice::default()
        }
    }

    fn settled(choice: &Choice, env: &Env) -> Config {
        choice.config(env).unwrap()
    }

    #[test]
    fn who_chooses_nothing_has_one_for_each_job_and_needs_no_key() {
        let (_home, env) = user("");
        let config = settled(&Choice::default(), &env);
        assert_eq!(config.provider, "claude-code:claude-sonnet-5-6");
        assert_eq!(config.live_provider, config.provider);
        assert_eq!((&*config.decider, &*config.stt), ("local", "cohere:transcribe-2-nano"));
        assert_eq!(config.notes.len(), 1, "of the safety checker: {:?}", config.notes);
    }

    #[test]
    fn whoever_named_another_gets_that_one() {
        let claude = "claude-code:claude-opus-5-6";
        let (_home, env) = user("");
        let config = settled(&model(claude), &env);
        assert_eq!((&*config.provider, &*config.live_provider), (claude, claude));
        let (_home, env) = user("provider = 'ollama:qwen3-vl:4b'\nlive_provider = 'claude-code:claude-haiku-5-5'");
        let config = settled(&Choice::default(), &env);
        assert_eq!(config.provider, "ollama:qwen3-vl:4b");
        assert_eq!(config.live_provider, "claude-code:claude-haiku-5-5");
    }

    #[test]
    fn the_voice_chosen_here_is_the_one_of_live_too() {
        let (_home, env) = user("local_stt = 'cohere:transcribe-2-nano'\nstt_language = 'es'");
        let claude = model("claude-code:claude-opus-5-6");
        let config = settled(&claude, &env);
        assert_eq!(
            (&*config.local_stt, &*config.stt_language),
            ("cohere:transcribe-2-nano", "es")
        );
        let choice = Choice {
            speech: Some("parakeet:v3".into()),
            language: "en".into(),
            ..claude
        };
        let config = settled(&choice, &env);
        assert_eq!((&*config.stt, &*config.local_stt), ("parakeet:v3", "parakeet:v3"));
        assert_eq!(config.stt_language, "en");
    }

    #[test]
    fn what_is_wrong_with_the_file_is_told() {
        let (_home, env) = user("provider = 7");
        let why = Choice::default().config(&env).unwrap_err();
        assert!(why.contains("config.toml") && why.contains("provider"), "{why}");
    }
}
