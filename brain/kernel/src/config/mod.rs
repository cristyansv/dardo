//! Settings, from the lowest priority to the highest: the defaults, the
//! user's file (`~/.config/freefall/config.toml`), `./freefall.toml`, the
//! environment (`FREEFALL_*`) and the command line.
//!
//! Keys are never stored here. The settings only name the environment
//! variable that holds each key.

mod address;
mod env;
mod keys;
mod layers;
mod load;
mod words;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::clock::seconds;
use crate::model::Space;
use crate::online::Online;
use crate::phrases::Phrases;
use address::BASE_URLS;
pub use address::{is_loopback, is_loopback_url};
pub use env::Env;
use keys::KEY_ENVS;
pub use keys::{key_vendor, split_spec};
pub use load::Sources;
pub use words::Words;

/// Who thinks and talks when the user names nobody: Claude Code, with the plan
/// they have. As right and as quick as the larger model (BENCHMARKS.md).
pub const CLAUDE: &str = "claude-code:claude-sonnet-5-6";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RiskCheck {
    /// Ask the decider about every command that changes something.
    Mutating,
    Off,
}

/// When to start transcribing before push to talk ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EarlySpeech {
    /// Only when the voice stays on this computer.
    Auto,
    /// Always; a cloud service may be called twice.
    On,
    Off,
}

/// How the planner writes X Y.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CoordinateSpace {
    /// As the model prefers.
    Auto,
    Pixels,
    Norm1000,
}

impl CoordinateSpace {
    /// The space for a model that prefers `model`.
    pub fn or(self, model: Space) -> Space {
        match self {
            CoordinateSpace::Auto => model,
            CoordinateSpace::Pixels => Space::Pixels,
            CoordinateSpace::Norm1000 => Space::Norm1000,
        }
    }
}

