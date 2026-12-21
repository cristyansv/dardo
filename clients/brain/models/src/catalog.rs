//! The public model lists of OpenRouter and Vercel AI Gateway, to find the
//! models that can drive Freefall: they take images and call tools.
//!
//! The list is asked for without a key and kept for a day in the data folder.
//! When the network fails, the copy is used whatever its age.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::str::FromStr;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use freefall_http::{Http, json_body};
use freefall_kernel::config::ConfigError;
use freefall_kernel::{Config, ModelError};
use serde::{Deserialize, Serialize, Serializer};
use serde_json::{Value, json};

const LIMIT: Duration = Duration::from_secs(15);
const FRESH_SECONDS: f64 = 24.0 * 3600.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Vendor {
    OpenRouter,
    Vercel,
}

impl Vendor {
    pub fn as_str(self) -> &'static str {
        match self {
            Vendor::OpenRouter => "openrouter",
            Vendor::Vercel => "vercel",
        }
    }
}

impl FromStr for Vendor {
    type Err = ConfigError;

    fn from_str(name: &str) -> Result<Vendor, ConfigError> {
        let vendor = [Vendor::OpenRouter, Vendor::Vercel]
            .into_iter()
            .find(|v| v.as_str() == name);
        vendor.ok_or_else(|| {
            ConfigError::new(format!(
                "no public catalog for {name:?}; pick one of: openrouter, vercel"
            ))
        })
    }
}

/// As `freefall models --json` prints it for the app.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Catalog {
    pub vendor: Vendor,
    /// Seconds since 1970.
    #[serde(serialize_with = "as_date")]
    pub fetched_at: f64,
    /// Where it came from, in words.
    pub source: String,
    pub models: Vec<Listed>,
}

/// A model that writes text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Listed {
    pub id: String,
    pub name: String,
    pub vision: bool,
    pub tools: bool,
    pub context: u64,
    /// It passed the Freefall benchmark. That list comes with the app, so a
    /// saved copy does not decide it.
    #[serde(skip_deserializing)]
    pub tested: bool,
}

impl Catalog {
    /// Leaves out the models that lack something the user asks for.
    pub fn keep(&mut self, vision: bool, tools: bool) {
        self.models.retain(|m| (m.vision || !vision) && (m.tools || !tools));
    }

    /// `2026-12-21 23:15 UTC`.
    pub fn date(&self) -> String {
        date(self.fetched_at)
    }
}

/// The list from today's copy or, with `refresh` or without one, from the
/// network.
pub async fn load(vendor: Vendor, config: &Config, http: &Http, refresh: bool) -> Result<Catalog, ModelError> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    load_at(vendor, config, http, refresh, now.as_secs_f64()).await
}

async fn load_at(vendor: Vendor, config: &Config, http: &Http, refresh: bool, now: f64) -> Result<Catalog, ModelError> {
    let base_url = config
        .base_url(vendor.as_str())
        .map_err(|e| ModelError::other(e.to_string()))?;
    let path = config
        .data_dir
        .join("catalog")
        .join(vendor.as_str())
        .with_extension("json");
    let saved = read(&path);
    let mut catalog = match saved {
        Some(saved) if !refresh && (0.0..FRESH_SECONDS).contains(&(now - saved.fetched_at)) => Catalog {
            vendor,
            fetched_at: saved.fetched_at,
            source: "cache".into(),
            models: saved.models,
        },
        saved => match (fetch(vendor, &base_url, http).await, saved) {
            (Ok(models), _) => {
                let kept = write(&path, now, &models).is_ok();
                let source = if kept {
                    "network"
                } else {
                    "network (cache write failed)"
                };
                Catalog {
                    vendor,
                    fetched_at: now,
                    source: source.into(),
                    models,
                }
            }
            (Err(why), Some(saved)) => {
                let source = format!("stale cache (network failed: {why})");
                Catalog {
                    vendor,
                    fetched_at: saved.fetched_at,
                    source,
                    models: saved.models,
                }
            }
            (Err(why), None) => {
                return Err(ModelError::other(format!(
                    "could not fetch the {} catalog ({why}) and there is no cached copy",
                    vendor.as_str()
                )));
            }
        },
    };
    mark_tested(&mut catalog.models, &tested(vendor));
    Ok(catalog)
}

