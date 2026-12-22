//! Brains inside this program, and what they can think with.

use std::rc::Rc;
use std::sync::Arc;

use freefall_app::{Provider, Secrets, SpeechModel};
use freefall_http::Http;
use freefall_kernel::config::{Env, Sources};
use freefall_kernel::connection::Connection;
use freefall_kernel::{Config, Job};
use freefall_models::claude_process::ClaudeCode;
use freefall_models::servers::Found;
use freefall_models::{accounts, first_model, key_check, servers};
use freefall_speech::{MODELS, Store, find};
use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, join};

use crate::providers::{self, Facts};

/// The brain of the app listens on no port. The user's other programs find it
/// by this one.
const NO_PORT: u16 = 0;

pub struct Brains {
    env: Env,
    http: Http,
    keys: Arc<dyn Secrets>,
}

impl Brains {
    pub fn new(env: Env, keys: Arc<dyn Secrets>) -> Brains {
        let http = Http::new();
        Brains { env, http, keys }
    }

    /// What the user wrote in their own file, and nothing they chose here.
    fn settings(&self) -> Option<Config> {
        let sources = Sources {
            env: self.env.clone(),
            ..Sources::default()
        };
        Config::load(sources).ok()
    }
}

impl freefall_app::Brains for Brains {
    fn start(&self, config: Rc<Config>) -> Result<Rc<dyn freefall_app::Brain>, String> {
        let brain = freefall::start(config).map_err(|why| why.to_string())?;
        let brain = Rc::new(brain);
        let _others = Job::spawn(let_others_in(brain.clone()));
        Ok(Rc::new(Brain { brain, _others }))
    }

    fn first_model(&self, config: Rc<Config>) -> LocalBoxFuture<'static, String> {
        let http = self.http.clone();
        let find = async move {
            let plans = async { accounts::check(&config).await.plans() };
            let first = first_model::pick(&config, &http, plans).await;
            first.unwrap_or(first_model::CLAUDE.into())
        };
        find.boxed_local()
    }

    fn providers(&self, config: Rc<Config>) -> LocalBoxFuture<'static, Vec<Provider>> {
        let (http, keys) = (self.http.clone(), self.keys.names());
        let look = async move {
            let (accounts, ollama) = join(accounts::check(&config), ollama(&config, &http)).await;
            providers::all(&Facts {
                config: &config,
                keys: &keys,
                accounts: &accounts,
                ollama: &ollama,
            })
        };
        look.boxed_local()
    }

    fn try_key(&self, name: &str, key: &str) -> LocalBoxFuture<'static, Result<(), String>> {
        let (http, name, key) = (self.http.clone(), name.to_owned(), key.to_owned());
        let settings = self.settings();
        let ask = async move {
            // With a mistake in the user's file nobody knows where it goes.
            let Some(config) = settings else { return Ok(()) };
            let mut vendors = config.key_envs.iter();
            match vendors.find(|(_, names)| names.contains(&name)) {
                Some((vendor, _)) => key_check::check(vendor, &key, &config, &http).await,
                None => Ok(()),
            }
        };
        ask.boxed_local()
    }

    fn speech_models(&self) -> Vec<SpeechModel> {
        let store = Store::new(&self.env);
        let describe = |model: &freefall_speech::SpeechModel| SpeechModel {
            spec: model.spec.into(),
            name: model.title.into(),
            about: model.about.into(),
            megabytes: (model.bytes() / 1_000_000) as u32,
            is_here: store.has(model),
        };
        MODELS.iter().map(describe).collect()
    }

    fn download(&self, spec: &str, told: Box<dyn Fn(f64)>) -> LocalBoxFuture<'static, Result<(), String>> {
        let (http, store, model) = (self.http.clone(), Store::new(&self.env), find(spec));
        let fetch = async move {
            let model = model.map_err(|why| why.to_string())?;
            store.install(model, &http, told).await.map_err(|why| why.to_string())
        };
        fetch.boxed_local()
    }

    fn delete(&self, spec: &str) -> Result<(), String> {
        let model = find(spec).map_err(|why| why.to_string())?;
        Store::new(&self.env).remove(model).map_err(|why| why.to_string())
    }

    fn install_claude(&self) -> LocalBoxFuture<'static, Result<(), String>> {
        let claude = ClaudeCode::new(&self.env);
        async move { claude.install().await }.boxed_local()
    }

    fn sign_in_to_claude(&self) -> LocalBoxFuture<'static, Result<(), String>> {
        let claude = ClaudeCode::new(&self.env);
        async move { claude.sign_in().await }.boxed_local()
    }
}

async fn ollama(config: &Config, http: &Http) -> Found {
    let ollama = servers::of("ollama").expect("it is one of them");
    ollama.look(config, http).await
}

