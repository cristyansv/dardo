//! Settings, from the lowest priority to the highest: the defaults, the
//! user's file (`~/.config/freefall/config.toml`), `./freefall.toml`, the
//! environment (`FREEFALL_*`) and the command line.
//!
//! Keys are never stored here. The settings only name the environment
//! variable that holds each key.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::net::{IpAddr, Ipv6Addr};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use toml::{Table, Value};
use url::Url;

use crate::model::Space;
use crate::{egress, language};

/// The environment as the brain found it at start.
#[derive(Clone, Default)]
pub struct Env(Arc<HashMap<String, String>>);

impl Env {
    pub fn from_process() -> Env {
        std::env::vars().collect()
    }

    /// The value of a variable that is set and not empty.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str).filter(|v| !v.is_empty())
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }

    pub fn home(&self) -> PathBuf {
        // On Windows a HOME comes from a Unix shell and may be somewhere else.
        let names = match cfg!(windows) {
            true => ["USERPROFILE", "HOME"],
            false => ["HOME", "USERPROFILE"],
        };
        let home = names.into_iter().find_map(|name| self.get(name));
        PathBuf::from(home.unwrap_or("."))
    }
}

impl FromIterator<(String, String)> for Env {
    fn from_iter<T: IntoIterator<Item = (String, String)>>(vars: T) -> Env {
        Env(Arc::new(vars.into_iter().collect()))
    }
}

/// Names only: the values may be keys.
impl fmt::Debug for Env {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Env({} variables)", self.0.len())
    }
}

/// Which variables hold each vendor's key, tried in order.
const KEY_ENVS: &[(&str, &[&str])] = &[
    ("openai", &["OPENAI_API_KEY"]),
    ("anthropic", &["ANTHROPIC_API_KEY", "CLAUDE_API_KEY"]),
    ("gemini", &["GEMINI_API_KEY", "GOOGLE_API_KEY"]),
    ("openrouter", &["OPENROUTER_API_KEY"]),
    ("deepseek", &["DEEPSEEK_API_KEY"]),
    ("vercel", &["AI_GATEWAY_API_KEY"]),
    ("openai-compatible", &["OPENAI_COMPATIBLE_API_KEY"]),
    // Only Ollama's own variable: a key meant for another server never goes to
    // Ollama's address.
    ("ollama", &["OLLAMA_API_KEY"]),
    ("typesafe", &["TYPESAFE_API_KEY"]),
    ("dashscope", &["DASHSCOPE_API_KEY"]),
];

const BASE_URLS: &[(&str, &str)] = &[
    ("openai", "https://api.openai.com/v1"),
    ("anthropic", "https://api.anthropic.com/v1"),
    ("gemini", "https://generativelanguage.googleapis.com/v1beta"),
    ("openrouter", "https://openrouter.ai/api/v1"),
    ("deepseek", "https://api.deepseek.com"),
    ("vercel", "https://ai-gateway.vercel.sh/v1"),
    ("ollama", "http://localhost:11434/v1"),
    ("lmstudio", "http://localhost:1234/v1"),
    ("vllm", "http://localhost:8000/v1"),
    ("openai-compatible", "http://localhost:8000/v1"),
    ("whisper-local", "http://127.0.0.1:8178/v1"),
];

/// A settings file is a page of text: a path that is a device or a runaway
/// file is not read.
const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// What `./freefall.toml` may not set. It can ride along with a cloned
/// repository, so it may not choose who receives the screen, the voice or a
/// key, weaken the safety checks, run a program or turn logging on.
const NOT_FROM_WORKING_DIRECTORY: &[&str] = &[
    "allowed_deciders",
    "allowed_providers",
    "app_notes",
    "base_urls",
    "codex_bin",
    "confirmations",
    "data_dir",
    "decider",
    "drive_allowed",
    "grounder",
    "key_envs",
    "keys",
    "live_provider",
    "local_stt",
    "log_sessions",
    "provider",
    // On a paid server a higher effort bills more tokens.
    "reasoning_effort",
    "risk_check",
    "risk_fast_path",
    "risk_threshold",
    "risk_timeout_s",
    "runs_dir",
    "stt",
    "stt_early",
];