async fn fetch(vendor: Vendor, base_url: &str, http: &Http) -> Result<Vec<Listed>, ModelError> {
    let request = http
        .get(&format!("{base_url}/models"))
        .header("accept", "application/json")
        .timeout(LIMIT);
    let answer = json_body(http.send(request).await?).await?;
    let models = answer["data"]
        .as_array()
        .ok_or_else(|| ModelError::other("no model list in the answer"))?;
    let mut models: Vec<Listed> = models.iter().filter_map(|m| listed(vendor, m)).collect();
    models.sort_unstable_by(|a, b| a.id.cmp(&b.id));
    Ok(models)
}

/// `None` for a model that makes pictures, video or numbers.
fn listed(vendor: Vendor, model: &Value) -> Option<Listed> {
    let (modalities, reads, writes, context) = match vendor {
        Vendor::OpenRouter => (
            &model["architecture"],
            "input_modalities",
            "output_modalities",
            "context_length",
        ),
        Vendor::Vercel => (&model["modalities"], "input", "output", "context_window"),
    };
    let (reads, writes) = (&modalities[reads], &modalities[writes]);
    let writes_text = has(writes, "text") || writes.as_array().is_none_or(Vec::is_empty);
    let kind = &model["type"];
    if !writes_text || !(kind.is_null() || kind == "language") {
        return None;
    }
    let id = model["id"].as_str().filter(|id| !id.trim().is_empty())?;
    Some(Listed {
        id: id.into(),
        name: model["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(id).into(),
        vision: has(reads, "image") || has(&model["tags"], "vision"),
        tools: has(&model["supported_parameters"], "tools") || has(&model["tags"], "tool-use"),
        context: model[context].as_u64().unwrap_or(0),
        tested: false,
    })
}

fn has(list: &Value, word: &str) -> bool {
    list.as_array().is_some_and(|l| l.iter().any(|w| w == word))
}

/// Ids are added to that file by hand, after a model passed the benchmark.
fn tested(vendor: Vendor) -> Vec<String> {
    #[derive(Deserialize)]
    struct Tested {
        models: HashMap<Vendor, Vec<String>>,
    }
    let file = include_str!("../../../../src/freefall/tested_models.json");
    let mut tested: Tested = serde_json::from_str(file).expect("a test reads it");
    tested.models.remove(&vendor).unwrap_or_default()
}

fn mark_tested(models: &mut [Listed], tested: &[String]) {
    for model in models {
        model.tested = tested.contains(&model.id);
    }
}

#[derive(Deserialize)]
struct Saved {
    fetched_at: f64,
    models: Vec<Listed>,
}

/// Any field that is not as it should be makes the copy useless: a capability
/// written as the text "false" would pass for one.
fn read(path: &Path) -> Option<Saved> {
    let saved: Saved = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    saved.models.iter().all(|m| !m.id.trim().is_empty()).then_some(saved)
}

/// Another refresh may write at the same time: each has a file of its own and
/// only a whole one takes the place of the copy.
fn write(path: &Path, fetched_at: f64, models: &[Listed]) -> io::Result<()> {
    let folder = path.parent().expect("it is inside the data folder");
    fs::create_dir_all(folder)?;
    let mut file = tempfile::NamedTempFile::new_in(folder)?;
    file.write_all(
        json!({"fetched_at": fetched_at, "models": models})
            .to_string()
            .as_bytes(),
    )?;
    file.persist(path)?;
    Ok(())
}

fn as_date<S: Serializer>(seconds: &f64, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&date(*seconds))
}