struct Brain {
    brain: Rc<freefall_server::Brain>,
    _others: Job<()>,
}

impl freefall_app::Brain for Brain {
    fn attend(&self, app: Connection) -> LocalBoxFuture<'static, Result<(), String>> {
        let brain = self.brain.clone();
        let attend = async move { brain.attend(app).await.map_err(str::to_owned) };
        attend.boxed_local()
    }
}

/// `freefall mcp` asks the session of the app. Without it the app does all the
/// rest.
async fn let_others_in(brain: Rc<freefall_server::Brain>) {
    match brain.open_control(NO_PORT).await {
        Ok(serve) => match serve.await {},
        Err(why) => eprintln!("other programs cannot use this app: {why}"),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::Duration;

    use freefall_app::testing::{FakeSecrets, home};
    use freefall_app::{Brains as _, Missing};
    use freefall_http::testing::{Answer, StubServer};
    use freefall_server::answering;
    use tempfile::TempDir;
    use tokio::time::{sleep, timeout};

    use super::*;

    /// The user, with these variables and nothing on their computer.
    fn brains(vars: &[(&str, &str)]) -> (TempDir, Brains) {
        // A real one could be anywhere.
        let nowhere = [("FREEFALL_CLAUDE_BIN", "/nowhere"), ("FREEFALL_CODEX_BIN", "/nowhere")];
        let (home, env) = home(&[&nowhere, vars].concat());
        (home, Brains::new(env, Arc::new(FakeSecrets::default())))
    }

    async fn until(mut is_so: impl AsyncFnMut() -> bool) {
        let look = async {
            while !is_so().await {
                sleep(Duration::from_millis(5)).await;
            }
        };
        timeout(Duration::from_secs(5), look).await.expect("it takes too long");
    }

    #[tokio::test(flavor = "local")]
    async fn other_programs_find_the_one_that_thinks_now() {
        let (home, brains) = brains(&[]);
        let config = Rc::new(Config {
            provider: "fake:demo".into(),
            env: brains.env.clone(),
            ..Config::default()
        });
        let first = brains.start(config.clone()).unwrap();
        until(async || answering(home.path()).await == [NO_PORT]).await;
        let second = brains.start(config).unwrap();
        sleep(Duration::from_millis(20)).await;
        drop(first);
        sleep(Duration::from_millis(20)).await;
        assert_eq!(answering(home.path()).await, [NO_PORT]);
        drop(second);
        until(async || answering(home.path()).await.is_empty()).await;
    }

    #[tokio::test]
    async fn a_key_is_tried_where_the_users_own_file_sends_it() {
        let server = StubServer::start([Answer::status(401, "{}")]);
        let (home, brains) = brains(&[]);
        assert_eq!(brains.try_key("NOBODYS_KEY", "k").await, Ok(()));
        let folder = home.path().join(".config/freefall");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("config.toml");
        fs::write(&file, format!("[base_urls]\nopenai = '{}'", server.url("/v1"))).unwrap();
        assert!(brains.try_key("OPENAI_API_KEY", "k").await.is_err());
        assert_eq!(server.requests()[0].header("authorization"), Some("Bearer k"));
        fs::write(&file, "provider = 7").unwrap();
        assert_eq!(
            brains.try_key("OPENAI_API_KEY", "k").await,
            Ok(()),
            "nobody knows where"
        );
    }

    #[test]
    fn speech_models_say_what_they_are_and_whether_they_are_here() {
        let (_home, brains) = brains(&[]);
        let models = brains.speech_models();
        assert_eq!(models.len(), MODELS.len());
        assert_eq!(
            (&*models[0].spec, models[0].megabytes),
            ("cohere:transcribe-2-nano", 481)
        );
        assert!(models.iter().all(|model| !model.is_here && !model.name.is_empty()));
        assert_eq!(brains.delete("parakeet:v3"), Ok(()), "it is not there");
        assert!(brains.delete("nobody:1").unwrap_err().contains("nobody:1"));
    }

    #[tokio::test]
    async fn without_anything_there_is_claude_code_to_get() {
        let nobody = StubServer::start([]).url("/v1");
        let (_home, brains) = brains(&[("FREEFALL_OLLAMA_BASE_URL", &nobody)]);
        let config = Rc::new(brains.settings().unwrap());
        assert_eq!(brains.first_model(config.clone()).await, "claude-code:claude-opus-5-6");
        let providers = brains.providers(config).await;
        assert!(providers.iter().all(|one| one.problem.is_some()), "{providers:?}");
        assert_eq!(providers[0].missing, Some(Missing::Program));
        assert!(brains.sign_in_to_claude().await.is_err());
    }
}
