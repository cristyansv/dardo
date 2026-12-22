//! The settings of the brain: what the user chose here, their own file, and
//! the keys they saved.

use std::collections::{BTreeMap, BTreeSet};

use freefall_kernel::config::{Env, Sources, key_vendor};
use freefall_kernel::egress::gets_words;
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
    /// The keys, by name.
    pub keys: BTreeMap<String, String>,
}

/// What comes before there are settings.
pub enum Next {
    /// To read these keys, which the user saved.
    Keys(Vec<String>),
    Nothing(Box<Config>),
}

impl Choice {
    /// `unread`: the names of the keys that are saved and nobody has read. An
    /// error is what is wrong with the user's file.
    pub fn next(&self, env: &Env, unread: &BTreeSet<String>) -> Result<Next, String> {
        let own = env.iter().map(|(name, value)| (name.to_owned(), value.to_owned()));
        let sources = Sources {
            env: own.chain(self.keys.clone()).collect(),
            overrides: self.voice(),
            app_provider: self.model.clone(),
            ..Sources::default()
        };
        let mut config = Config::load(sources).map_err(|why| why.to_string())?;
        let keys: Vec<String> = used(&config).into_iter().filter(|name| unread.contains(name)).collect();
        if !keys.is_empty() {
            return Ok(Next::Keys(keys));
        }
        keyless::leave_out(&mut config);
        Ok(Next::Nothing(Box::new(config)))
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

/// The names that the keys of these settings can have. macOS may ask the user
/// about each.
fn used(config: &Config) -> BTreeSet<String> {
    let live = &config.live_provider;
    // One that gets words finds places by itself.
    let grounder = Some(&config.grounder).filter(|_| !gets_words(live));
    let models = [&config.provider, &config.decider, &config.stt, live];
    let vendors = models.into_iter().chain(grounder).filter_map(|model| key_vendor(model));
    let names = vendors.filter_map(|vendor| config.key_envs.get(&vendor));
    names.flatten().cloned().collect()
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

    fn names(names: &[&str]) -> BTreeSet<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    fn settled(choice: &Choice, env: &Env) -> Config {
        match choice.next(env, &BTreeSet::new()) {
            Ok(Next::Nothing(config)) => *config,
            Ok(Next::Keys(names)) => panic!("asks for {names:?}"),
            Err(why) => panic!("{why}"),
        }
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
    fn only_the_keys_that_are_used_are_read() {
        let (_home, env) = user("");
        let saved = names(&["DEEPSEEK_API_KEY", "GEMINI_API_KEY", "OPENAI_API_KEY"]);
        let wanted = |choice: &Choice, env| match choice.next(env, &saved) {
            Ok(Next::Keys(names)) => names,
            _ => panic!("it uses one of them"),
        };
        // It checks what is risky.
        let mut choice = Choice::default();
        assert_eq!(wanted(&choice, &env), ["OPENAI_API_KEY"]);
        choice.keys.insert("OPENAI_API_KEY".into(), "k".into());
        let config = settled(&choice, &env);
        assert_eq!(config.decider, Config::default().decider);
        assert_eq!(config.api_key("openai"), Some("k"));
        assert!(config.notes.is_empty(), "{:?}", config.notes);
        let rest = names(&["DEEPSEEK_API_KEY", "GEMINI_API_KEY"]);
        assert!(matches!(choice.next(&env, &rest), Ok(Next::Nothing(_))));
        // This one has somebody else find places on the screen.
        let (_home, env) = user("live_provider = 'openai:gpt-realtime'");
        assert_eq!(wanted(&Choice::default(), &env), ["GEMINI_API_KEY", "OPENAI_API_KEY"]);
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
        let why = Choice::default().next(&env, &BTreeSet::new()).err().unwrap();
        assert!(why.contains("config.toml") && why.contains("provider"), "{why}");
    }
}
