//! The brain for what the user chose. When they choose something else, it is
//! another one.

use std::collections::{BTreeMap, BTreeSet};
use std::future::pending;
use std::rc::Rc;
use std::sync::Arc;

use freefall_kernel::Config;
use freefall_kernel::config::Env;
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
    /// The best model that works here, for whoever has not chosen any.
    found: Option<String>,
    /// The names of the keys that are saved and nobody has read.
    unread: BTreeSet<String>,
    /// Why the others could not be read.
    refused: BTreeMap<String, String>,
    step: Option<LocalBoxFuture<'static, Step>>,
    /// Nothing is left to do for this choice.
    is_done: bool,
}

type Read = Vec<(String, Result<Option<String>, String>)>;

enum Step {
    Read(Read),
    Found(String),
}

/// What thinks now.
pub struct Thinker {
    /// An error is why it cannot with these settings.
    pub brain: Result<Rc<dyn Brain>, String>,
    pub config: Rc<Config>,
    /// What it does in another way than the settings say, and why.
    pub remarks: Vec<String>,
}

impl Mind {
    /// `saved`: the names of the keys that the user saved.
    pub fn new(brains: Rc<dyn Brains>, secrets: Arc<dyn Secrets>, env: Env, saved: BTreeSet<String>) -> Mind {
        Mind {
            brains,
            secrets,
            env,
            choice: Choice::default(),
            found: None,
            unread: saved,
            refused: BTreeMap::new(),
            step: None,
            is_done: false,
        }
    }

    pub fn choose(&mut self, settings: &Settings) {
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
        self.found = None;
        self.again();
    }

    /// From the start, whatever came of it before.
    pub fn again(&mut self) {
        self.step = None;
        self.is_done = false;
    }

    /// Waits until there has to be another one. An error is what is wrong with
    /// the user's own settings file.
    pub async fn next(&mut self) -> Result<Thinker, String> {
        while !self.is_done {
            if let Some(step) = &mut self.step {
                let step = step.await;
                self.step = None;
                match step {
                    Step::Read(keys) => self.take(keys),
                    Step::Found(model) => self.found = Some(model),
                }
            }
            let choice = Choice {
                model: self.choice.model.clone().or_else(|| self.found.clone()),
                ..self.choice.clone()
            };
            let done = match choice.next(&self.env, &self.unread) {
                Ok(Next::Keys(names)) => {
                    self.step = Some(read(self.secrets.clone(), names).map(Step::Read).boxed_local());
                    continue;
                }
                Ok(Next::Model(config)) => {
                    let search = self.brains.first_model(Rc::new(config));
                    self.step = Some(search.map(Step::Found).boxed_local());
                    continue;
                }
                Ok(Next::Nothing { config, remarks }) => Ok(self.start(config, remarks)),
                Err(why) => Err(why),
            };
            self.is_done = true;
            return done;
        }
        pending().await
    }

    fn start(&self, config: Config, mut remarks: Vec<String>) -> Thinker {
        let config = Rc::new(config);
        remarks.extend(self.refused.values().cloned());
        Thinker {
            brain: self.brains.start(config.clone()),
            config,
            remarks,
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
        assert_eq!(world.brains.searches(), 0);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn it_finds_a_model_for_whoever_chose_none() {
        let mut world = World::new(&[("GEMINI_API_KEY", "k")]);
        world.brains.finds(GEMINI);
        let config = world.thinks().await;
        assert_eq!((&*config.provider, config.api_key("gemini")), (GEMINI, Some("k")));
        world.choose(None);
        assert!(is_waiting(world.mind.next()).await);
        world.choose(Some(CLAUDE));
        world.thinks().await;
        world.choose(None);
        assert_eq!(world.thinks().await.provider, GEMINI);
        assert_eq!(world.brains.searches(), 1, "it knows that already");
        world.mind.key("OPENAI_API_KEY", Some("new".into()));
        world.thinks().await;
        assert_eq!(world.brains.searches(), 2, "there may be a better one now");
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
    async fn a_key_that_macos_keeps_is_a_remark() {
        let mut world = World::new(&[("GEMINI_API_KEY", "k")]);
        world.secrets.refuse("the user said no");
        world.choose(Some(GEMINI));
        let thinker = world.thinker().await;
        assert_eq!(thinker.config.api_key("gemini"), None);
        let told = thinker.remarks.iter().any(|remark| remark.contains("the user said no"));
        assert!(told, "{:?}", thinker.remarks);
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

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn another_choice_does_not_wait_for_the_one_before() {
        let mut world = World::new(&[]);
        assert!(is_waiting(world.mind.next()).await);
        world.choose(Some(CLAUDE));
        assert_eq!(world.thinks().await.provider, CLAUDE);
    }
}
