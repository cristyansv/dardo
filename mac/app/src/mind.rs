//! The brain for what the user chose. When they choose something else, it is
//! another one.

use std::future::pending;
use std::rc::Rc;

use freefall_kernel::Config;
use freefall_kernel::config::{Env, Words};
use freefall_kernel::online::Online;
use freefall_kernel::phrases::Phrases;

use crate::choice::Choice;
use crate::ports::{Brain, Brains};
use crate::settings::Settings;

pub struct Mind {
    brains: Rc<dyn Brains>,
    env: Env,
    choice: Choice,
    /// Where every brain tells what the user says.
    pub phrases: Phrases,
    /// The names of the apps on this Mac, for every brain.
    pub apps: Words,
    /// And of what was open when they last began to talk.
    pub open: Words,
    /// Whether there is internet: every brain waits for it.
    pub online: Online,
    /// Every brain has them, and they change while it runs.
    words: Words,
    /// What they were in the settings.
    chosen: Vec<String>,
    /// Nothing is left to do for this choice.
    is_done: bool,
}

/// What thinks now.
pub struct Thinker {
    /// An error is why it cannot with these settings.
    pub brain: Result<Rc<dyn Brain>, String>,
    pub config: Rc<Config>,
}

impl Mind {
    pub fn new(brains: Rc<dyn Brains>, env: Env) -> Mind {
        Mind {
            brains,
            env,
            choice: Choice::default(),
            phrases: Phrases::default(),
            apps: Words::default(),
            open: Words::default(),
            online: Online::default(),
            words: Words::default(),
            chosen: vec![],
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

    /// From the start, whatever came of it before.
    pub fn again(&mut self) {
        self.is_done = false;
    }

    /// Waits until there has to be another one. An error is what is wrong with
    /// the user's own settings file.
    pub async fn next(&mut self) -> Result<Thinker, String> {
        if self.is_done {
            return pending().await;
        }
        self.is_done = true;
        let mut config = self.choice.config(&self.env)?;
        config.words = self.words.clone();
        config.phrases = self.phrases.clone();
        config.apps = self.apps.clone();
        config.open = self.open.clone();
        config.online = self.online.clone();
        let config = Rc::new(config);
        Ok(Thinker {
            brain: self.brains.start(config.clone()),
            config,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakeBrains, home, is_waiting, soon};

    const CLAUDE: &str = "claude-code:claude-opus-5-6";
    const OLLAMA: &str = "ollama:qwen3-vl:4b";

    struct World {
        mind: Mind,
        brains: Rc<FakeBrains>,
        settings: Settings,
        _home: tempfile::TempDir,
    }

    impl World {
        fn new() -> World {
            let (home, env) = home(&[]);
            let brains = Rc::new(FakeBrains::default());
            World {
                mind: Mind::new(brains.clone(), env),
                brains,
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
        let mut world = World::new();
        world.choose(Some(CLAUDE));
        assert_eq!(world.thinks().await.provider, CLAUDE);
        world.choose(Some(CLAUDE));
        assert!(is_waiting(world.mind.next()).await, "it is there");
        world.choose(Some(OLLAMA));
        assert_eq!(world.thinks().await.provider, OLLAMA);
        world.choose(None);
        assert_eq!(world.thinks().await.provider, Config::default().provider);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_new_word_needs_no_other_brain() {
        let mut world = World::new();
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
    async fn it_says_why_there_is_none_and_tries_again() {
        let mut world = World::new();
        world.brains.break_with(Some("no room"));
        world.choose(Some(CLAUDE));
        assert_eq!(world.thinker().await.brain.err().as_deref(), Some("no room"));
        assert!(is_waiting(world.mind.next()).await, "nothing changes by itself");
        world.brains.break_with(None);
        world.mind.again();
        assert_eq!(world.thinks().await.provider, CLAUDE);
    }
}