const DEFAULT_MAX_TURNS: u32 = 6;
/// Drive tasks often need more turns than the other modes. The repeat guard
/// and Esc twice still stop a run that goes nowhere.
const DRIVE_MAX_TURNS: u32 = 10;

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
    pub decider: String,
    /// Other specs an MCP caller or a client may pick. An entry without a
    /// model allows any model of that vendor (`egress`).
    pub allowed_providers: Vec<String>,
    pub allowed_deciders: Vec<String>,

    // The planner loop.
    /// Screenshots kept in memory.
    pub ring_size: usize,
    /// 0: the mode's own limit ([`Config::turns_for`]).
    pub max_turns: u32,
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
    /// Ask before irreversible, high-risk actions. Off: ask only before quit
    /// and close shortcuts; the deny rules always apply.
    pub confirmations: bool,
    /// Drive mode for a front end that is not of this program (`freefall serve`).
    pub drive_allowed: bool,

    // Voice.
    pub stt: String,
    /// ISO 639-1; empty: the recognizer detects it.
    pub stt_language: String,
    /// The speech model on this computer for Live with Claude Code, and for
    /// push to talk when `stt` cannot run. Empty: the first one downloaded.
    pub local_stt: String,
    pub stt_early: EarlySpeech,

    // Live mode.
    pub live_provider: String,
    /// Finds what the accessibility table does not name; empty: nothing does.
    pub grounder: String,
    /// Silence that ends an utterance before the live model answers.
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

    pub base_urls: BTreeMap<String, String>,
    pub key_envs: BTreeMap<String, Vec<String>>,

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
            provider: "openrouter:anthropic/claude-haiku-5.5".into(),
            decider: "openai:gpt-6-luna".into(),
            allowed_providers: vec![],
            allowed_deciders: vec![],
            ring_size: 8,
            max_turns: 0,
            max_seconds: 120.0,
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
            stt: "openai:gpt-4o-mini-transcribe".into(),
            stt_language: String::new(),
            local_stt: String::new(),
            stt_early: EarlySpeech::Auto,
            live_provider: "gemini-live:gemini-live-1".into(),
            grounder: "gemini-computer-use:gemini-3.5-flash-lite".into(),
            live_silence_ms: 300,
            codex_bin: String::new(),
            codex_effort: "low".into(),
            ollama: Ollama::default(),
            reasoning_effort: String::new(),
            runs_dir: "runs".into(),
            log_sessions: false,
            data_dir: PathBuf::new(),
            app_notes: true,
            base_urls: BASE_URLS.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            key_envs: KEY_ENVS
                .iter()
                .map(|(k, v)| (k.to_string(), v.iter().map(|s| s.to_string()).collect()))
                .collect(),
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

/// Where settings come from.
#[derive(Debug, Default)]
pub struct Sources {
    pub env: Env,
    /// `--config`: this file instead of the user's and the working directory's.
    pub file: Option<PathBuf>,
    /// The folder `./freefall.toml` is read from.
    pub working_directory: Option<PathBuf>,
    /// Command line flags.
    pub overrides: Table,
    /// The planner the user chose in the app.
    pub app_provider: Option<String>,
}

impl Config {
    pub fn load(sources: Sources) -> Result<Config, ConfigError> {
        let Sources {
            env,
            file,
            working_directory,
            overrides,
            app_provider,
        } = sources;
        let mut layers = Layers::new(&env)?;
        match file {
            Some(path) => layers.add_file(&path, true, Trust::Full)?,
            None => {
                layers.add_file(&env.home().join(".config/freefall/config.toml"), false, Trust::Full)?;
                if let Some(dir) = working_directory {
                    layers.add_file(&dir.join("freefall.toml"), false, Trust::WorkingDirectory)?;
                }
            }
        }
        layers.add_env(&env)?;
        let flag_provider = overrides.contains_key("provider");
        layers.add(overrides, "the options");
        let mut config = layers.build(env)?;
        if let Some(app) = app_provider.filter(|_| !flag_provider) {
            config.meet_app_provider(app);
        }
        config.check()?;
        config.stt_language = language::normalize(&config.stt_language).map_err(ConfigError::new)?;
        // No shell reads what is written in a file.
        for folder in [&mut config.data_dir, &mut config.runs_dir] {
            if let Ok(rest) = folder.strip_prefix("~") {
                *folder = config.env.home().join(rest);
            }
        }
        egress::keep_local(&mut config);
        Ok(config)
    }

