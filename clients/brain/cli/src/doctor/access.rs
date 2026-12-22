//! Whether what the settings name can run on this computer now.

use std::fmt::Display;
use std::future::ready;

use freefall_http::Http;
use freefall_kernel::config::{key_vendor, split_spec};
use freefall_kernel::{Config, egress};
use freefall_models::accounts::{Plan, Report};
use freefall_models::first_model;
use freefall_models::servers::{self, Server};
use freefall_speech::{ServerState, Store, WhisperServer, find};

/// For whoever just installed Freefall.
const NO_OTHER: &str = "No other model is ready either. Pick one: set OPENROUTER_API_KEY (one key, many models), start \
                        Ollama (ollama serve) with a model that takes images, or use a plan you have: install the \
                        Codex CLI, run codex login, then --provider chatgpt:, or install Claude Code, run claude once, \
                        then --provider claude-code:. Using the app instead? Paste the key in Freefall.app > Settings \
                        > Models; the app hands it only to the brain it starts, not to this terminal.";
const DOWNLOAD: &str = "Download one in Settings > Voice, or run: freefall speech-model install";

#[derive(Debug, PartialEq)]
pub struct Access {
    /// What was found.
    pub state: String,
    /// What stops it and what to do, to be read after its name. `None`: it can
    /// run.
    pub problem: Option<String>,
}

impl Access {
    pub fn ready(state: impl Into<String>) -> Access {
        let state = state.into();
        Access { state, problem: None }
    }

    pub fn stopped(state: impl Into<String>, problem: impl Into<String>) -> Access {
        let problem = Some(problem.into());
        Access {
            problem,
            ..Access::ready(state)
        }
    }

    fn wrong(why: impl Display) -> Access {
        Access::stopped(why.to_string(), format!("cannot run: {why}."))
    }

    fn or(mut self, instead: &str) -> Access {
        self.problem = self.problem.map(|problem| format!("{problem} {instead}"));
        self
    }
}

impl From<&Plan> for Access {
    fn from(plan: &Plan) -> Access {
        Access {
            state: plan.state.clone(),
            problem: plan.fix.as_ref().map(|fix| format!("cannot run. {fix}")),
        }
    }
}

/// This computer, seen with the settings of the user.
pub struct Computer<'a> {
    pub config: &'a Config,
    pub http: &'a Http,
    /// Of the programs the user signed in to.
    pub accounts: &'a Report,
}

