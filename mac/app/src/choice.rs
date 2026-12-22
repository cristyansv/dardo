//! The settings of the brain: what the user chose here, their own file, and
//! the keys they saved.

use std::collections::{BTreeMap, BTreeSet};

use freefall_kernel::config::{Env, Sources, key_vendor};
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
    /// To find a model that works, because nobody chose any.
    Model(Config),
    Nothing {
        config: Config,
        /// What it does in another way than the settings say, and why.
        remarks: Vec<String>,
    },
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
        let is_chosen = config.named.contains("provider");
        let keys: Vec<String> = match is_chosen {
            true => used(&config).into_iter().filter(|name| unread.contains(name)).collect(),
            // Any of them may be the one to a model that works.
            false => unread.iter().cloned().collect(),
        };
        if !keys.is_empty() {
            return Ok(Next::Keys(keys));
        }
        if !is_chosen {
            return Ok(Next::Model(config));
        }
        let missing = keyless::leave_out(&mut config);
        let kept = config.kept_local.iter().chain(&config.provider_note);
        let remarks = kept.cloned().chain(missing).collect();
        Ok(Next::Nothing { config, remarks })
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

/// The names that the keys of these settings can have.
fn used(config: &Config) -> BTreeSet<String> {
    let models = [
        &config.provider,
        &config.decider,
        &config.stt,
        &config.live_provider,
        &config.grounder,
    ];
    let vendors = models.into_iter().filter_map(|model| key_vendor(model));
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

    fn settled(choice: &Choice, env: &Env) -> (Config, Vec<String>) {
        match choice.next(env, &BTreeSet::new()) {
            Ok(Next::Nothing { config, remarks }) => (config, remarks),
            Ok(Next::Keys(names)) => panic!("asks for {names:?}"),
            Ok(Next::Model(_)) => panic!("asks for a model"),
            Err(why) => panic!("{why}"),
        }
    }

    #[test]
    fn claude_code_needs_no_key_and_does_what_it_can_alone() {
        let (_home, env) = user("");
        let (config, remarks) = settled(&model("claude-code:claude-opus-5-6"), &env);
        assert_eq!(config.provider, "claude-code:claude-opus-5-6");
        assert_eq!(config.live_provider, config.provider);
        assert_eq!((&*config.decider, &*config.stt), ("local", "off"));
        assert_eq!(remarks.len(), 3, "{remarks:?}");
    }

    #[test]
    fn only_the_keys_that_are_used_are_read() {
        let (_home, env) = user("");
        let saved = names(&["DEEPSEEK_API_KEY", "OPENAI_API_KEY"]);
        let mut choice = model("claude-code:claude-opus-5-6");
        // It checks what is risky, and writes down what the user says.
        let Ok(Next::Keys(wanted)) = choice.next(&env, &saved) else {
            panic!("it uses one of them");
        };
        assert_eq!(wanted, ["OPENAI_API_KEY"]);
        choice.keys.insert("OPENAI_API_KEY".into(), "k".into());
        let (config, remarks) = settled(&choice, &env);
        assert_eq!(config.decider, Config::default().decider);
        assert_eq!(config.api_key("openai"), Some("k"));
        assert_eq!(remarks.len(), 1, "only Live is another: {remarks:?}");
        let rest = names(&["DEEPSEEK_API_KEY"]);
        assert!(matches!(choice.next(&env, &rest), Ok(Next::Nothing { .. })));
    }

    #[test]
    fn when_nobody_chose_a_model_every_key_may_be_to_one() {
        let (_home, env) = user("");
        let choice = Choice::default();
        let saved = names(&["DEEPSEEK_API_KEY", "GEMINI_API_KEY"]);
        assert!(matches!(choice.next(&env, &saved), Ok(Next::Keys(names)) if names.len() == 2));
        assert!(matches!(choice.next(&env, &BTreeSet::new()), Ok(Next::Model(_))));
        let (_home, env) = user("provider = 'ollama:qwen3-vl:4b'");
        assert_eq!(settled(&choice, &env).0.provider, "ollama:qwen3-vl:4b");
    }

    #[test]
    fn the_voice_chosen_here_is_the_one_of_live_too() {
        let (_home, env) = user("local_stt = 'cohere:transcribe-2-nano'\nstt_language = 'es'");
        let claude = model("claude-code:claude-opus-5-6");
        let (config, _) = settled(&claude, &env);
        assert_eq!(
            (&*config.local_stt, &*config.stt_language),
            ("cohere:transcribe-2-nano", "es")
        );
        let choice = Choice {
            speech: Some("parakeet:v3".into()),
            language: "en".into(),
            ..claude
        };
        let (config, _) = settled(&choice, &env);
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
