//! The brain for what the user chose. When they choose something else, it is
//! another one.

use std::collections::{BTreeMap, BTreeSet};
use std::future::pending;
use std::rc::Rc;
use std::sync::Arc;

use freefall_kernel::Config;
use freefall_kernel::config::{Env, Words};
use freefall_kernel::job::off_thread;
use futures_util::FutureExt;
use futures_util::future::LocalBoxFuture;

use crate::choice::{Choice, Next};
use crate::ports::{Brain, Brains, Secrets};
use crate::settings::Settings;

pub struct Mind {
    brains: Rc<dyn Brains>,
    secrets: Arc<dyn Secrets>,
    env: Env,
    /// Its keys are the ones that were read.
    choice: Choice,
    /// Every brain has them, and they change while it runs.
    words: Words,
    /// What they were in the settings.
    chosen: Vec<String>,
    /// The names of the keys that are saved and nobody has read.
    unread: BTreeSet<String>,
    /// Why the others could not be read.
    refused: BTreeMap<String, String>,
    reading: Option<LocalBoxFuture<'static, Read>>,
    /// Nothing is left to do for this choice.
    is_done: bool,
}

type Read = Vec<(String, Result<Option<String>, String>)>;

/// What thinks now.
pub struct Thinker {
    /// An error is why it cannot with these settings.
    pub brain: Result<Rc<dyn Brain>, String>,
    pub config: Rc<Config>,
}

impl Mind {
    /// `saved`: the names of the keys that the user saved.
    pub fn new(brains: Rc<dyn Brains>, secrets: Arc<dyn Secrets>, env: Env, saved: BTreeSet<String>) -> Mind {
        Mind {
            brains,
            secrets,
            env,
            choice: Choice::default(),
            words: Words::default(),
            chosen: vec![],
            unread: saved,
            refused: BTreeMap::new(),
            reading: None,
            is_done: false,
        }
    }

    /// The user's words, when they told the brain of one since the last choice.
    pub fn learned(&self) -> Option<Vec<String>> {
        let words = self.words.list();
        (words != self.chosen).then_some(words)
    }

    pub fn choose(&mut self, settings: &Settings) {
        self.chosen.clone_from(&settings.words);
        self.words.set(settings.words.clone());
        let choice = &mut self.choice;
        let is_same =
            settings.model == choice.model && settings.speech == choice.speech && settings.language == choice.language;
        if !is_same {
            choice.model.clone_from(&settings.model);
            choice.speech.clone_from(&settings.speech);
            choice.language.clone_from(&settings.language);
            self.again();
        }
    }

    /// The user saved this key, or deleted it.
    pub fn key(&mut self, name: &str, key: Option<String>) {
        self.unread.remove(name);
        self.refused.remove(name);
        match key {
            Some(key) => self.choice.keys.insert(name.to_owned(), key),
            None => self.choice.keys.remove(name),
        };
        self.again();
    }

    /// From the start, whatever came of it before.
    pub fn again(&mut self) {
        self.reading = None;
        self.is_done = false;
    }

    /// Waits until there has to be another one. An error is what is wrong with
    /// the user's own settings file.
    pub async fn next(&mut self) -> Result<Thinker, String> {
        while !self.is_done {
            if let Some(reading) = &mut self.reading {
                let keys = reading.await;
                self.reading = None;
                self.take(keys);
            }
            let done = match self.choice.next(&self.env, &self.unread) {
                Ok(Next::Keys(names)) => {
                    self.reading = Some(read(self.secrets.clone(), names).boxed_local());
                    continue;
                }
                Ok(Next::Nothing(config)) => Ok(self.start(*config)),
                Err(why) => Err(why),
            };
            self.is_done = true;
            return done;
        }
        pending().await
    }

    fn start(&self, mut config: Config) -> Thinker {
        config.notes.extend(self.refused.values().cloned());
        config.words = self.words.clone();
        let config = Rc::new(config);
        Thinker {
            brain: self.brains.start(config.clone()),
            config,
        }
    }

    fn take(&mut self, keys: Read) {
        for (name, key) in keys {
            self.unread.remove(&name);
            match key {
                Ok(Some(key)) => {
                    self.choice.keys.insert(name, key);
                }
                // Somebody else deleted it.
                Ok(None) => {}
                Err(why) => {
                    let remark = format!("macOS does not give Freefall the saved {name}: {why}");
                    self.refused.insert(name, remark);
                }
            }
        }
    }
}

