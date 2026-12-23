//! Brains inside this program, and what they can think with.

use std::rc::Rc;

use dardo_app::{Provider, SpeechModel};
use dardo_http::Http;
use dardo_kernel::config::Env;
use dardo_kernel::connection::Connection;
use dardo_kernel::{Config, Job};
use dardo_models::claude_process::ClaudeCode;
use dardo_models::servers::Found;
use dardo_models::{accounts, servers};
use dardo_speech::{MODELS, Store, find};
use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, join};

use crate::providers::{self, Facts};

/// The brain of the app listens on no port. The user's other programs find it
/// by this one.
const NO_PORT: u16 = 0;

pub struct Brains {
    env: Env,
    http: Http,
}

impl Brains {
    pub fn new(env: Env) -> Brains {
        let http = Http::new();
        Brains { env, http }
    }
}

impl dardo_app::Brains for Brains {
    fn start(&self, config: Rc<Config>) -> Result<Rc<dyn dardo_app::Brain>, String> {
        let brain = dardo::start(config).map_err(|why| why.to_string())?;
        let brain = Rc::new(brain);
        let _others = Job::spawn(let_others_in(brain.clone()));
        Ok(Rc::new(Brain { brain, _others }))
    }

    fn providers(&self, config: Rc<Config>) -> LocalBoxFuture<'static, Vec<Provider>> {
        let http = self.http.clone();
        let look = async move {
            let (accounts, ollama) = join(accounts::check(&config), ollama(&config, &http)).await;
            providers::all(&Facts {
                config: &config,
                accounts: &accounts,
                ollama: &ollama,
            })
        };
        look.boxed_local()
    }

    fn speech_models(&self) -> Vec<SpeechModel> {
        let store = Store::new(&self.env);
        let describe = |model: &dardo_speech::SpeechModel| SpeechModel {
            spec: model.spec.into(),
            is_here: store.has(model),
        };
        MODELS.iter().map(describe).collect()
    }

    fn download(&self, spec: &str, told: Box<dyn Fn(f64)>) -> LocalBoxFuture<'static, Result<(), String>> {
        let (http, store, model) = (self.http.clone(), Store::new(&self.env), find(spec));
        let fetch = async move {
            let model = model.map_err(|why| why.to_string())?;
            store.install(model, &http, told).await.map_err(|why| why.reason())
        };
        fetch.boxed_local()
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
    brain: Rc<dardo_server::Brain>,
    _others: Job<()>,
}

impl dardo_app::Brain for Brain {
    fn attend(&self, app: Connection) -> LocalBoxFuture<'static, Result<(), String>> {
        let brain = self.brain.clone();
        let attend = async move { brain.attend(app).await.map_err(str::to_owned) };
        attend.boxed_local()
    }
}

/// `dardo mcp` asks the session of the app. Without it the app does all the
/// rest.
async fn let_others_in(brain: Rc<dardo_server::Brain>) {
    match brain.open_control(NO_PORT).await {
        Ok(serve) => match serve.await {},
        Err(why) => eprintln!("other programs cannot use this app: {why}"),
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::MetadataExt;
    use std::time::Duration;

    use dardo_app::testing::home;
    use dardo_app::{Brains as _, Missing};
    use dardo_http::testing::StubServer;
    use dardo_kernel::config::Sources;
    use dardo_server::answering;
    use tempfile::TempDir;
    use tokio::task::yield_now;
    use tokio::time::sleep;

    use super::*;

    /// The user, with these variables and nothing on their computer.
    fn brains(vars: &[(&str, &str)]) -> (TempDir, Brains) {
        // A real one could be anywhere.
        let nowhere = [("DARDO_CLAUDE_BIN", "/nowhere"), ("DARDO_CODEX_BIN", "/nowhere")];
        let (home, env) = home(&[&nowhere, vars].concat());
        (home, Brains::new(env))
    }

    /// However long that takes on a busy Mac. Cargo names a test that waits for
    /// what never comes.
    async fn until(mut is_so: impl AsyncFnMut() -> bool) {
        while !is_so().await {
            sleep(Duration::from_millis(5)).await;
        }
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
        let door = || fs::metadata(home.path().join(".dardo/control-0.sock")).map(|it| it.ino());
        let of_the_first = door().unwrap();
        let second = brains.start(config).unwrap();
        until(async || door().is_ok_and(|door| door != of_the_first)).await;
        drop(first);
        // All it did on this thread has ended by the next turn of the others.
        yield_now().await;
        assert_eq!(answering(home.path()).await, [NO_PORT]);
        drop(second);
        until(async || answering(home.path()).await.is_empty()).await;
    }

    #[test]
    fn speech_models_say_what_they_are_and_whether_they_are_here() {
        let (_home, brains) = brains(&[]);
        let models = brains.speech_models();
        assert_eq!(models.len(), MODELS.len());
        assert_eq!(models[0].spec, "cohere:transcribe-2-nano");
        assert!(models.iter().all(|model| !model.is_here));
    }

    #[tokio::test]
    async fn who_has_nothing_yet_hears_what_each_needs() {
        let nobody = StubServer::start([]).url("/v1");
        let (_home, brains) = brains(&[("DARDO_OLLAMA_BASE_URL", &nobody)]);
        let config = Config::load(Sources {
            env: brains.env.clone(),
            ..Sources::default()
        });
        let providers = brains.providers(Rc::new(config.unwrap())).await;
        assert!(providers.iter().all(|one| one.problem.is_some()), "{providers:?}");
        assert_eq!(providers[0].missing, Some(Missing::Program));
        assert!(brains.sign_in_to_claude().await.is_err());
    }
}
