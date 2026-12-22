//! From a `vendor:model` in the settings to its adapter.

use std::rc::Rc;

use freefall_http::Http;
use freefall_kernel::config::{ConfigError, split_spec};
use freefall_kernel::{Config, Model};
use freefall_text::text::quoted;

use crate::anthropic::Anthropic;
use crate::claude_code::ClaudeCodeModel;
use crate::codex::{self, ChatGpt};
use crate::computer_use::ComputerUse;
use crate::fake::Fake;
use crate::gemini::Gemini;
use crate::openai_compatible::OpenAiCompatible;
use crate::openai_responses::OpenAiResponses;
use crate::openrouter::OpenRouter;

const VENDORS: [&str; 18] = [
    "anthropic",
    "chatgpt",
    "claude",
    "claude-code",
    "codex",
    "deepseek",
    "fake",
    "gemini",
    "gemini-computer-use",
    "google",
    "lmstudio",
    "ollama",
    "openai",
    "openai-compatible",
    "openai-responses",
    "openrouter",
    "vercel",
    "vllm",
];

/// A service without its key is made all the same: its first request says
/// which key is missing, and nothing is sent.
pub fn make(spec: &str, config: &Config, http: &Http) -> Result<Rc<dyn Model>, ConfigError> {
    let (vendor, model) = split_spec(spec);
    let vendor = vendor.as_str();
    if !VENDORS.contains(&vendor) {
        let known = VENDORS.join(", ");
        return Err(ConfigError::new(format!(
            "unknown provider vendor {}; known: {known}",
            quoted(vendor)
        )));
    }
    if model.is_empty() && !matches!(vendor, "fake" | "chatgpt" | "codex" | "claude-code") {
        let why = format!("provider spec {} needs a model, e.g. {vendor}:<model>", quoted(spec));
        return Err(ConfigError::new(why));
    }
    let service = |name: &str| Ok::<_, ConfigError>((config.api_key(name), config.base_url(name)?));
    Ok(match vendor {
        "fake" => Rc::new(Fake::new(model, &config.env)?),
        "claude-code" => Rc::new(ClaudeCodeModel::new(model, &config.env)),
        "chatgpt" | "codex" => {
            let codex = codex::find(&config.env, &config.codex_bin);
            Rc::new(ChatGpt::new(
                model,
                &config.codex_effort,
                codex,
                config.data_dir.join("chatgpt-workdir"),
            ))
        }
        "openai" | "openai-responses" => {
            let (key, url) = service("openai")?;
            Rc::new(OpenAiResponses::new(http, model, key, &url))
        }
        "anthropic" | "claude" => {
            let (key, url) = service("anthropic")?;
            Rc::new(Anthropic::new(http, model, key, &url))
        }
        "gemini" | "google" => {
            let (key, url) = service("gemini")?;
            Rc::new(Gemini::new(http, model, key, &url))
        }
        "gemini-computer-use" => {
            let (key, url) = service("gemini")?;
            Rc::new(ComputerUse::new(http, model, key, &url))
        }
        "openrouter" => {
            let (key, url) = service(vendor)?;
            Rc::new(OpenRouter::new(http, model, key, &url))
        }
        "deepseek" => {
            let (key, url) = service(vendor)?;
            Rc::new(OpenAiCompatible::deepseek(http, model, key, &url))
        }
        "vercel" => {
            let (key, url) = service(vendor)?;
            Rc::new(OpenAiCompatible::vercel(http, model, key, &url))
        }
        server => {
            let has_its_own_key = config.key_envs.contains_key(server);
            let key = config.api_key(if has_its_own_key { server } else { "openai-compatible" });
            let url = config.base_url(server)?;
            let model_at = OpenAiCompatible::new(http, server, model, key, &url);
            Rc::new(model_at.thinking(&url, config.ollama_thinks(model), &config.reasoning_effort))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{env, events, reply_to, sent};
    use freefall_http::testing::{Answer, StubServer};
    use freefall_kernel::StreamTiming;
    use freefall_kernel::config::{Ollama, Think, key_vendor};
    use freefall_kernel::model::Space;
    use serde_json::{Value, json};

    fn error(spec: &str) -> String {
        make(spec, &Config::default(), &Http::new())
            .err()
            .expect(spec)
            .to_string()
    }

    #[test]
    fn every_vendor_is_made_and_named() {
        for vendor in VENDORS {
            let model = make(&format!("{vendor}:m"), &Config::default(), &Http::new()).unwrap();
            let name = match vendor {
                "claude" => "anthropic",
                "google" => "gemini",
                "codex" => "chatgpt",
                "openai-responses" => "openai",
                other => other,
            };
            assert_eq!(model.name(), format!("{name}:m"));
            let on_grid = matches!(vendor, "gemini" | "google" | "deepseek");
            assert_eq!(
                model.space(),
                if on_grid { Space::Norm1000 } else { Space::Pixels },
                "{vendor}"
            );
            // Its key is one the settings know, so "no key" is never said of a
            // vendor whose key is there.
            assert!(
                key_vendor(vendor).is_none_or(|key| Config::default().key_envs.contains_key(&key)),
                "{vendor}"
            );
        }
        assert!(VENDORS.is_sorted());
    }

    #[test]
    fn some_need_no_model() {
        for (spec, name) in [
            ("fake", "fake:scripted"),
            ("chatgpt:", "chatgpt:default"),
            ("codex", "chatgpt:default"),
            ("claude-code:", "claude-code:claude-sonnet-5-6"),
            (" OpenRouter : x/y:free ", "openrouter:x/y:free"),
        ] {
            assert_eq!(make(spec, &Config::default(), &Http::new()).unwrap().name(), name);
        }
        assert_eq!(
            error("openrouter:"),
            "provider spec 'openrouter:' needs a model, e.g. openrouter:<model>"
        );
    }

    #[test]
    fn a_vendor_nobody_knows_is_an_error_of_the_settings() {
        for spec in ["nonsense", ":", ":gpt", "open router:gpt", "gemini-live:x"] {
            let error = error(spec);
            let vendor = spec.split(':').next().unwrap();
            assert!(
                error.starts_with(&format!("unknown provider vendor '{vendor}'; known: anthropic, chat")),
                "{error}"
            );
        }
    }

    #[tokio::test]
    async fn an_address_or_a_key_that_is_not_usable_sends_nothing() {
        let away = env(&[("FREEFALL_OPENROUTER_BASE_URL", "http://example.com/v1")]);
        let config = Config {
            env: away,
            ..Config::default()
        };
        assert!(make("openrouter:m", &config, &Http::new()).is_err());

        let server = StubServer::start([Answer::ok("")]);
        for (vendor, key) in [
            ("openai", "no OpenAI API key (set OPENAI_API_KEY)"),
            ("anthropic", "no Anthropic API key (set ANTHROPIC_API_KEY)"),
            ("gemini", "no Gemini API key (set GEMINI_API_KEY)"),
            ("openrouter", "no OpenRouter API key (set OPENROUTER_API_KEY)"),
            ("deepseek", "no DeepSeek API key (set DEEPSEEK_API_KEY)"),
            ("vercel", "no Vercel AI Gateway key (set AI_GATEWAY_API_KEY)"),
        ] {
            let base_urls = [(vendor.to_owned(), server.url("/v1"))].into();
            let config = Config {
                base_urls,
                ..Config::default()
            };
            let model = make(&format!("{vendor}:m"), &config, &Http::new()).unwrap();
            let error = reply_to(&*model, "go", &[], &StreamTiming::start()).await.unwrap_err();
            assert_eq!(error.to_string(), key);
        }
        assert!(server.requests().is_empty());
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "local")]
    async fn codex_works_in_the_data_folder_with_the_effort_of_the_settings() {
        let stub = crate::testing::Stub::codex("chat 'wait 1'; finish");
        let config = Config {
            env: stub.env(),
            data_dir: stub.env().home().join("data"),
            codex_effort: "high".into(),
            ..Config::default()
        };
        let model = make("chatgpt:m", &config, &Http::new()).unwrap();
        reply_to(&*model, "go", &[], &StreamTiming::start()).await.unwrap();
        assert!(stub.seen("folder")[0].ends_with("/data/chatgpt-workdir"));
        let asked = stub.messages().pop().unwrap();
        assert_eq!(
            (&asked["method"], &asked["params"]["effort"]),
            (&json!("turn/start"), &json!("high"))
        );
    }

    /// The bodies and the keys `vendor` was sent for each of `settings`.
    async fn asked(vendor: &str, vars: &[(&str, &str)], settings: Vec<Config>) -> Vec<(Value, Option<String>)> {
        let reply = || events(&[json!({"choices": [{"delta": {"content": "wait 1\n"}}]})]);
        let server = StubServer::start(settings.iter().map(|_| reply()));
        let count = settings.len();
        for mut config in settings {
            config.base_urls.insert(vendor.into(), server.url("/v1"));
            config.env = env(vars);
            let model = make(&format!("{vendor}:m"), &config, &Http::new()).unwrap();
            reply_to(&*model, "go", &[], &StreamTiming::start()).await.unwrap();
        }
        let keys = server
            .requests()
            .iter()
            .map(|r| r.header("authorization").map(str::to_owned))
            .collect::<Vec<_>>();
        assert_eq!(keys.len(), count);
        sent(&server).into_iter().zip(keys).collect()
    }

    #[tokio::test]
    async fn a_server_of_the_users_gets_its_own_key_or_the_common_one() {
        let vars = [("OPENAI_COMPATIBLE_API_KEY", "common"), ("OLLAMA_API_KEY", "own")];
        for (vendor, key) in [
            ("openai-compatible", Some("Bearer common")),
            ("lmstudio", Some("Bearer common")),
            ("vllm", Some("Bearer common")),
            ("ollama", Some("Bearer own")),
        ] {
            assert_eq!(
                asked(vendor, &vars, vec![Config::default()]).await[0].1.as_deref(),
                key,
                "{vendor}"
            );
        }
        // A key meant for another server never goes to Ollama.
        assert_eq!(asked("ollama", &vars[..1], vec![Config::default()]).await[0].1, None);
    }

    #[tokio::test]
    async fn the_settings_decide_how_much_such_a_server_thinks() {
        let effort = || Config {
            reasoning_effort: " low ".into(),
            ..Config::default()
        };
        let thinks = |think| Config {
            ollama: Ollama { think },
            ..effort()
        };
        let some = Think::Models(vec!["m".into()]);
        let ollama = vec![Config::default(), effort(), thinks(Think::All(true)), thinks(some)];
        let efforts: Vec<Value> = asked("ollama", &[], ollama)
            .await
            .iter()
            .map(|(b, _)| json!([b["reasoning_effort"], b["think"]]))
            .collect();
        assert_eq!(
            efforts,
            [
                json!(["none", false]),
                json!(["none", false]),
                json!(["low", null]),
                json!(["low", null])
            ]
        );
        let other = asked("vllm", &[], vec![Config::default(), effort()]).await;
        assert_eq!(
            (&other[0].0["reasoning_effort"], &other[1].0["reasoning_effort"]),
            (&json!(null), &json!("low"))
        );
    }
}
