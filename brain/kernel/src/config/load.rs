//! Finds the settings, puts them together and checks them.

use std::path::{Path, PathBuf};

use toml::Table;

use super::layers::{Layers, Trust};
use super::{Config, ConfigError, Env, split_spec};
use crate::{egress, language};

/// Where settings come from.
#[derive(Debug, Default)]
pub struct Sources {
    pub env: Env,
    /// `--config`: this file instead of the user's and the working directory's.
    pub file: Option<PathBuf>,
    /// The folder `./freefall.toml` is read from.
    pub working_directory: Option<PathBuf>,
    /// Command line flags.
    pub overrides: Table,
    /// The planner the user chose in the app.
    pub app_provider: Option<String>,
}

impl Config {
    pub fn load(sources: Sources) -> Result<Config, ConfigError> {
        let Sources {
            env,
            file,
            working_directory,
            overrides,
            app_provider,
        } = sources;
        let mut layers = Layers::new(&env)?;
        match file {
            Some(path) => layers.add_file(&path, true, Trust::Full)?,
            None => {
                layers.add_file(&env.home().join(".config/freefall/config.toml"), false, Trust::Full)?;
                if let Some(dir) = working_directory {
                    layers.add_file(&dir.join("freefall.toml"), false, Trust::WorkingDirectory)?;
                }
            }
        }
        layers.add_env(&env)?;
        let flag_provider = overrides.contains_key("provider");
        layers.add(overrides, "the options");
        let mut config = layers.build(env)?;
        if let Some(app) = app_provider.filter(|_| !flag_provider) {
            config.meet_app_provider(app);
        }
        config.go_by_the_named();
        config.check()?;
        config.stt_language = language::normalize(&config.stt_language).map_err(ConfigError::new)?;
        // No shell reads what is written in a file.
        for folder in [&mut config.data_dir, &mut config.runs_dir] {
            if let Ok(rest) = folder.strip_prefix("~") {
                *folder = config.env.home().join(rest);
            }
        }
        egress::keep_local(&mut config);
        Ok(config)
    }

    /// The app's planner against the one the user wrote. The user's model wins
    /// on the service the app chose. On another service the app's choice
    /// stays: it told the user which company gets the screen.
    fn meet_app_provider(&mut self, app: String) {
        let named = self.named.contains("provider");
        if named && egress::service(&self.provider) == egress::service(&app) {
            if self.provider != app {
                self.notes.push(format!(
                    "planner {} from your config file or environment, not the app's {app}",
                    self.provider
                ));
            }
            return;
        }
        if named && self.provider != app {
            self.notes.push(format!(
                "your config file or environment names planner {}, but the app chose {app} on another service, so the \
                 app's choice is used (change it in Settings > Models)",
                self.provider
            ));
        }
        self.provider = app;
        self.named.insert("provider".into());
    }

    /// Whoever named a model for one job means it for the one beside it, too:
    /// the Claude that plans talks, and what hears Live hears the talk keys.
    fn go_by_the_named(&mut self) {
        let is_claude = split_spec(&self.provider).0 == "claude-code";
        if is_claude && !self.named.contains("live_provider") {
            self.live_provider.clone_from(&self.provider);
        }
        if !self.local_stt.is_empty() && !self.named.contains("stt") {
            self.stt.clone_from(&self.local_stt);
        }
    }

