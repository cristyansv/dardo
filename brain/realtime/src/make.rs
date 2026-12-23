//! From a Live provider in the settings to a conversation with it.

use std::rc::Rc;

use freefall_http::Http;
use freefall_kernel::config::split_spec;
use freefall_kernel::{Config, egress};
use freefall_text::text::quoted;

use crate::check::can_check;
use crate::link::{Dial, Link};
use crate::prompt;
use crate::realtime::{Parts, Realtime};
use crate::socket::{host, open};
use crate::wire::{Brief, Gemini, Interactions, OpenAi, Qwen, Wire};

struct Vendor {
    /// What the settings call it. The first one is its name.
    names: &'static [&'static str],
    /// The model when the settings name none.
    model: &'static str,
    /// Whose key and address in the settings it takes.
    account: &'static str,
    no_key: &'static str,
    /// Where it is when the settings do not say.
    address: &'static str,
    /// The header with the key.
    key: fn(&str) -> (&'static str, String),
    wire: fn(&Brief<'_>) -> Box<dyn Wire>,
    /// Where to call, from the address in the settings and the model.
    url: fn(&str, &str) -> String,
}

static VENDORS: [Vendor; 4] = [
    Vendor {
        names: &["gemini-live", "gemini"],
        model: "gemini-live-1",
        account: "gemini",
        no_key: NO_GEMINI_KEY,
        address: "",
        key: google_key,
        wire: |brief| Box::new(Gemini::new(brief)),
        url: |address, _| Gemini::url(address),
    },
    Vendor {
        names: &["gemini-duplex"],
        model: "gemini-live-duplex-1",
        account: "gemini",
        no_key: NO_GEMINI_KEY,
        address: "",
        key: google_key,
        wire: |brief| Box::new(Interactions::new(brief)),
        url: |address, _| Interactions::url(address),
    },
    Vendor {
        names: &["openai-realtime", "openai", "realtime"],
        model: "gpt-realtime-2.1",
        account: "openai",
        no_key: "no OpenAI API key (set OPENAI_API_KEY)",
        address: "",
        key: bearer,
        wire: |brief| Box::new(OpenAi::new(brief)),
        url: OpenAi::url,
    },
    Vendor {
        names: &["qwen", "qwen-omni", "dashscope"],
        model: "qwen3.8-omni-flash-realtime",
        account: "dashscope",
        no_key: "no Qwen Cloud API key (set DASHSCOPE_API_KEY)",
        // Alibaba's Qwen Cloud. Its Model Studio serves this model as well, at
        // the address of a workspace, which goes in `base_urls.dashscope`:
        // https://<workspace>.ap-southeast-1.maas.aliyuncs.com/api-ws/v1
        address: "https://ap-southeast-1.maas.qwencloudapi.com/api-ws/v1",
        key: bearer,
        wire: |brief| Box::new(Qwen::new(brief)),
        url: OpenAi::url,
    },
];

const NO_GEMINI_KEY: &str = "no Gemini API key (set GEMINI_API_KEY)";
/// Live as well, but it only gets words: `freefall-live` talks to it.
const CLAUDE_CODE: &str = "claude-code";

/// Who steps in for a model that is out of quota or not served. Never another
/// company: the user was told which one hears them.
const FALLBACKS: [(&str, &[&str]); 2] = [
    ("gemini-live:gemini-live-1", &["gemini-live:gemini-4-live"]),
    (
        "gemini-duplex:gemini-live-duplex-1",
        &["gemini-live:gemini-live-1", "gemini-live:gemini-4-live"],
    ),
];

/// Call the service that `spec` names, such as `gemini-live:gemini-live-1`.
/// When it does not answer, another model of the same company may do. The
/// error is why the first one did not, in words that are safe to show.
pub async fn make(spec: &str, config: &Config, http: &Http, parts: Parts) -> Result<Realtime, String> {
    let asked = Choice::find(spec)?;
    let why = match asked.call(config, http, &parts).await {
        Ok(link) => return Ok(Realtime::start(Box::new(link), asked.name(), None, parts)),
        Err(why) => why,
    };
    let name = asked.name();
    let others = FALLBACKS.iter().find(|(first, _)| *first == name);
    for spec in others.map_or(&[][..], |(_, others)| others) {
        if !parts.ours && egress::check(egress::Job::Live, spec, config).is_err() {
            continue;
        }
        let other = Choice::find(spec)?;
        if let Ok(link) = other.call(config, http, &parts).await {
            return Ok(Realtime::start(Box::new(link), other.name(), Some(why), parts));
        }
    }
    Err(why)
}

/// A model and who serves it.
struct Choice<'a> {
    vendor: &'static Vendor,
    model: &'a str,
}

