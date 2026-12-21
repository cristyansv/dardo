//! From the settings to a recognizer.

use std::rc::Rc;

use freefall_http::Http;
use freefall_kernel::config::{ConfigError, EarlySpeech, split_spec};
use freefall_kernel::egress::ON_DEVICE_SPEECH;
use freefall_kernel::speech::Samples;
use freefall_kernel::{Config, Recognizer, SpeechError, language};
use freefall_pycompat::text::repr;
use futures_util::FutureExt;
use futures_util::future::{LocalBoxFuture, ready};

use crate::audio::seconds;
use crate::fallback::Fallback;
use crate::on_device::{OnDevice, Store, find};
use crate::services::{DeepSeek, Gemini, Key, OpenAi, WhisperServer};

const WHISPER_SERVER: &str = "whisper-local";

/// The recognizer that `spec` names, such as `cohere:transcribe-2-nano`. A
/// service without its key is made all the same: each request says which key
/// is missing, and nothing is sent.
pub fn make(spec: &str, config: &Config, http: &Http) -> Result<Rc<dyn Recognizer>, ConfigError> {
    let (vendor, model) = split_spec(spec);
    let vendor = vendor.as_str();
    let language = language::normalize(&config.stt_language).map_err(ConfigError::new)?;
    let service = || -> Result<(Key, String), ConfigError> {
        let url = config.base_url(vendor)?;
        if url.is_empty() {
            let why = format!("speech-to-text {} needs an address: set base_urls.{vendor}", repr(spec));
            return Err(ConfigError::new(why));
        }
        Ok((key(vendor, config), url))
    };
    Ok(match vendor {
        "openai" | "groq" | "openai-compatible" => {
            if model.is_empty() {
                let why = format!("speech-to-text {} needs a model, e.g. {vendor}:<model>", repr(spec));
                return Err(ConfigError::new(why));
            }
            let (key, url) = service()?;
            Rc::new(OpenAi::new(http, vendor, model, &language, key, &url))
        }
        "gemini" => {
            let (key, url) = service()?;
            Rc::new(Gemini::new(http, model, &language, key, &url))
        }
        "deepseek" => {
            let (key, url) = service()?;
            Rc::new(DeepSeek::new(http, key, &url))
        }
        WHISPER_SERVER => {
            // Its own check of the address is stricter than the one for services.
            let url = config.base_url_unchecked(vendor);
            Rc::new(WhisperServer::new(http, &url, model, &language)?)
        }
        "fake" => Rc::new(Fake(model.into())),
        "off" => Rc::new(Off),
        _ if ON_DEVICE_SPEECH.contains(&vendor) => {
            let model = find(&format!("{vendor}:{model}")).map_err(|e| ConfigError::new(e.to_string()))?;
            Rc::new(OnDevice::new(model, &language, &config.env))
        }
        _ => return Err(ConfigError::new(format!("unknown STT {}", repr(spec)))),
    })
}

/// What push to talk listens with: `stt` in the settings and, when it cannot
/// transcribe, a model that is ready on this computer. Nothing is sent
/// anywhere on that second way.
pub fn push_to_talk(config: &Config, http: &Http) -> Rc<dyn Recognizer> {
    let first = make(&config.stt, config, http).map_err(|e| SpeechError::Other(e.to_string()));
    let store = Store::new(&config.env);
    let (env, language) = (config.env.clone(), config.stt_language.clone());
    let (stt, local_stt) = (config.stt.clone(), config.local_stt.clone());
    Rc::new(Fallback::new(first, move || {
        let model = store.ready(&[&local_stt], &stt)?;
        Some(Rc::new(OnDevice::new(model, &language, &env)))
    }))
}

/// The user picked speech-to-text that never lets the voice leave this
/// computer, so a live conversation may not send it out either.
pub fn voice_stays_local(config: &Config) -> bool {
    let (vendor, _) = split_spec(&config.stt);
    vendor == WHISPER_SERVER || ON_DEVICE_SPEECH.contains(&vendor.as_str())
}

/// Whether to transcribe before push to talk ends (`EarlyTranscriber`). It may
/// ask twice for one request, so a service is only asked when the user says so.
pub fn early_enabled(config: &Config) -> bool {
    match config.stt_early {
        EarlySpeech::Auto => voice_stays_local(config),
        EarlySpeech::On => true,
        EarlySpeech::Off => false,
    }
}