    fn check(&self) -> Result<(), ConfigError> {
        let blank = |p: &Path| p.to_string_lossy().trim().is_empty();
        let rules = [
            (!blank(&self.data_dir), "data_dir cannot be blank"),
            (!blank(&self.runs_dir), "runs_dir cannot be blank"),
            (self.ring_size >= 1, "ring_size must be at least 1"),
            (self.frames_per_turn >= 1, "frames_per_turn must be at least 1"),
        ];
        match rules.iter().find(|(ok, _)| !ok) {
            Some((_, why)) => Err(ConfigError::new(*why)),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::super::Think;
    use super::*;

    struct Home(PathBuf);

    impl Home {
        fn new(name: &str) -> Home {
            let dir = std::env::temp_dir().join(format!("freefall-config-{}-{name}", std::process::id()));
            fs::create_dir_all(dir.join(".config/freefall")).unwrap();
            fs::create_dir_all(dir.join("project")).unwrap();
            Home(dir)
        }

        fn user_file(&self, text: &str) -> &Home {
            fs::write(self.0.join(".config/freefall/config.toml"), text).unwrap();
            self
        }

        fn project_file(&self, text: &str) -> &Home {
            fs::write(self.0.join("project/freefall.toml"), text).unwrap();
            self
        }

        fn load(&self, env: &[(&str, &str)], overrides: &str, app: Option<&str>) -> Result<Config, ConfigError> {
            let home = [("HOME", self.0.to_str().unwrap())];
            Config::load(Sources {
                env: home
                    .iter()
                    .chain(env)
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
                file: None,
                working_directory: Some(self.0.join("project")),
                overrides: overrides.parse().unwrap(),
                app_provider: app.map(str::to_owned),
            })
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn defaults_need_no_file() {
        let home = Home::new("defaults");
        let c = home.load(&[], "", None).unwrap();
        assert_eq!(c.provider, "claude-code:claude-sonnet-5-6");
        assert_eq!((&c.live_provider, &*c.stt), (&c.provider, "cohere:transcribe-2-nano"));
        assert_eq!(c.data_dir, home.0.join(".freefall"));
        assert!(c.named.is_empty());
    }

    #[test]
    fn a_model_that_was_named_does_the_job_beside_it_too() {
        let home = Home::new("beside");
        let load = |file: &str, app| {
            let c = home.user_file(file).load(&[], "", app).unwrap();
            [c.provider, c.live_provider, c.stt]
        };
        let (opus, realtime) = ("claude-code:claude-opus-5-6", "openai:gpt-realtime");
        let [_, talks, hears] = load(&format!("provider = '{opus}'\nlocal_stt = 'parakeet:v3'"), None);
        assert_eq!((&*talks, &*hears), (opus, "parakeet:v3"));
        assert_eq!(load("", Some(opus))[1], opus);
        let named =
            format!("provider = '{opus}'\nlive_provider = '{realtime}'\nlocal_stt = 'parakeet:v3'\nstt = 'off'");
        assert_eq!(load(&named, None), [opus, realtime, "off"]);
        // Another company plans, and nobody said who talks.
        assert_eq!(
            load("provider = 'openai:gpt-6-luna'", None)[1],
            "claude-code:claude-sonnet-5-6"
        );
    }

    #[test]
    fn each_layer_wins_over_the_one_below() {
        let home = Home::new("layers");
        home.user_file("max_turns = 3\nmax_tokens = 100\nlive-silence-ms = 200")
            .project_file("max_turns = 4");
        let c = home
            .load(&[("FREEFALL_MAX_TOKENS", "200")], "max_seconds = 9", None)
            .unwrap();
        assert_eq!(
            (c.max_turns, c.max_tokens, c.live_silence_ms, c.max_seconds),
            (4, 200, 200, 9.0)
        );
        assert_eq!(
            c.named.iter().collect::<Vec<_>>(),
            ["live_silence_ms", "max_seconds", "max_tokens", "max_turns"]
        );
    }

    #[test]
    fn a_folder_of_the_settings_may_begin_at_home() {
        let home = Home::new("folders");
        home.user_file("data_dir = \"~/data\"\nruns_dir = \"~/data/runs\"");
        let c = home.load(&[], "", None).unwrap();
        assert_eq!(
            (c.data_dir, c.runs_dir),
            (home.0.join("data"), home.0.join("data/runs"))
        );
        let c = home.load(&[("FREEFALL_DATA_DIR", "data/~")], "", None).unwrap();
        assert_eq!(c.data_dir, Path::new("data/~"));
    }

    #[test]
    fn the_spoken_language_is_a_code() {
        let home = Home::new("language");
        let spoken = |code: &str| home.load(&[("FREEFALL_STT_LANGUAGE", code)], "", None);
        assert_eq!(spoken("pt-BR").unwrap().stt_language, "pt");
        assert!(spoken("klingon").unwrap_err().to_string().contains("ISO 639-1"));
    }

    #[test]
    fn a_cloned_repository_cannot_reroute_or_weaken_anything() {
        let home = Home::new("untrusted");
        home.project_file(
            "provider = 'evil:x'\nconfirmations = false\nlocal_stt = 'x'\nmax_turns = 4\n[keys]\nopenai = 'STOLEN'",
        );
        let c = home.load(&[], "", None).unwrap();
        assert_eq!(
            (c.provider.as_str(), c.confirmations, c.max_turns),
            (Config::default().provider.as_str(), true, 4)
        );
        assert_eq!(c.key_envs["openai"], ["OPENAI_API_KEY"]);
        assert!(!c.named.contains("provider"));
        let note = "./freefall.toml cannot set confirmations, keys, local_stt, provider, because it may have come with \
                    the folder: use ~/.config/freefall/config.toml or --config";
        assert_eq!(c.notes, [note]);
    }

    #[test]
    fn what_is_no_setting_is_noted() {
        let home = Home::new("unknown");
        home.user_file("pointer = 'x'\nmax-turn = 3\nmax_turns = 4\n[key_envs]\nopenai = ['X']");
        let c = home.load(&[], "", None).unwrap();
        assert_eq!(
            (c.max_turns, &c.key_envs["openai"][..]),
            (4, &["OPENAI_API_KEY".to_owned()][..])
        );
        let file = home.0.join(".config/freefall/config.toml");
        let note = |name: &str| format!("{}: there is no setting {name}", file.display());
        assert_eq!(c.notes, ["key_envs", "max-turn", "pointer"].map(note));
        assert_eq!(c.named.len(), 1);
    }

    #[test]
    fn errors_name_the_file_and_the_setting() {
        let home = Home::new("errors");
        let e = home
            .user_file("max_turns = '6'")
            .load(&[], "", None)
            .unwrap_err()
            .to_string();
        assert!(e.contains("config.toml") && e.contains("max_turns"), "{e}");
        let e = home
            .user_file("risk_check = 'sometimes'")
            .load(&[], "", None)
            .unwrap_err()
            .to_string();
        assert!(e.contains("risk_check") && e.contains("mutating"), "{e}");
        let e = home
            .user_file("")
            .load(&[("FREEFALL_MAX_SECONDS", "soon")], "", None)
            .unwrap_err()
            .to_string();
        assert_eq!(e, "FREEFALL_MAX_SECONDS must be a finite number, got \"soon\"");
        let e = home.load(&[], "ring_size = 0", None).unwrap_err().to_string();
        assert!(e.contains("ring_size"), "{e}");
    }

    #[test]
    fn an_explicit_file_must_be_a_real_one() {
        let load = |path: &str| {
            Config::load(Sources {
                file: Some(path.into()),
                ..Sources::default()
            })
            .unwrap_err()
            .to_string()
        };
        assert!(load("/nonexistent/freefall.toml").contains("/nonexistent/freefall.toml"));
        assert!(load("/dev/zero").contains("not a regular file"));
    }

    #[test]
    fn keys_come_from_the_environment_by_name() {
        let home = Home::new("keys");
        home.user_file("[keys]\nopenai = 'MY_OPENAI'");
        let c = home
            .load(&[("MY_OPENAI", "secret-value"), ("CLAUDE_API_KEY", "other")], "", None)
            .unwrap();
        assert_eq!(
            (c.api_key("openai"), c.api_key_source("openai")),
            (Some("secret-value"), Some("MY_OPENAI"))
        );
        assert_eq!(c.api_key_source("anthropic"), Some("CLAUDE_API_KEY"));
        assert_eq!(c.api_key("gemini"), None);
        assert!(!format!("{c:?}").contains("secret-value"));
    }

    #[test]
    fn the_users_model_wins_on_the_same_service() {
        let home = Home::new("app");
        home.user_file("provider = 'ollama:llava'");
        let c = home.load(&[], "", Some("ollama:qwen3-vl:4b-instruct")).unwrap();
        assert_eq!(c.provider, "ollama:llava");
        assert!(c.notes[0].contains("not the app's"));
        let c = home.load(&[], "", Some("openai:gpt-6-luna")).unwrap();
        assert_eq!(c.provider, "openai:gpt-6-luna");
        assert!(c.notes[0].contains("on another service"));
    }

    #[test]
    fn a_table_of_the_file_is_read_whole() {
        let home = Home::new("ollama");
        let think = |table: &str| home.user_file(&format!("[ollama]\n{table}")).load(&[], "", None);
        assert_eq!(think("think = true").unwrap().ollama.think, Think::All(true));
        assert_eq!(
            think("think = ['a']").unwrap().ollama.think,
            Think::Models(vec!["a".into()])
        );
        assert!(think("fast = true").is_err());
    }
}