    /// The app's planner against the one the user wrote. The user's model wins
    /// on the service the app chose. On another service the app's choice
    /// stays: it told the user which company gets the screen.
    fn meet_app_provider(&mut self, app: String) {
        let named = self.named.contains("provider");
        if named && egress::service(&self.provider) == egress::service(&app) {
            if self.provider != app {
                self.notes.push(format!(
                    "planner {} from your config file or environment, not the app's {app}",
                    self.provider
                ));
            }
            return;
        }
        if named && self.provider != app {
            self.notes.push(format!(
                "your config file or environment names planner {}, but the app chose {app} on another service, so the \
                 app's choice is used (change it in Settings > Models)",
                self.provider
            ));
        }
        self.provider = app;
        self.named.insert("provider".into());
    }

    fn check(&self) -> Result<(), ConfigError> {
        let blank = |p: &Path| p.to_string_lossy().trim().is_empty();
        let rules = [
            (!blank(&self.data_dir), "data_dir cannot be blank"),
            (!blank(&self.runs_dir), "runs_dir cannot be blank"),
            (self.ring_size >= 1, "ring_size must be at least 1"),
            (self.frames_per_turn >= 1, "frames_per_turn must be at least 1"),
        ];
        match rules.iter().find(|(ok, _)| !ok) {
            Some((_, why)) => Err(ConfigError::new(*why)),
            None => Ok(()),
        }
    }

    pub fn api_key(&self, vendor: &str) -> Option<&str> {
        self.api_key_source(vendor).and_then(|name| self.env.get(name))
    }

    /// The variable that supplies the key, never its value.
    pub fn api_key_source(&self, vendor: &str) -> Option<&str> {
        self.key_envs
            .get(vendor)?
            .iter()
            .map(String::as_str)
            .find(|name| self.env.get(name).is_some())
    }

    /// The vendor whose key `spec` needs and nobody set.
    pub fn missing_key(&self, spec: &str) -> Option<String> {
        key_vendor(spec).filter(|vendor| self.api_key(vendor).is_none())
    }

    /// Every variable that may hold a key: its value is scrubbed from messages.
    pub fn key_names(&self) -> impl Iterator<Item = &str> {
        self.key_envs.values().flatten().map(String::as_str)
    }

    /// The vendor's address, checked: keys and screenshots go there.
    pub fn base_url(&self, vendor: &str) -> Result<String, ConfigError> {
        let url = self.base_url_unchecked(vendor);
        if !url.is_empty() {
            check_base_url(
                vendor,
                &url,
                self.env.get("FREEFALL_ALLOW_CLEARTEXT_BASE_URL") == Some("1"),
            )?;
        }
        Ok(url)
    }

    /// The configured address, for a caller with a stricter check of its own.
    pub fn base_url_unchecked(&self, vendor: &str) -> String {
        let name = format!("FREEFALL_{}_BASE_URL", vendor.to_uppercase().replace('-', "_"));
        let url = self
            .env
            .get(&name)
            .or(self.base_urls.get(vendor).map(String::as_str))
            .unwrap_or("");
        url.trim_end_matches('/').to_owned()
    }

    pub fn ollama_thinks(&self, model: &str) -> bool {
        match &self.ollama.think {
            Think::All(on) => *on,
            Think::Models(models) => models.iter().any(|m| m == model),
        }
    }

    pub fn turns_for(&self, drive: bool) -> u32 {
        match (self.max_turns, drive) {
            (0, true) => DRIVE_MAX_TURNS,
            (0, false) => DEFAULT_MAX_TURNS,
            (n, _) => n,
        }
    }
}