fn key(vendor: &str, config: &Config) -> Key {
    match config.api_key(vendor) {
        Some(key) => Ok(Some(key.into())),
        // Servers that users run themselves often take none.
        None if vendor == "openai-compatible" => Ok(None),
        None => {
            let service = match vendor {
                "openai" => "OpenAI",
                "groq" => "Groq",
                "gemini" => "Gemini",
                "deepseek" => "DeepSeek",
                other => other,
            };
            let env = config.key_envs.get(vendor).and_then(|names| names.first());
            let env = env.cloned().unwrap_or_else(|| format!("key_envs.{vendor}"));
            Err(SpeechError::MissingKey {
                service: service.into(),
                env,
            })
        }
    }
}

/// `stt = "off"`: the voice goes nowhere.
struct Off;

impl Recognizer for Off {
    fn name(&self) -> &str {
        "off"
    }

    fn warm(&self) -> LocalBoxFuture<'_, Result<(), SpeechError>> {
        ready(Err(SpeechError::Off)).boxed_local()
    }

    fn transcribe(&self, _: Samples, _: u32) -> LocalBoxFuture<'_, Result<String, SpeechError>> {
        ready(Err(SpeechError::Off)).boxed_local()
    }
}

/// `stt = "fake:<text>"`, for trying Freefall without a voice.
struct Fake(String);

impl Recognizer for Fake {
    fn name(&self) -> &str {
        "fake"
    }

    /// The first words of the text, more of them in a longer recording, as
    /// from a real recognizer.
    fn transcribe(&self, samples: Samples, rate: u32) -> LocalBoxFuture<'_, Result<String, SpeechError>> {
        let words = ((3.0 * seconds(&samples, rate)) as usize).max(1);
        let said: Vec<&str> = self.0.split_whitespace().take(words).collect();
        ready(Ok(said.join(" "))).boxed_local()
    }
}

#[cfg(test)]
mod tests {
    use freefall_http::testing::{Answer, StubServer};
    use freefall_kernel::SpeechError;
    use freefall_kernel::config::Env;
    use freefall_kernel::egress::speech_is_local;

    use super::*;
    use crate::is_stop;
    use crate::testing::{form, recorded};

    fn config(vars: &[(&str, &str)]) -> Config {
        let env = vars.iter().map(|(name, value)| (name.to_string(), value.to_string()));
        Config {
            env: env.collect(),
            ..Config::default()
        }
    }

    fn name(spec: &str) -> String {
        make(spec, &Config::default(), &Http::new())
            .expect(spec)
            .name()
            .to_owned()
    }

    fn error(spec: &str, config: &Config) -> String {
        make(spec, config, &Http::new()).err().expect(spec).to_string()
    }

    #[test]
    fn every_kind_of_speech_to_text_is_made() {
        for (spec, expected) in [
            ("openai:gpt-4o-mini-transcribe", "openai:gpt-4o-mini-transcribe"),
            ("OpenAI-compatible: my/model:q8 ", "openai-compatible:my/model:q8"),
            ("gemini:models/gemini-x", "gemini:gemini-x"),
            ("gemini", "gemini:gemini-3.5-flash-lite"),
            ("deepseek:asr", "deepseek:asr"),
            ("whisper-local", "whisper-local:whisper-1"),
            (
                "whisper-local:Systran/faster-whisper-small",
                "whisper-local:Systran/faster-whisper-small",
            ),
            ("cohere:transcribe-2-nano", "cohere:transcribe-2-nano"),
            ("Parakeet:v3", "parakeet:v3"),
            ("fake:open safari", "fake"),
            ("off", "off"),
        ] {
            assert_eq!(name(spec), expected);
        }
    }

    #[test]
    fn what_cannot_be_made_is_an_error_of_the_settings() {
        let config = config(&[
            ("FREEFALL_WHISPER_LOCAL_BASE_URL", "http://192.168.1.20:8178/v1"),
            // Lets other services use plain http, and not this one.
            ("FREEFALL_ALLOW_CLEARTEXT_BASE_URL", "1"),
        ]);
        for (spec, why) in [
            ("nonsense", "unknown STT 'nonsense'"),
            ("claude-code:", "unknown STT 'claude-code:'"),
            ("openai:", "speech-to-text 'openai:' needs a model, e.g. openai:<model>"),
            (
                "groq:whisper-large",
                "speech-to-text 'groq:whisper-large' needs an address: set base_urls.groq",
            ),
            (
                "whisper-local",
                "local speech-to-text must listen on 127.0.0.1 (this computer only), got host '192.168.1.20'",
            ),
        ] {
            assert_eq!(error(spec, &config), why);
        }
        // Freefall ran these once: say what there is now, and the way to the others.
        for spec in ["whisper:turbo", "canary:180m-flash"] {
            let why = error(spec, &config);
            assert!(
                why.starts_with(&format!("Freefall does not run {spec}: pick one of cohere:")),
                "{why}"
            );
            assert!(why.contains("whisper-server"), "{why}");
        }
        let klingon = Config {
            stt_language: "klingon".into(),
            ..Config::default()
        };
        assert!(error("whisper-local", &klingon).contains("ISO 639-1"));
    }