/// Models that keep Ollama's thinking on: all of them, or these.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Think {
    All(bool),
    Models(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ollama {
    pub think: Think,
}

impl Default for Ollama {
    fn default() -> Ollama {
        Ollama {
            think: Think::All(false),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    // Who plans, who judges.
    pub provider: String,
    /// `local`: nobody but the words of the line and of what was asked.
    pub decider: String,
    /// Other specs an MCP caller or a client may pick. An entry without a
    /// model allows any model of that vendor (`egress`).
    pub allowed_providers: Vec<String>,
    pub allowed_deciders: Vec<String>,

    // The planner loop.
    /// Screenshots kept in memory.
    pub ring_size: usize,
    /// Replies to one request. 0: as many as it takes. One that goes round in
    /// circles ends by itself, and the user can stop it.
    pub max_turns: u32,
    /// 0: as long as it takes.
    pub max_seconds: f64,
    pub max_tokens: u32,
    pub frames_per_turn: usize,
    /// How long to wait for the screen to react to an action.
    pub app_response_timeout_s: f64,
    pub coordinate_space: CoordinateSpace,

    // Safety.
    /// 0 to 1; at or above it the user is asked.
    pub risk_threshold: f64,
    pub risk_timeout_s: f64,
    pub risk_check: RiskCheck,
    /// Focusing or typing one plain line into an ordinary named text field
    /// of the accessibility table skips the decider.
    pub risk_fast_path: bool,
    /// Ask before what cannot be undone. Off: an app that can count down shows it,
    /// and it happens unless they stop it; with another one only the shortcuts
    /// that quit and close ask. The deny rules always apply.
    pub confirmations: bool,
    /// Drive mode for a front end that is not of this program (`freefall serve`).
    pub drive_allowed: bool,

    // Voice.
    /// Who hears push to talk. When only `local_stt` is set, that one does.
    pub stt: String,
    /// ISO 639-1. Empty: the recognizer finds it out, and a model on this
    /// computer goes by the languages of the computer.
    pub stt_language: String,
    /// The user's own words, which are written as they write them. Cohere's
    /// model on this computer also hears them where it would have written
    /// something that is like them. In the app those of its settings count.
    pub words: Words,
    /// The speech model on this computer for Live with Claude Code, and for
    /// push to talk when `stt` cannot run. Empty: the first one downloaded.
    pub local_stt: String,
    pub stt_early: EarlySpeech,

    // Live mode.
    /// When Claude Code plans and this is not set, it is the same model.
    /// `off`: there is no Live.
    pub live_provider: String,
    /// Finds what the accessibility table does not name; empty: nothing does.
    pub grounder: String,
    /// Silence that ends an utterance before the live model answers. Claude
    /// Code waits for at least half a second.
    pub live_silence_ms: u32,

    // Models that run as programs or servers of the user's.
    /// An absolute path; empty: a `codex` in a trusted folder.
    pub codex_bin: String,
    pub codex_effort: String,
    pub ollama: Ollama,
    /// Sent to OpenAI-compatible servers when set, such as `none`.
    pub reasoning_effort: String,

    // Files.
    pub runs_dir: PathBuf,
    /// Write one timing log per app session to `runs_dir`.
    pub log_sessions: bool,
    pub data_dir: PathBuf,
    /// Send an app's own notes to the model while it is in front.
    pub app_notes: bool,

    /// The Mac app looks for newer versions of itself on GitHub, and puts them
    /// in its place.
    pub updates: bool,

    pub base_urls: BTreeMap<String, String>,
    pub key_envs: BTreeMap<String, Vec<String>>,

    /// What the user says goes there. Only the app that starts a brain can
    /// record it, and no file asks for that.
    #[serde(skip)]
    pub phrases: Phrases,
    /// The names of the apps on this computer: what the user opens or closes is
    /// heard as one of them. They, too, come only from the app.
    #[serde(skip)]
    pub apps: Words,
    /// The names of the tabs and windows that are open, as of when the user began
    /// to talk: for their ears here and for their orders. Whom they write to is
    /// in them, so no model is told and nothing keeps them.
    #[serde(skip)]
    pub open: Words,
    /// Whether there is internet. The app that starts a brain says it.
    #[serde(skip)]
    pub online: Online,

    #[serde(skip)]
    pub env: Env,
    /// The settings the user chose, as opposed to the defaults.
    #[serde(skip)]
    pub named: BTreeSet<String>,
    /// What is done in another way than the user may expect, and why.
    #[serde(skip)]
    pub notes: Vec<String>,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            provider: CLAUDE.into(),
            decider: "local".into(),
            allowed_providers: vec![],
            allowed_deciders: vec![],
            ring_size: 8,
            max_turns: 0,
            max_seconds: 0.0,
            max_tokens: 600,
            frames_per_turn: 1,
            app_response_timeout_s: 1.5,
            coordinate_space: CoordinateSpace::Auto,
            risk_threshold: 0.6,
            risk_timeout_s: 2.5,
            risk_check: RiskCheck::Mutating,
            risk_fast_path: true,
            confirmations: true,
            drive_allowed: false,
            stt: "cohere:transcribe-2-nano".into(),
            stt_language: String::new(),
            words: Words::default(),
            local_stt: String::new(),
            stt_early: EarlySpeech::Auto,
            live_provider: CLAUDE.into(),
            grounder: String::new(),
            live_silence_ms: 300,
            codex_bin: String::new(),
            codex_effort: "low".into(),
            ollama: Ollama::default(),
            reasoning_effort: String::new(),
            runs_dir: "runs".into(),
            log_sessions: false,
            data_dir: PathBuf::new(),
            app_notes: true,
            updates: true,
            base_urls: BASE_URLS.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            key_envs: KEY_ENVS
                .iter()
                .map(|(k, v)| (k.to_string(), v.iter().map(|s| s.to_string()).collect()))
                .collect(),
            phrases: Phrases::default(),
            apps: Words::default(),
            open: Words::default(),
            online: Online::default(),
            env: Env::default(),
            named: BTreeSet::new(),
            notes: vec![],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError(String);

impl ConfigError {
    pub fn new(message: impl Into<String>) -> ConfigError {
        ConfigError(message.into())
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ConfigError {}

impl Config {
    pub fn ollama_thinks(&self, model: &str) -> bool {
        match &self.ollama.think {
            Think::All(on) => *on,
            Think::Models(models) => models.iter().any(|m| m == model),
        }
    }

    pub fn most_turns(&self) -> u32 {
        match self.max_turns {
            0 => u32::MAX,
            most => most,
        }
    }

    pub fn most_time(&self) -> Duration {
        match self.max_seconds > 0.0 {
            true => seconds(self.max_seconds),
            false => Duration::MAX,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_takes_as_long_as_it_takes() {
        let mut c = Config::default();
        assert_eq!((c.most_turns(), c.most_time()), (u32::MAX, Duration::MAX));
        (c.max_turns, c.max_seconds) = (3, 90.0);
        assert_eq!((c.most_turns(), c.most_time()), (3, Duration::from_secs(90)));
    }

    #[test]
    fn ollama_thinks_for_all_or_some() {
        let with = |think| Config {
            ollama: Ollama { think },
            ..Config::default()
        };
        assert!(with(Think::All(true)).ollama_thinks("b"));
        let some = with(Think::Models(vec!["a".into()]));
        assert!(some.ollama_thinks("a") && !some.ollama_thinks("b"));
    }
}
