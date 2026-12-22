//! The settings of every place they come from, one put over the other.

use std::collections::BTreeSet;
use std::path::Path;

use toml::{Table, Value};

use super::{Config, ConfigError, Env};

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
    "updates",
    // A model reads them.
    "words",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Trust {
    Full,
    WorkingDirectory,
}

/// The settings so far, as one table over the defaults. The defaults say
/// which settings exist and of which type each one is.
pub(super) struct Layers {
    table: Table,
    named: BTreeSet<String>,
    notes: Vec<String>,
}

impl Layers {
    pub(super) fn new(env: &Env) -> Result<Layers, ConfigError> {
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

    pub(super) fn add_file(&mut self, path: &Path, required: bool, trust: Trust) -> Result<(), ConfigError> {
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

    pub(super) fn add_env(&mut self, env: &Env) -> Result<(), ConfigError> {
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
    pub(super) fn add(&mut self, layer: Table, from: &str) {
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

    pub(super) fn build(self, env: Env) -> Result<Config, ConfigError> {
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