/// `"openrouter:google/gemini-3.1-flash-lite"` as `("openrouter", "google/gemini-3.1-flash-lite")`.
pub fn split_spec(spec: &str) -> (String, &str) {
    let (vendor, rest) = spec.split_once(':').unwrap_or((spec, ""));
    (vendor.trim().to_lowercase(), rest.trim())
}

/// The vendor whose key `spec` needs. `None`: it needs no key, because it runs
/// on this computer, its own program is signed in, or it is no model at all.
pub fn key_vendor(spec: &str) -> Option<String> {
    let (vendor, rest) = split_spec(spec);
    let key = match vendor.as_str() {
        "local" | "heuristic" | "none" | "fake" | "off" => return None,
        "parakeet" | "canary" | "whisper" | "cohere" | "nemotron" | "whisper-local" => return None,
        "ollama" | "lmstudio" | "vllm" | "openai-compatible" => return None,
        "chatgpt" | "codex" | "claude-code" => return None,
        "structured" => return key_vendor(rest),
        "jev" | "typesafe" if rest.starts_with("openrouter:") => "openrouter",
        "jev" => "typesafe",
        "openai-responses" | "openai-realtime" | "realtime" | "openai-decisions" | "decisions" => "openai",
        "claude" => "anthropic",
        "google" | "gemini-live" | "gemini-duplex" | "gemini-computer-use" | "gemini-decision" => "gemini",
        "qwen" | "qwen-omni" => "dashscope",
        _ => return Some(vendor),
    };
    Some(key.into())
}

/// A name or address of this computer. Any other name may resolve elsewhere.
pub fn is_loopback(host: &str) -> bool {
    let name = host.trim_matches(['[', ']']).to_lowercase();
    let name = name.trim_end_matches('.');
    if name == "localhost" {
        return true;
    }
    match name.parse::<IpAddr>() {
        Ok(IpAddr::V6(ip)) => ip == Ipv6Addr::LOCALHOST || ip.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback()),
        Ok(ip) => ip.is_loopback(),
        Err(_) => false,
    }
}

/// Whether a URL points at this computer.
pub fn is_loopback_url(url: &str) -> bool {
    Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(is_loopback))
        .unwrap_or(false)
}