/// macOS may ask the user whether Freefall can have them.
async fn read(secrets: Arc<dyn Secrets>, names: Vec<String>) -> Read {
    off_thread(move || {
        let with_key = |name: String| {
            let key = secrets.get(&name);
            (name, key)
        };
        names.into_iter().map(with_key).collect()
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakeBrains, FakeSecrets, home, is_waiting, soon};

    const CLAUDE: &str = "claude-code:claude-opus-5-6";
    const GEMINI: &str = "gemini:gemini-3.1-flash-lite";

    struct World {
        mind: Mind,
        brains: Rc<FakeBrains>,
        secrets: Arc<FakeSecrets>,
        settings: Settings,
        _home: tempfile::TempDir,
    }

    impl World {
        fn new(keys: &[(&str, &str)]) -> World {
            let (home, env) = home(&[]);
            let brains = Rc::new(FakeBrains::default());
            let secrets = Arc::new(FakeSecrets::holding(keys));
            let saved = secrets.names().into_iter().collect();
            World {
                mind: Mind::new(brains.clone(), secrets.clone(), env, saved),
                brains,
                secrets,
                settings: Settings::default(),
                _home: home,
            }
        }

        fn choose(&mut self, model: Option<&str>) {
            self.settings.model = model.map(String::from);
            self.mind.choose(&self.settings);
        }

        async fn thinker(&mut self) -> Thinker {
            soon(self.mind.next()).await.expect("the file is fine")
        }

        async fn thinks(&mut self) -> Rc<Config> {
            let thinker = self.thinker().await;
            assert_eq!(thinker.brain.err(), None);
            thinker.config
        }
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn it_starts_with_what_the_user_chose_and_once() {
        let mut world = World::new(&[("OPENROUTER_API_KEY", "k")]);
        world.choose(Some(CLAUDE));
        assert_eq!(world.thinks().await.provider, CLAUDE);
        assert!(world.secrets.read().is_empty(), "nothing needs that key");
        world.choose(Some(CLAUDE));
        assert!(is_waiting(world.mind.next()).await, "it is there");
        world.choose(Some(GEMINI));
        assert_eq!(world.thinks().await.provider, GEMINI);
        world.choose(None);
        assert_eq!(world.thinks().await.provider, Config::default().provider);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_new_word_needs_no_other_brain() {
        let mut world = World::new(&[]);
        world.settings.words = vec!["STAGE".into()];
        world.choose(Some(CLAUDE));
        let config = world.thinks().await;
        assert_eq!(config.words.list(), ["STAGE"]);
        world.settings.words.push("Supabase".into());
        world.choose(Some(CLAUDE));
        assert!(is_waiting(world.mind.next()).await, "the same one goes on");
        assert_eq!(config.words.list(), ["STAGE", "Supabase"]);
        assert_eq!(world.mind.learned(), None);
        config.words.learn("STAGE", false).unwrap();
        assert_eq!(world.mind.learned().unwrap(), ["Supabase"]);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn it_has_the_key_that_the_user_just_gave() {
        let mut world = World::new(&[("GEMINI_API_KEY", "old")]);
        world.choose(Some(GEMINI));
        assert_eq!(world.thinks().await.api_key("gemini"), Some("old"));
        world.mind.key("GEMINI_API_KEY", Some("new".into()));
        assert_eq!(world.thinks().await.api_key("gemini"), Some("new"));
        world.mind.key("GEMINI_API_KEY", None);
        assert_eq!(world.thinks().await.api_key("gemini"), None);
        assert_eq!(
            world.secrets.read(),
            ["GEMINI_API_KEY"],
            "macOS asks the user once at most"
        );
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_key_that_macos_keeps_is_noted() {
        let mut world = World::new(&[("GEMINI_API_KEY", "k")]);
        world.secrets.refuse("the user said no");
        world.choose(Some(GEMINI));
        let thinker = world.thinker().await;
        assert_eq!(thinker.config.api_key("gemini"), None);
        let notes = &thinker.config.notes;
        assert!(notes.iter().any(|note| note.contains("the user said no")), "{notes:?}");
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn it_says_why_there_is_none_and_tries_again() {
        let mut world = World::new(&[]);
        world.brains.break_with(Some("no room"));
        world.choose(Some(CLAUDE));
        assert_eq!(world.thinker().await.brain.err().as_deref(), Some("no room"));
        assert!(is_waiting(world.mind.next()).await, "nothing changes by itself");
        world.brains.break_with(None);
        world.mind.again();
        assert_eq!(world.thinks().await.provider, CLAUDE);
    }

    #[tokio::test(flavor = "local")]
    async fn another_choice_does_not_wait_for_the_one_before() {
        let mut world = World::new(&[("GEMINI_API_KEY", "k")]);
        let secrets = world.secrets.clone();
        let _question = secrets.ask();
        world.choose(Some(GEMINI));
        assert!(is_waiting(world.mind.next()).await);
        world.choose(Some(CLAUDE));
        assert_eq!(world.thinks().await.provider, CLAUDE);
    }
}