fn date(seconds: f64) -> String {
    let minutes = (seconds / 60.0).floor() as i64;
    let (year, month, day) = civil(minutes.div_euclid(24 * 60));
    let minute = minutes.rem_euclid(24 * 60);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        minute / 60,
        minute % 60
    )
}

/// The calendar date of a day counted from 1970 (Howard Hinnant's
/// `civil_from_days`). It counts in years that start in March, so the leap
/// day is the last one.
fn civil(day: i64) -> (i64, i64, i64) {
    let day = day + 719_468;
    let (era, day) = (day.div_euclid(146_097), day.rem_euclid(146_097));
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let date = day - (153 * month + 2) / 5 + 1;
    let (month, next) = if month < 10 { (month + 3, 0) } else { (month - 9, 1) };
    (year + era * 400 + next, month, date)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::env;
    use freefall_http::testing::{Answer, StubServer};
    use tempfile::TempDir;

    const DAY: f64 = FRESH_SECONDS;
    const T0: f64 = 1_797_000_000.0;

    /// A data folder and a server that gives `answers` in turn.
    struct Setup {
        folder: TempDir,
        server: StubServer,
        config: Config,
    }

    fn setup(answers: impl IntoIterator<Item = Answer>) -> Setup {
        let (folder, server) = (tempfile::tempdir().unwrap(), StubServer::start(answers));
        let env = env(&[
            ("FREEFALL_OPENROUTER_BASE_URL", &server.url("/api/v1")),
            ("FREEFALL_VERCEL_BASE_URL", &server.url("/v1")),
            ("OPENROUTER_API_KEY", "sk-or-test-not-real"),
            ("AI_GATEWAY_API_KEY", "vck_test-not-real"),
        ]);
        let config = Config {
            data_dir: folder.path().into(),
            env,
            ..Config::default()
        };
        Setup { folder, server, config }
    }

    impl Setup {
        async fn load(&self, vendor: Vendor, refresh: bool, now: f64) -> Result<Catalog, String> {
            load_at(vendor, &self.config, &Http::new(), refresh, now)
                .await
                .map_err(|e| e.to_string())
        }

        fn copy(&self) -> std::path::PathBuf {
            self.folder.path().join("catalog/openrouter.json")
        }

        fn save(&self, fetched_at: f64, models: Value) {
            fs::create_dir_all(self.copy().parent().unwrap()).unwrap();
            fs::write(
                self.copy(),
                json!({"fetched_at": fetched_at, "models": models}).to_string(),
            )
            .unwrap();
        }
    }

    fn answer(models: Value) -> Answer {
        Answer::ok(json!({"data": models}).to_string())
    }

    fn one(id: &str) -> Answer {
        answer(json!([{"id": id}]))
    }

    fn ids(catalog: &Catalog) -> Vec<&str> {
        catalog.models.iter().map(|m| m.id.as_str()).collect()
    }

    fn openrouter() -> Answer {
        let model = |id: &str, reads: &[&str], writes: &str, parameters: &[&str]| {
            json!({
                "id": id,
                "architecture": {"input_modalities": reads, "output_modalities": [writes]},
                "supported_parameters": parameters,
            })
        };
        let mut lite = model(
            "google/gemini-3.1-flash-lite",
            &["text", "image"],
            "text",
            &["tools", "max_tokens"],
        );
        lite["name"] = "Gemini 3.1 Flash Lite".into();
        lite["context_length"] = 1_000_000.into();
        answer(json!([
            model("vision/no-tools", &["image", "text"], "text", &["max_tokens"]),
            lite,
            model("text/only", &["text"], "text", &["tools"]),
            model("image/maker", &["text", "image"], "image", &["tools"]),
            {"id": ""},
            "not a model",
        ]))
    }

    fn vercel() -> Answer {
        let luna = json!({
            "id": "openai/gpt-6-luna",
            "name": "GPT-6 Luna",
            "type": "language",
            "context_window": 400_000,
            "tags": ["vision", "tool-use", "reasoning"],
            "modalities": {"input": ["text", "image"], "output": ["text"]},
        });
        let grok = json!({
            "id": "xai/grok-vision", "type": "language", "tags": ["vision"], "supported_parameters": ["tools"],
        });
        let video = json!({"id": "alibaba/happywan", "type": "video", "tags": ["vision", "tool-use"]});
        let qwen = json!({"id": "alibaba/qwen-3-14b", "type": "language", "tags": ["tool-use"]});
        answer(json!([luna, grok, video, qwen]))
    }

    #[tokio::test]
    async fn lists_the_models_that_see_and_call_tools() {
        for (vendor, answer, all, both) in [
            (
                Vendor::OpenRouter,
                openrouter(),
                vec!["google/gemini-3.1-flash-lite", "text/only", "vision/no-tools"],
                vec!["google/gemini-3.1-flash-lite"],
            ),
            (
                Vendor::Vercel,
                vercel(),
                vec!["alibaba/qwen-3-14b", "openai/gpt-6-luna", "xai/grok-vision"],
                vec!["openai/gpt-6-luna", "xai/grok-vision"],
            ),
        ] {
            let setup = setup([answer]);
            let mut catalog = setup.load(vendor, false, T0).await.unwrap();
            assert_eq!(ids(&catalog), all);
            catalog.keep(true, true);
            assert_eq!(ids(&catalog), both);
        }
    }

    #[tokio::test]
    async fn the_app_reads_it_as_json() {
        let setup = setup([openrouter()]);
        let mut catalog = setup.load(Vendor::OpenRouter, false, T0).await.unwrap();
        catalog.keep(true, true);
        mark_tested(&mut catalog.models, &["google/gemini-3.1-flash-lite".into()]);
        let expected = json!({
            "vendor": "openrouter",
            "fetched_at": "2026-12-11 14:40 UTC",
            "source": "network",
            "models": [{
                "id": "google/gemini-3.1-flash-lite",
                "name": "Gemini 3.1 Flash Lite",
                "vision": true,
                "tools": true,
                "context": 1_000_000,
                "tested": true,
            }],
        });
        assert_eq!(serde_json::to_value(&catalog).unwrap(), expected);
    }

    #[tokio::test]
    async fn the_request_carries_no_key() {
        let setup = setup([openrouter(), vercel()]);
        for vendor in [Vendor::OpenRouter, Vendor::Vercel] {
            setup.load(vendor, false, T0).await.unwrap();
        }
        let requests = setup.server.requests();
        assert_eq!(
            requests.iter().map(|r| r.path.as_str()).collect::<Vec<_>>(),
            ["/api/v1/models", "/v1/models"]
        );
        assert!(!format!("{requests:?}").contains("not-real"));
    }

    #[tokio::test]
    async fn a_copy_serves_for_a_day_and_when_the_network_fails() {
        let away = || Answer::status(503, "{}");
        let setup = setup([one("first"), one("second"), away(), away()]);
        let load = |now| setup.load(Vendor::OpenRouter, false, now);
        assert_eq!(load(T0).await.unwrap().source, "network");
        let again = load(T0 + 3600.0).await.unwrap();
        assert_eq!((again.source.as_str(), ids(&again)), ("cache", vec!["first"]));
        let later = load(T0 + DAY).await.unwrap();
        assert_eq!((later.source.as_str(), ids(&later)), ("network", vec!["second"]));
        let stale = load(T0 + 3.0 * DAY).await.unwrap();
        assert!(
            stale.source.starts_with("stale cache (network failed: HTTP 503"),
            "{}",
            stale.source
        );
        assert_eq!((stale.fetched_at, ids(&stale)), (T0 + DAY, vec!["second"]));
        // A clock that was set back says nothing about its age.
        assert!(load(T0).await.unwrap().source.starts_with("stale cache"));
    }

    #[tokio::test]
    async fn a_refresh_asks_again_and_leaves_one_whole_file() {
        let setup = setup([one("first"), one("second")]);
        for id in ["first", "second"] {
            assert_eq!(ids(&setup.load(Vendor::OpenRouter, true, T0).await.unwrap()), [id]);
        }
        assert_eq!(read(&setup.copy()).unwrap().models[0].id, "second");
        assert_eq!(fs::read_dir(setup.copy().parent().unwrap()).unwrap().count(), 1);
    }

    #[tokio::test]
    async fn a_folder_that_cannot_be_written_costs_only_the_copy() {
        let setup = setup([one("available")]);
        fs::write(setup.folder.path().join("catalog"), "occupied").unwrap();
        let catalog = setup.load(Vendor::OpenRouter, false, T0).await.unwrap();
        assert_eq!(
            (catalog.source.as_str(), ids(&catalog)),
            ("network (cache write failed)", vec!["available"])
        );
        assert_eq!(fs::read(setup.folder.path().join("catalog")).unwrap(), b"occupied");
    }

    #[tokio::test]
    async fn a_damaged_copy_is_never_used() {
        let row = json!({"id": "saved", "name": "Saved", "vision": true, "tools": true, "context": 4096});
        let with = |key: &str, value: Value| {
            let mut row = row.clone();
            row[key] = value;
            json!([row])
        };
        for models in [
            json!({}),
            with("id", json!(["bad"])),
            with("id", json!("  ")),
            with("name", json!(null)),
            with("vision", json!("false")),
            with("tools", json!("false")),
            with("context", json!(true)),
            with("context", json!(-1)),
        ] {
            let repaired = setup([one("fresh")]);
            repaired.save(100.0, models.clone());
            for source in ["network", "cache"] {
                let catalog = repaired.load(Vendor::OpenRouter, false, 101.0).await.unwrap();
                assert_eq!(
                    (catalog.source.as_str(), ids(&catalog)),
                    (source, vec!["fresh"]),
                    "{models}"
                );
            }
            let offline = setup([Answer::status(503, "{}")]);
            offline.save(100.0, models);
            let error = offline.load(Vendor::OpenRouter, false, 101.0).await.unwrap_err();
            assert!(
                error.starts_with("could not fetch the openrouter catalog (HTTP 503"),
                "{error}"
            );
        }
        let empty = setup([]);
        empty.save(100.0, json!([]));
        assert_eq!(
            empty.load(Vendor::OpenRouter, false, 101.0).await.unwrap().source,
            "cache"
        );
    }

    #[tokio::test]
    async fn an_answer_without_a_list_is_an_error() {
        for answer in [Answer::ok("{}"), Answer::ok("<html>"), Answer::ok("[]")] {
            let error = setup([answer]).load(Vendor::OpenRouter, false, T0).await.unwrap_err();
            assert!(error.ends_with("and there is no cached copy"), "{error}");
        }
    }

    #[test]
    fn the_list_of_tested_models_can_be_read() {
        for vendor in [Vendor::OpenRouter, Vendor::Vercel] {
            tested(vendor);
            assert_eq!(vendor.as_str().parse(), Ok(vendor));
        }
        let error = "ollama".parse::<Vendor>().unwrap_err().to_string();
        assert_eq!(
            error,
            "no public catalog for \"ollama\"; pick one of: openrouter, vercel"
        );
    }

    #[test]
    fn dates_are_utc() {
        for (seconds, expected) in [
            (0.0, "1970-01-01 00:00 UTC"),
            (951_782_399.0, "2000-02-28 23:59 UTC"),
            (951_782_400.0, "2000-02-29 00:00 UTC"),
            (1_709_251_200.5, "2024-03-01 00:00 UTC"),
            (1_798_761_599.0, "2026-12-31 23:59 UTC"),
        ] {
            assert_eq!(date(seconds), expected);
        }
    }
}