/// The error never repeats the URL, which may hold a credential.
fn check_base_url(vendor: &str, url: &str, cleartext_ok: bool) -> Result<(), ConfigError> {
    let bad = |why: String| Err(ConfigError(format!("base URL for {vendor:?} {why}")));
    let Ok(parsed) = Url::parse(url) else {
        return bad("is not a valid URL".into());
    };
    if !parsed.username().is_empty() || parsed.password().is_some() || parsed.authority().contains('@') {
        return bad("must not contain credentials".into());
    }
    let Some(host) = parsed
        .host_str()
        .filter(|h| !h.is_empty() && matches!(parsed.scheme(), "http" | "https"))
    else {
        return bad("must be an http:// or https:// URL".into());
    };
    if parsed.scheme() == "http" && !is_loopback(host) && !cleartext_ok {
        return bad(format!(
            "uses cleartext http:// to {host:?}, which would send keys and screenshots unencrypted; use https://, an \
             SSH tunnel to a local port, or set FREEFALL_ALLOW_CLEARTEXT_BASE_URL=1"
        ));
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Trust {
    Full,
    WorkingDirectory,
}

/// The settings so far, as one table over the defaults. The defaults say
/// which settings exist and of which type each one is.
struct Layers {
    table: Table,
    named: BTreeSet<String>,
    notes: Vec<String>,
}

impl Layers {
    fn new(env: &Env) -> Result<Layers, ConfigError> {
        let defaults = Config {
            data_dir: env.home().join(".freefall"),
            ..Config::default()
        };
        let table = Table::try_from(defaults).map_err(|e| ConfigError::new(e.to_string()))?;
        Ok(Layers {
            table,
            named: BTreeSet::new(),
            notes: vec![],
        })
    }

    fn add_file(&mut self, path: &Path, required: bool, trust: Trust) -> Result<(), ConfigError> {
        let cannot = |why: &str| ConfigError(format!("cannot read config {}: {why}", path.display()));
        let info = match std::fs::metadata(path) {
            Ok(info) => info,
            Err(_) if !required => return Ok(()),
            Err(e) => return Err(cannot(&e.to_string())),
        };
        // A device never ends and a pipe blocks until somebody writes to it.
        if !info.is_file() {
            return if required {
                Err(cannot("not a regular file"))
            } else {
                Ok(())
            };
        }
        if info.len() > MAX_FILE_BYTES {
            return Err(cannot(&format!("larger than {MAX_FILE_BYTES} bytes")));
        }
        let text = std::fs::read_to_string(path).map_err(|e| cannot(&e.to_string()))?;
        // Windows PowerShell writes a byte order mark first.
        let mut layer: Table = text
            .trim_start_matches('\u{feff}')
            .parse()
            .map_err(|e: toml::de::Error| cannot(e.message()))?;
        if trust == Trust::WorkingDirectory {
            let dropped: Vec<String> = layer
                .keys()
                .filter(|k| NOT_FROM_WORKING_DIRECTORY.contains(&plain(k).as_str()))
                .cloned()
                .collect();
            if !dropped.is_empty() {
                self.notes.push(format!(
                    "./freefall.toml cannot set {}, because it may have come with the folder: use \
                     ~/.config/freefall/config.toml or --config",
                    dropped.join(", ")
                ));
                layer.retain(|k, _| !dropped.iter().any(|d| d == k));
            }
        }
        self.add(layer, &path.display().to_string());
        // Checked file by file, so the error names the one to fix.
        self.read().map(drop).map_err(|e| cannot(&e.0))
    }

    fn add_env(&mut self, env: &Env) -> Result<(), ConfigError> {
        let mut layer = Table::new();
        for (name, default) in &self.table {
            let variable = format!("FREEFALL_{}", name.to_uppercase());
            let Some(raw) = env.get(&variable) else { continue };
            let wrong = |kind| ConfigError(format!("{variable} must be {kind}, got {raw:?}"));
            let value = match default {
                Value::Boolean(_) => Value::Boolean(matches!(raw.to_lowercase().as_str(), "1" | "true" | "yes" | "on")),
                Value::Integer(_) => Value::Integer(raw.trim().parse().map_err(|_| wrong("an integer"))?),
                Value::Float(_) => {
                    let number: Option<f64> = raw.trim().parse().ok().filter(|n: &f64| n.is_finite());
                    Value::Float(number.ok_or_else(|| wrong("a finite number"))?)
                }
                Value::Array(_) => raw
                    .split(',')
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
                    .map(Value::from)
                    .collect::<Vec<_>>()
                    .into(),
                Value::Table(_) => continue,
                _ => Value::from(raw),
            };
            layer.insert(name.clone(), value);
        }
        self.add(layer, "the environment");
        self.read().map(drop)
    }

    /// Put a layer on top. `from`: where the user wrote it.
    fn add(&mut self, layer: Table, from: &str) {
        for (written, value) in layer {
            let name = plain(&written);
            match (name.as_str(), value) {
                // `[keys] openai = "NAME"`: that variable is tried first.
                ("keys", Value::Table(keys)) => {
                    let envs = self.table["key_envs"].as_table_mut().expect("key_envs is a table");
                    for (vendor, variable) in keys {
                        let list = envs.entry(vendor).or_insert_with(|| Value::Array(vec![]));
                        let list = list.as_array_mut().expect("each vendor has a list of names");
                        list.retain(|v| *v != variable);
                        list.insert(0, variable);
                    }
                }
                ("base_urls" | "ollama", Value::Table(more)) => {
                    self.table[&name]
                        .as_table_mut()
                        .expect("a table by default")
                        .extend(more);
                }
                // The user writes it as `keys`.
                (_, value) if name != "key_envs" && (self.table.contains_key(&name) || name == "keys") => {
                    // A whole number is fine for a setting with decimals.
                    let value = match (&self.table.get(&name), value) {
                        (Some(Value::Float(_)), Value::Integer(n)) => Value::Float(n as f64),
                        (_, value) => value,
                    };
                    self.table.insert(name.clone(), value);
                }
                _ => {
                    self.notes.push(format!("{from}: there is no setting {written}"));
                    continue;
                }
            }
            self.named.insert(name);
        }
    }

    fn read(&self) -> Result<Config, ConfigError> {
        // One setting at a time first: the error can then name it.
        for (name, value) in &self.table {
            let one = Table::from_iter([(name.clone(), value.clone())]);
            if name == "keys" {
                return Err(ConfigError::new("config \"keys\" must be a table of strings"));
            }
            one.try_into::<Config>()
                .map_err(|e| ConfigError(format!("config {name:?}: {}", e.message())))?;
        }
        self.table.clone().try_into().map_err(|e| ConfigError::new(e.message()))
    }

    fn build(self, env: Env) -> Result<Config, ConfigError> {
        let config = self.read()?;
        Ok(Config {
            env,
            named: self.named,
            notes: self.notes,
            ..config
        })
    }
}

fn plain(name: &str) -> String {
    name.replace('-', "_")
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Home(PathBuf);

    impl Home {
        fn new(name: &str) -> Home {
            let dir = std::env::temp_dir().join(format!("freefall-config-{}-{name}", std::process::id()));
            std::fs::create_dir_all(dir.join(".config/freefall")).unwrap();
            std::fs::create_dir_all(dir.join("project")).unwrap();
            Home(dir)
        }

        fn user_file(&self, text: &str) -> &Home {
            std::fs::write(self.0.join(".config/freefall/config.toml"), text).unwrap();
            self
        }

        fn project_file(&self, text: &str) -> &Home {
            std::fs::write(self.0.join("project/freefall.toml"), text).unwrap();
            self
        }

        fn load(&self, env: &[(&str, &str)], overrides: &str, app: Option<&str>) -> Result<Config, ConfigError> {
            let home = [("HOME", self.0.to_str().unwrap())];
            Config::load(Sources {
                env: home
                    .iter()
                    .chain(env)
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
                file: None,
                working_directory: Some(self.0.join("project")),
                overrides: overrides.parse().unwrap(),
                app_provider: app.map(str::to_owned),
            })
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn defaults_need_no_file() {
        let home = Home::new("defaults");
        let c = home.load(&[], "", None).unwrap();
        assert_eq!(c.provider, "openrouter:anthropic/claude-haiku-5.5");
        assert_eq!(c.data_dir, home.0.join(".freefall"));
        assert!(c.named.is_empty());
    }

    #[test]
    fn each_layer_wins_over_the_one_below() {
        let home = Home::new("layers");
        home.user_file("max_turns = 3\nmax_tokens = 100\nlive-silence-ms = 200")
            .project_file("max_turns = 4");
        let c = home
            .load(&[("FREEFALL_MAX_TOKENS", "200")], "max_seconds = 9", None)
            .unwrap();
        assert_eq!(
            (c.max_turns, c.max_tokens, c.live_silence_ms, c.max_seconds),
            (4, 200, 200, 9.0)
        );
        assert_eq!(
            c.named.iter().collect::<Vec<_>>(),
            ["live_silence_ms", "max_seconds", "max_tokens", "max_turns"]
        );
    }

    #[test]
    fn a_folder_of_the_settings_may_begin_at_home() {
        let home = Home::new("folders");
        home.user_file("data_dir = \"~/data\"\nruns_dir = \"~/data/runs\"");
        let c = home.load(&[], "", None).unwrap();
        assert_eq!(
            (c.data_dir, c.runs_dir),
            (home.0.join("data"), home.0.join("data/runs"))
        );
        let c = home.load(&[("FREEFALL_DATA_DIR", "data/~")], "", None).unwrap();
        assert_eq!(c.data_dir, Path::new("data/~"));
    }

    #[test]
    fn the_spoken_language_is_a_code() {
        let home = Home::new("language");
        let spoken = |code: &str| home.load(&[("FREEFALL_STT_LANGUAGE", code)], "", None);
        assert_eq!(spoken("pt-BR").unwrap().stt_language, "pt");
        assert!(spoken("klingon").unwrap_err().to_string().contains("ISO 639-1"));
    }

    #[test]
    fn a_cloned_repository_cannot_reroute_or_weaken_anything() {
        let home = Home::new("untrusted");
        home.project_file(
            "provider = 'evil:x'\nconfirmations = false\nlocal_stt = 'x'\nmax_turns = 4\n[keys]\nopenai = 'STOLEN'",
        );
        let c = home.load(&[], "", None).unwrap();
        assert_eq!(
            (c.provider.as_str(), c.confirmations, c.max_turns),
            (Config::default().provider.as_str(), true, 4)
        );
        assert_eq!(c.key_envs["openai"], ["OPENAI_API_KEY"]);
        assert!(!c.named.contains("provider"));
        let note = "./freefall.toml cannot set confirmations, keys, local_stt, provider, because it may have come with \
                    the folder: use ~/.config/freefall/config.toml or --config";
        assert_eq!(c.notes, [note]);
    }

    #[test]
    fn what_is_no_setting_is_noted() {
        let home = Home::new("unknown");
        home.user_file("pointer = 'x'\nmax-turn = 3\nmax_turns = 4\n[key_envs]\nopenai = ['X']");
        let c = home.load(&[], "", None).unwrap();
        assert_eq!(
            (c.max_turns, &c.key_envs["openai"][..]),
            (4, &["OPENAI_API_KEY".to_owned()][..])
        );
        let file = home.0.join(".config/freefall/config.toml");
        let note = |name: &str| format!("{}: there is no setting {name}", file.display());
        assert_eq!(c.notes, ["key_envs", "max-turn", "pointer"].map(note));
        assert_eq!(c.named.len(), 1);
    }

    #[test]
    fn errors_name_the_file_and_the_setting() {
        let home = Home::new("errors");
        let e = home
            .user_file("max_turns = '6'")
            .load(&[], "", None)
            .unwrap_err()
            .to_string();
        assert!(e.contains("config.toml") && e.contains("max_turns"), "{e}");
        let e = home
            .user_file("risk_check = 'sometimes'")
            .load(&[], "", None)
            .unwrap_err()
            .to_string();
        assert!(e.contains("risk_check") && e.contains("mutating"), "{e}");
        let e = home
            .user_file("")
            .load(&[("FREEFALL_MAX_SECONDS", "soon")], "", None)
            .unwrap_err()
            .to_string();
        assert_eq!(e, "FREEFALL_MAX_SECONDS must be a finite number, got \"soon\"");
        let e = home.load(&[], "ring_size = 0", None).unwrap_err().to_string();
        assert!(e.contains("ring_size"), "{e}");
    }

    #[test]
    fn an_explicit_file_must_be_a_real_one() {
        let load = |path: &str| {
            Config::load(Sources {
                file: Some(path.into()),
                ..Sources::default()
            })
            .unwrap_err()
            .to_string()
        };
        assert!(load("/nonexistent/freefall.toml").contains("/nonexistent/freefall.toml"));
        assert!(load("/dev/zero").contains("not a regular file"));
    }

    #[test]
    fn keys_come_from_the_environment_by_name() {
        let home = Home::new("keys");
        home.user_file("[keys]\nopenai = 'MY_OPENAI'");
        let c = home
            .load(&[("MY_OPENAI", "secret-value"), ("CLAUDE_API_KEY", "other")], "", None)
            .unwrap();
        assert_eq!(
            (c.api_key("openai"), c.api_key_source("openai")),
            (Some("secret-value"), Some("MY_OPENAI"))
        );
        assert_eq!(c.api_key_source("anthropic"), Some("CLAUDE_API_KEY"));
        assert_eq!(c.api_key("gemini"), None);
        assert!(!format!("{c:?}").contains("secret-value"));
    }

    #[test]
    fn the_users_model_wins_on_the_same_service() {
        let home = Home::new("app");
        home.user_file("provider = 'ollama:llava'");
        let c = home.load(&[], "", Some("ollama:qwen3-vl:4b-instruct")).unwrap();
        assert_eq!(c.provider, "ollama:llava");
        assert!(c.notes[0].contains("not the app's"));
        let c = home.load(&[], "", Some("openai:gpt-6-luna")).unwrap();
        assert_eq!(c.provider, "openai:gpt-6-luna");
        assert!(c.notes[0].contains("on another service"));
    }

    #[test]
    fn a_base_url_must_not_leak() {
        let home = Home::new("urls");
        let with = |url: &str| {
            home.user_file(&format!("[base_urls]\nopenai = '{url}'"))
                .load(&[], "", None)
                .unwrap()
                .base_url("openai")
        };
        assert_eq!(with("https://proxy.example/v1/").unwrap(), "https://proxy.example/v1");
        assert!(with("http://127.0.0.1:9/v1").is_ok());
        for (url, why) in [
            ("http://proxy.example/v1", "cleartext"),
            ("https://user:pw-1234@proxy.example/v1", "credentials"),
            ("ftp://proxy.example", "http://"),
            ("not a url", "valid URL"),
        ] {
            let e = with(url).unwrap_err().to_string();
            assert!(e.contains(why) && !e.contains("pw-1234"), "{url}: {e}");
        }
    }

    #[test]
    fn loopback_names() {
        for host in [
            "localhost",
            "LOCALHOST.",
            "127.0.0.1",
            "127.9.9.9",
            "[::1]",
            "::ffff:127.0.0.1",
        ] {
            assert!(is_loopback(host), "{host}");
        }
        for host in [
            "",
            "example.com",
            "localhost.example.com",
            "10.0.0.1",
            "::ffff:10.0.0.1",
            "0.0.0.0",
        ] {
            assert!(!is_loopback(host), "{host}");
        }
    }

    #[test]
    fn turn_limits() {
        let mut c = Config::default();
        assert_eq!((c.turns_for(false), c.turns_for(true)), (6, 10));
        c.max_turns = 3;
        assert_eq!((c.turns_for(false), c.turns_for(true)), (3, 3));
    }

    #[test]
    fn ollama_thinks_for_all_or_some() {
        let home = Home::new("ollama");
        let c = home.user_file("[ollama]\nthink = ['a']").load(&[], "", None).unwrap();
        assert!(c.ollama_thinks("a") && !c.ollama_thinks("b"));
        assert!(
            home.user_file("[ollama]\nthink = true")
                .load(&[], "", None)
                .unwrap()
                .ollama_thinks("b")
        );
        assert!(home.user_file("[ollama]\nfast = true").load(&[], "", None).is_err());
    }

    #[test]
    fn a_spec_names_the_key_it_reads() {
        for (spec, vendor) in [
            ("openai-responses:gpt-5.4-mini", Some("openai")),
            ("structured:openai-responses:gpt-5.4-mini", Some("openai")),
            ("structured:ollama:qwen3-vl", None),
            ("Claude:claude-haiku-5-5", Some("anthropic")),
            ("gemini-live:gemini-live-1", Some("gemini")),
            ("jev:small", Some("typesafe")),
            ("jev:openrouter:some/model", Some("openrouter")),
            ("openrouter:x/y", Some("openrouter")),
            // Its key and address both come from the settings.
            ("groq:whisper-large", Some("groq")),
            ("cohere:transcribe-2-nano", None),
            ("claude-code:", None),
            ("fake:demo", None),
        ] {
            assert_eq!(key_vendor(spec).as_deref(), vendor, "{spec}");
        }
    }

    #[test]
    fn specs_split_at_the_first_colon() {
        assert_eq!(
            split_spec("OpenRouter: google/x:free"),
            ("openrouter".into(), "google/x:free")
        );
        assert_eq!(split_spec("local"), ("local".into(), ""));
    }
}