impl Computer<'_> {
    pub async fn planner(&self) -> Access {
        let spec = &self.config.provider;
        let access = match freefall_models::make(spec, self.config, self.http) {
            Ok(_) => self.model(spec).await,
            Err(why) => Access::wrong(why),
        };
        if access.problem.is_none() {
            return access;
        }
        match self.another_planner().await {
            Some(spec) => access.or(&format!("Or use a model that is ready: --provider {spec}")),
            None => access.or(NO_OTHER),
        }
    }

    async fn another_planner(&self) -> Option<String> {
        let has_key = |vendor: &str| self.config.api_key(vendor).is_some();
        let ollama = async {
            let ollama = servers::of("ollama").expect("it is one");
            ollama.look(self.config, self.http).await.models.unwrap_or_default()
        };
        let best = first_model::pick(has_key, ready(self.accounts.plans()), ollama).await;
        (best != first_model::DEMO).then_some(best)
    }

    pub async fn decider(&self) -> Access {
        let spec = &self.config.decider;
        let model = |spec: &str| freefall_models::make(spec, self.config, self.http);
        if let Err(why) = freefall_decide::make(spec, self.config, self.http, model) {
            return Access::wrong(why);
        }
        match split_spec(spec) {
            (kind, model) if kind == "structured" => self.model(model).await,
            _ => self.model(spec).await,
        }
    }

    /// Push to talk, which uses a speech model on this computer when the one in
    /// the settings cannot listen. It sends no sound.
    pub async fn speech(&self) -> Access {
        let config = self.config;
        let named = self.named_speech().await;
        let listens = named.problem.is_none() && split_spec(&config.stt).0 != "off";
        match Store::new(&config.env).ready(&[&config.local_stt], &config.stt) {
            Some(model) if !listens => {
                let (state, model) = (named.state, model.spec);
                Access::ready(format!("{state}; {model} on this computer listens instead"))
            }
            _ => named,
        }
    }

    async fn named_speech(&self) -> Access {
        let (config, spec) = (self.config, &self.config.stt);
        if let Err(why) = freefall_speech::make(spec, config, self.http) {
            return Access::wrong(why);
        }
        let (vendor, model) = split_spec(spec);
        match (&vendor[..], find(&format!("{vendor}:{model}"))) {
            ("off", _) => Access::ready("typing works and no recording goes anywhere"),
            ("whisper-local", _) => self.whisper_server(model).await,
            (_, Ok(model)) if Store::new(&config.env).has(model) => Access::ready("downloaded"),
            (_, Ok(model)) => {
                let how = "Download it in Settings > Voice, or run: freefall speech-model install";
                Access::stopped("not downloaded", format!("is not downloaded. {how} {}", model.spec))
            }
            _ => self.key(spec).or(&format!(
                "Or keep the voice on this computer with a speech model. {DOWNLOAD}"
            )),
        }
    }

    pub async fn live(&self) -> Access {
        let (config, spec) = (self.config, &self.config.live_provider);
        let gets_words = egress::gets_words(spec);
        let mut access = self.model(spec).await;
        if !gets_words && egress::voice_stays_local(config) {
            let stt = &config.stt;
            access = Access::wrong(format!(
                "{stt} keeps your voice on this computer, so only claude-code: can run Live"
            ));
        } else if gets_words && access.problem.is_none() && Store::new(&config.env).ready(&[], "").is_none() {
            let needs = format!("needs a speech model on this computer. {DOWNLOAD}");
            access = Access::stopped("no speech model is on this computer", needs);
        }
        // Nobody misses the one in the defaults.
        access.problem = access.problem.filter(|_| config.named.contains("live_provider"));
        access
    }

    /// A model that plans, answers small questions or talks.
    async fn model(&self, spec: &str) -> Access {
        let (vendor, _) = split_spec(spec);
        if let Some(server) = servers::of(&vendor) {
            return self.server(server).await;
        }
        match &vendor[..] {
            "chatgpt" | "codex" => Access::from(&self.accounts.chatgpt),
            "claude-code" => Access::from(&self.accounts.claude),
            _ => self.key(spec),
        }
    }

    fn key(&self, spec: &str) -> Access {
        let Some(vendor) = key_vendor(spec) else {
            return Access::ready("needs no key");
        };
        if let Some(name) = self.config.api_key_source(&vendor) {
            return Access::ready(format!("key found in ${name}"));
        }
        let names = self.config.key_envs.get(&vendor).cloned();
        let names = names.unwrap_or_else(|| vec![format!("the {vendor} key")]);
        // The first is the usual one.
        let name = &names[0];
        Access::stopped(
            format!("key missing ({})", names.join(" | ")),
            format!("needs {name}, which is not set. Set {name} in your environment."),
        )
    }

    async fn server(&self, server: &Server) -> Access {
        let found = server.look(self.config, self.http).await;
        let (Server { name, start, .. }, address) = (server, &found.address);
        let state = match &found.models {
            Ok(models) => format!("reachable at {address} ({} models)", models.len()),
            Err(why) => format!("{why} ({address})"),
        };
        if found.can_think() {
            return Access::ready(state);
        }
        let problem = format!(
            "runs on {name}, which is not serving any model at {address}. Start it ({start}) and load a model."
        );
        Access::stopped(state, problem)
    }

    async fn whisper_server(&self, model: &str) -> Access {
        let url = self.config.base_url_unchecked("whisper-local");
        let state = match WhisperServer::new(self.http, &url, model, "") {
            Ok(server) => server.look().await,
            Err(why) => return Access::wrong(why),
        };
        let state = match state {
            ServerState::Answers => return Access::ready(format!("answers at {url}")),
            ServerState::AnswersWith(code) => {
                return Access::ready(format!("answers at {url} (HTTP {code} to a plain request)"));
            }
            ServerState::Redirects => format!("redirects elsewhere ({url})"),
            ServerState::NotRunning => format!("not running ({url})"),
        };
        let start = "whisper-server --host 127.0.0.1 --port 8178 --inference-path /v1/audio/transcriptions -l auto -m \
                     <model.bin>";
        Access::stopped(
            state,
            format!(
                "runs on a Whisper server of yours, but none answers at {url}. Start one (README: Voice that stays on \
                 your Mac): {start}"
            ),
        )
    }
}