    #[tokio::test]
    async fn a_service_gets_its_key_and_the_language() {
        let server = StubServer::start([Answer::ok(r#"{"text": "olá"}"#)]);
        let url = server.url("/v1");
        let mut config = config(&[("OPENAI_API_KEY", "k-openai"), ("FREEFALL_OPENAI_BASE_URL", &url)]);
        config.stt_language = "pt-BR".into();
        let openai = make("openai:gpt-x", &config, &Http::new()).unwrap();
        assert_eq!(openai.transcribe([0; 8].into(), 24_000).await.unwrap(), "olá");
        let sent = &server.requests()[0];
        assert_eq!(sent.header("authorization"), Some("Bearer k-openai"));
        assert!(form(sent).contains(" language=pt "));
    }

    #[tokio::test]
    async fn a_service_without_its_key_says_which() {
        for (spec, service, env) in [
            ("openai:gpt-4o-mini-transcribe", "OpenAI", "OPENAI_API_KEY"),
            ("gemini:", "Gemini", "GEMINI_API_KEY"),
            ("deepseek:asr", "DeepSeek", "DEEPSEEK_API_KEY"),
        ] {
            let answer = make(spec, &Config::default(), &Http::new())
                .unwrap()
                .transcribe([0; 8].into(), 16_000)
                .await;
            let (service, env) = (service.into(), env.into());
            assert_eq!(answer, Err(SpeechError::MissingKey { service, env }), "{spec}");
        }
    }

    #[tokio::test]
    async fn off_and_fake_ask_nobody() {
        let make = |spec| make(spec, &Config::default(), &Http::new()).unwrap();
        assert_eq!(
            make("off").transcribe([0; 8].into(), 16_000).await,
            Err(SpeechError::Off)
        );
        // Like a real one, it has heard more words in a longer recording.
        let fake = make("fake:open the notes app");
        for (seconds, words) in [(0, "open"), (1, "open the notes"), (9, "open the notes app")] {
            assert_eq!(
                fake.transcribe(vec![0; seconds * 100].into(), 100).await.unwrap(),
                words
            );
        }
    }

    #[test]
    fn the_voice_stays_when_a_recognizer_here_was_picked() {
        let picked = |stt: &str, stt_early| Config {
            stt: stt.into(),
            stt_early,
            ..Config::default()
        };
        for (stt, stays) in [
            ("whisper-local", true),
            ("whisper-local:x", true),
            ("cohere:transcribe-2-nano", true),
            ("parakeet:v3", true),
            ("parakeet:ultra", true),
            ("openai:gpt-4o-mini-transcribe", false),
            ("deepseek:asr", false),
            ("off", false),
            ("fake:x", false),
        ] {
            let auto = picked(stt, EarlySpeech::Auto);
            assert_eq!(voice_stays_local(&auto), stays, "{stt}");
            assert!(!stays || speech_is_local(stt, &auto), "{stt}");
            // Early transcription may ask twice, so by itself it asks no service.
            assert_eq!(early_enabled(&auto), stays, "{stt}");
            assert!(early_enabled(&picked(stt, EarlySpeech::On)));
            assert!(!early_enabled(&picked(stt, EarlySpeech::Off)));
        }
    }
    /// `cargo test -p freefall-speech -- --ignored`
    #[tokio::test]
    #[ignore = "needs a downloaded speech model"]
    async fn push_to_talk_works_without_a_service() {
        let config = Config {
            stt: "off".into(),
            env: Env::from_process(),
            ..Config::default()
        };
        let speech = push_to_talk(&config, &Http::new());
        speech.warm().await.unwrap();
        let text = speech.transcribe(recorded("en_stop").into(), 16_000).await.unwrap();
        assert!(is_stop(&text), "{text}");
    }
}