impl Choice<'_> {
    fn find(spec: &str) -> Result<Choice<'_>, String> {
        let (name, model) = split_spec(spec);
        let Some(vendor) = VENDORS.iter().find(|vendor| vendor.names.contains(&&*name)) else {
            let mut known: Vec<_> = VENDORS.iter().flat_map(|vendor| vendor.names).copied().collect();
            known.push(CLAUDE_CODE);
            known.sort();
            return Err(format!(
                "unknown live provider {}; known: {}",
                quoted(&name),
                known.join(", ")
            ));
        };
        let model = model.strip_prefix("models/").unwrap_or(model);
        let model = if model.is_empty() { vendor.model } else { model };
        Ok(Choice { vendor, model })
    }

    fn name(&self) -> String {
        format!("{}:{}", self.vendor.names[0], self.model)
    }

    async fn call(&self, config: &Config, http: &Http, parts: &Parts) -> Result<Link, String> {
        let vendor = self.vendor;
        let key = config.api_key(vendor.account).ok_or(vendor.no_key)?;
        let given = config.base_url(vendor.account).map_err(|e| e.to_string())?;
        let address = if given.is_empty() { vendor.address } else { &given };
        if address.is_empty() {
            let name = quoted(&self.name());
            return Err(format!(
                "live provider {name} needs an address: set base_urls.{}",
                vendor.account
            ));
        }
        let can_check = can_check(&parts.finder);
        let brief = Brief {
            model: self.model,
            instructions: &config.words.after(prompt::instructions(parts.platform, can_check)),
            tools: &prompt::tools(can_check),
            silence_ms: config.live_silence_ms,
            speak: parts.speak,
        };
        let url = (vendor.url)(address, self.model);
        let host = host(&url);
        Link::open((vendor.wire)(&brief), &host, dial(http, url, (vendor.key)(key))).await
    }
}

fn google_key(key: &str) -> (&'static str, String) {
    ("x-goog-api-key", key.to_owned())
}

fn bearer(key: &str) -> (&'static str, String) {
    ("authorization", format!("Bearer {key}"))
}

fn dial(http: &Http, url: String, key: (&'static str, String)) -> Dial {
    let line = Rc::new((http.clone(), url, key));
    Box::new(move || {
        let line = line.clone();
        Box::pin(async move {
            let (http, url, (header, key)) = &*line;
            open(http, url, (header, key)).await
        })
    })
}

#[cfg(test)]
mod tests {
    use freefall_live::testing::World;

    use super::*;
    use crate::testing::parts;

    async fn problem(spec: &str, config: &Config) -> String {
        let made = make(spec, config, &Http::new(), parts(World::new().finder(), false)).await;
        made.err().expect("no conversation")
    }

    #[tokio::test]
    async fn says_what_is_missing_in_the_settings() {
        let config = Config::default();
        for (spec, why) in [
            (
                "nope:x",
                "unknown live provider 'nope'; known: claude-code, dashscope, gemini, gemini-duplex, gemini-live, \
                 openai, openai-realtime, qwen, qwen-omni, realtime",
            ),
            ("gemini-live:gemini-live-1", "no Gemini API key (set GEMINI_API_KEY)"),
            (
                "gemini-duplex:gemini-live-duplex-1",
                "no Gemini API key (set GEMINI_API_KEY)",
            ),
            (
                "openai-realtime:gpt-realtime-2.1",
                "no OpenAI API key (set OPENAI_API_KEY)",
            ),
            ("qwen", "no Qwen Cloud API key (set DASHSCOPE_API_KEY)"),
        ] {
            assert_eq!(problem(spec, &config).await, why);
        }
    }

    #[test]
    fn calls_qwen_where_its_model_is() {
        let qwen = Choice::find("qwen").unwrap();
        assert_eq!(
            (qwen.vendor.url)(qwen.vendor.address, qwen.model),
            "https://ap-southeast-1.maas.qwencloudapi.com/api-ws/v1/realtime?model=qwen3.8-omni-flash-realtime"
        );
    }

    #[tokio::test]
    async fn calls_no_address_that_is_wrong() {
        let mut config = Config {
            env: [("OPENAI_API_KEY".to_owned(), "k1".to_owned())].into_iter().collect(),
            ..Config::default()
        };
        for (address, why) in [
            (
                "https://user:secret@gateway.example/v1",
                "base URL for \"openai\" must not contain credentials",
            ),
            (
                "",
                "live provider 'openai-realtime:x' needs an address: set base_urls.openai",
            ),
        ] {
            config.base_urls.insert("openai".into(), address.into());
            assert_eq!(problem("openai:x", &config).await, why);
        }
    }
}