#[cfg(test)]
pub mod testing {
    use super::*;

    /// The user is signed in to these programs, or has to do it first.
    pub fn accounts(chatgpt: bool, claude: bool) -> Report {
        let plan = |name: &str, works: bool| Plan {
            state: format!(
                "{name} at /bin/x, {}",
                if works { "signed in" } else { "not signed in" }
            ),
            fix: (!works).then(|| format!("{name}: not signed in. Sign in.")),
        };
        Report {
            programs: ["one", "two", "three"].map(str::to_owned),
            chatgpt: plan("Codex CLI", chatgpt),
            claude: plan("Claude Code", claude),
        }
    }

    /// Settings with nothing else around them than these variables.
    pub fn config(vars: &[(&str, &str)]) -> Config {
        let vars = [&[("HOME", "/nowhere")], vars].concat();
        Config {
            env: vars
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
            ..Config::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use freefall_http::testing::{Answer, StubServer};

    use super::testing::{accounts, config};
    use super::*;

    const MODELS: &str = r#"{"object": "list", "data": [{"id": "m"}]}"#;

    /// What is found with these settings, where the user is signed in to Codex
    /// or Claude Code or not.
    async fn found(config: Config, signed_in: (bool, bool), look: impl AsyncFn(Computer<'_>) -> Access) -> Access {
        let (http, accounts) = (Http::new(), accounts(signed_in.0, signed_in.1));
        let computer = Computer {
            config: &config,
            http: &http,
            accounts: &accounts,
        };
        look(computer).await
    }

    async fn planner(spec: &str, vars: &[(&str, &str)], signed_in: (bool, bool)) -> Access {
        let mut config = config(vars);
        config.provider = spec.into();
        found(config, signed_in, async |computer| computer.planner().await).await
    }

    async fn speech(stt: &str, vars: &[(&str, &str)]) -> Access {
        let mut config = config(vars);
        config.stt = stt.into();
        found(config, (false, false), async |computer| computer.speech().await).await
    }

    /// Both are how the words begin. No problem is an empty one.
    fn check(access: &Access, state: &str, problem: &str) {
        assert!(access.state.starts_with(state), "{access:?}");
        assert_eq!(access.problem.is_some(), !problem.is_empty(), "{access:?}");
        let words = access.problem.as_deref().unwrap_or_default();
        assert!(words.starts_with(problem), "{access:?}");
    }

    #[tokio::test]
    async fn a_model_says_what_it_needs() {
        let vars = [("OPENAI_API_KEY", "sk-never-shown"), ("GOOGLE_API_KEY", "x")];
        for (spec, state, problem) in [
            ("openai:gpt-6-luna", "key found in $OPENAI_API_KEY", ""),
            ("google:gemini-x", "key found in $GOOGLE_API_KEY", ""),
            (
                "claude:claude-x",
                "key missing (ANTHROPIC_API_KEY | CLAUDE_API_KEY)",
                "needs ANTHROPIC_API_KEY, which is not set. Set ANTHROPIC_API_KEY in your environment. Or use a model \
                 that is ready: --provider openai:gpt-6-luna",
            ),
            ("chatgpt:", "Codex CLI at /bin/x, signed in", ""),
            (
                "claude-code:",
                "Claude Code at /bin/x, not signed in",
                "cannot run. Claude Code: not signed in. Sign in. Or use ",
            ),
            ("fake:demo", "needs no key", ""),
            (
                "nonsense",
                "unknown provider vendor 'nonsense'; known: ",
                "cannot run: unknown provider vendor 'nonsense'; known: ",
            ),
        ] {
            check(&planner(spec, &vars, (true, false)).await, state, problem);
        }
    }

    #[tokio::test]
    async fn a_server_of_the_users_has_to_list_a_model() {
        for (answer, said, works) in [
            (Some(Answer::ok(MODELS)), "reachable at URL (1 models)", true),
            (
                Some(Answer::ok(r#"{"data": []}"#)),
                "reachable at URL (0 models)",
                false,
            ),
            (None, "not running (URL)", false),
        ] {
            let server = StubServer::start(answer);
            let url = server.url("/v1");
            let vars = [("OPENAI_API_KEY", "x"), ("FREEFALL_VLLM_BASE_URL", &url)];
            let access = planner("vllm:m", &vars, (false, false)).await;
            let problem = format!(
                "runs on vLLM, which is not serving any model at {url}. Start it (vllm serve <model>) and load a \
                 model. Or use a model that is ready: --provider openai:gpt-6-luna"
            );
            check(&access, &said.replace("URL", &url), if works { "" } else { &problem });
        }
    }

    #[tokio::test]
    async fn another_model_to_plan_with_is_one_that_works_here() {
        let ollama = StubServer::start([Answer::ok(r#"{"data": [{"id": "llama3:8b"}, {"id": "qwen3-vl:4b"}]}"#)]);
        let (nobody, ollama) = (StubServer::start([]).url("/v1"), ollama.url("/v1"));
        let ready = "Or use a model that is ready: --provider ";
        for (key, at, signed_in, another) in [
            ("OPENAI_API_KEY", &nobody, (true, true), "openai:gpt-6-luna"),
            ("NO_KEY", &nobody, (true, true), "chatgpt:default"),
            ("NO_KEY", &nobody, (false, true), "claude-code:claude-opus-5-6"),
            ("NO_KEY", &ollama, (false, false), "ollama:qwen3-vl:4b"),
            ("NO_KEY", &nobody, (false, false), ""),
        ] {
            let vars = [(key, "x"), ("FREEFALL_OLLAMA_BASE_URL", at)];
            let problem = planner("deepseek:x", &vars, signed_in).await.problem.unwrap();
            let end = match another {
                "" => NO_OTHER.to_owned(),
                spec => format!("{ready}{spec}"),
            };
            assert!(problem.ends_with(&end), "{problem}");
        }
    }

    #[tokio::test]
    async fn the_safety_checker_may_be_any_model() {
        for (spec, state) in [
            ("local", "needs no key"),
            ("openai:gpt-6-luna", "key missing (OPENAI_API_KEY)"),
            ("gemini-decision", "key missing (GEMINI_API_KEY | GOOGLE_API_KEY)"),
            ("structured:openrouter:x/y", "key missing (OPENROUTER_API_KEY)"),
            ("structured:chatgpt:", "Codex CLI at /bin/x, signed in"),
            ("nonsense", "unknown decider 'nonsense'; known: "),
        ] {
            let mut config = config(&[]);
            config.decider = spec.into();
            let access = found(config, (true, false), async |computer| computer.decider().await).await;
            assert!(access.state.starts_with(state), "{spec}: {access:?}");
        }
    }

    #[tokio::test]
    async fn push_to_talk_says_what_it_needs() {
        let away = ("FREEFALL_WHISPER_LOCAL_BASE_URL", "http://192.168.1.20:8178/v1");
        for (stt, state, problem) in [
            ("openai:x", "key found in $OPENAI_API_KEY", ""),
            (
                "gemini:",
                "key missing (GEMINI_API_KEY | GOOGLE_API_KEY)",
                "needs GEMINI_API_KEY, which is not set. Set GEMINI_API_KEY in your environment. Or keep the voice on \
                 this computer with a speech model. Download one in Settings > Voice, or run: freefall speech-model \
                 install",
            ),
            (
                "Parakeet:v3",
                "not downloaded",
                "is not downloaded. Download it in Settings > Voice, or run: freefall speech-model install parakeet:v3",
            ),
            (
                "whisper:turbo",
                "Freefall does not run whisper:turbo",
                "cannot run: Freefall does not run whisper:turbo",
            ),
            ("off", "typing works and no recording goes anywhere", ""),
            ("fake:open safari", "needs no key", ""),
            (
                "nonsense",
                "unknown STT 'nonsense'",
                "cannot run: unknown STT 'nonsense'.",
            ),
            (
                "whisper-local",
                "local speech-to-text must listen on 127.0.0.1",
                "cannot run: local speech-to-text must listen on 127.0.0.1 (this computer only), got host \
                 '192.168.1.20'.",
            ),
        ] {
            check(&speech(stt, &[("OPENAI_API_KEY", "x"), away]).await, state, problem);
        }
    }

    #[tokio::test]
    async fn a_whisper_server_here_only_has_to_answer() {
        let not_found = || Answer::status(404, "");
        let elsewhere = Answer::status(302, "").header("location", "http://example.org/");
        let nobody = "runs on a Whisper server of yours, but none answers at URL. Start one ";
        for (answers, state, problem) in [
            (vec![Answer::ok("{}")], "answers at URL", ""),
            (
                vec![not_found(), not_found()],
                "answers at URL (HTTP 404 to a plain request)",
                "",
            ),
            (vec![elsewhere], "redirects elsewhere (URL)", nobody),
            (vec![], "not running (URL)", nobody),
        ] {
            let server = StubServer::start(answers);
            let url = server.url("/v1");
            let access = speech("whisper-local", &[("FREEFALL_WHISPER_LOCAL_BASE_URL", &url)]).await;
            check(&access, &state.replace("URL", &url), &problem.replace("URL", &url));
        }
    }

    #[tokio::test]
    async fn live_sends_no_voice_that_has_to_stay_here() {
        let here = "cohere:transcribe-2-nano";
        for (live, stt, signed_in, state, problem) in [
            ("gemini-live:x", "openai:x", true, "key found in $GEMINI_API_KEY", ""),
            (
                "realtime:x",
                "openai:x",
                true,
                "key missing (OPENAI_API_KEY)",
                "needs OPENAI_API_KEY, which is not set.",
            ),
            (
                "nonsense:x",
                "openai:x",
                true,
                "key missing (the nonsense key)",
                "needs the nonsense key",
            ),
            (
                "gemini-live:x",
                here,
                true,
                "cohere:transcribe-2-nano keeps your voice on this computer",
                "cannot run: cohere:transcribe-2-nano keeps your voice on this computer, so only claude-code: can run \
                 Live.",
            ),
            (
                "claude-code:",
                here,
                true,
                "no speech model is on this computer",
                "needs a speech model on this computer. Download one ",
            ),
            (
                "claude-code:",
                here,
                false,
                "Claude Code at /bin/x, not signed in",
                "cannot run. Claude Code: not signed in.",
            ),
        ] {
            let vars = [("GEMINI_API_KEY", "x")];
            let mut config = config(&vars);
            (config.live_provider, config.stt) = (live.into(), stt.into());
            let look = async |computer: Computer<'_>| computer.live().await;
            // Only what the user picked is a problem.
            check(&found(config.clone(), (false, signed_in), look).await, state, "");
            config.named.insert("live_provider".into());
            check(&found(config, (false, signed_in), look).await, state, problem);
        }
    }
}
