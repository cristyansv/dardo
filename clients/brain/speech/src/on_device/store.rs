//! Where the speech models on this computer live, which are ready to run, and
//! fetching or deleting one.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use freefall_http::Http;
use freefall_kernel::SpeechError;
use freefall_kernel::config::Env;
use freefall_kernel::job::off_thread;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

use super::catalog::{MODELS, ModelFile, SpeechModel, find};

const HUB: &str = "https://huggingface.co";
/// The hub answers with a redirect to the server that has the file.
const MAX_REDIRECTS: usize = 5;
const BLOCK: usize = 1 << 20;

/// The message is for the user.
#[derive(Debug)]
pub enum StoreError {
    Folder(io::Error),
    Download(SpeechError),
    /// The size or the hash is wrong.
    Unexpected(&'static str),
    Save(io::Error),
    Remove(io::Error),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Folder(e) => write!(f, "Cannot create the speech model folder: {}", Reason(e)),
            StoreError::Download(e) => {
                write!(
                    f,
                    "Download failed ({}). Check your connection and try again.",
                    e.reason()
                )
            }
            StoreError::Unexpected(name) => {
                write!(f, "The downloaded file {name} is not the expected one. Try again.")
            }
            StoreError::Save(e) => write!(f, "Cannot save the speech model: {}", Reason(e)),
            StoreError::Remove(e) => write!(f, "Cannot remove the speech model: {}", Reason(e)),
        }
    }
}

impl std::error::Error for StoreError {}

/// An error of the system without its number.
struct Reason<'a>(&'a io::Error);

impl fmt::Display for Reason<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = self.0.to_string();
        f.write_str(text.split(" (os error").next().unwrap_or(&text))
    }
}

#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
    hub: String,
    /// The models folder of another app that uses the same files (Handy).
    other: Option<PathBuf>,
}

impl Store {
    pub fn new(env: &Env) -> Store {
        let home = env.home();
        let on_a_mac = cfg!(target_os = "macos");
        let root = match env.get("FREEFALL_MODELS_DIR") {
            Some(named) => match named.strip_prefix("~/") {
                Some(rest) => home.join(rest),
                None => named.into(),
            },
            None if on_a_mac => home.join("Library/Application Support/Freefall/models"),
            None => home.join(".freefall/models"),
        };
        let other = on_a_mac.then(|| home.join("Library/Application Support/com.pais.handy/models"));
        Store {
            root,
            hub: HUB.into(),
            other,
        }
    }

    pub(crate) fn folder(&self, model: &SpeechModel) -> PathBuf {
        self.root.join(model.folder)
    }

    /// Whether the model is ready. Sizes only: the hashes were checked before
    /// the files got their names.
    pub fn has(&self, model: &SpeechModel) -> bool {
        let folder = self.folder(model);
        model.files.iter().all(|f| has_size(&folder.join(f.name), f.bytes))
    }

    /// A model that can run now: the first of `wanted` that is one, else the
    /// best one there is. Never `except`, the one that just failed.
    pub fn ready(&self, wanted: &[&str], except: &str) -> Option<&'static SpeechModel> {
        let wanted = wanted.iter().filter_map(|spec| find(spec).ok());
        wanted.chain(MODELS).find(|m| m.spec != except && self.has(m))
    }

    /// Fetch the model. Its folder appears only when every file in it has the
    /// expected hash, so a stopped download never looks installed; dropping
    /// the future deletes what it had. `progress` goes from 0 to 1.
    pub async fn install(
        &self,
        model: &'static SpeechModel,
        http: &Http,
        mut progress: impl FnMut(f64),
    ) -> Result<(), StoreError> {
        fs::create_dir_all(&self.root).map_err(StoreError::Folder)?;
        let parts = tempfile::Builder::new()
            .prefix(&parts_prefix(model))
            .tempdir_in(&self.root)
            .map_err(StoreError::Folder)?;
        let mut done = 0;
        for file in model.files {
            let part = parts.path().join(file.name);
            fs::create_dir_all(part.parent().unwrap_or(parts.path())).map_err(StoreError::Save)?;
            if !self.copy(model, file, &part).await? {
                self.download(model, file, &part, http, |got| progress(share(done + got, model)))
                    .await?;
            }
            done += file.bytes;
            progress(share(done, model));
        }
        self.put(model, parts)
    }

    /// True when a file already on this computer was the expected one.
    async fn copy(&self, model: &SpeechModel, file: &'static ModelFile, part: &Path) -> Result<bool, StoreError> {
        let folders = self.other.iter().map(|other| other.join(model.folder));
        for folder in std::iter::once(self.folder(model)).chain(folders) {
            let (from, to) = (folder.join(file.name), part.to_owned());
            // On APFS the copy shares the disk space of the original.
            let copied = has_size(&from, file.bytes) && off_thread(move || fs::copy(from, to)).await.is_ok();
            if copied && verify(part, file).await? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    async fn download(
        &self,
        model: &SpeechModel,
        file: &'static ModelFile,
        part: &Path,
        http: &Http,
        mut progress: impl FnMut(u64),
    ) -> Result<(), StoreError> {
        let failed = |e: SpeechError| StoreError::Download(e);
        let ask = async |url: &str| http.send(http.get(url)).await.map_err(|e| failed(e.into()));
        let mut answer = ask(&format!(
            "{}/{}/resolve/{}/{}",
            self.hub, model.repo, model.revision, file.name
        ))
        .await?;
        for _ in 0..MAX_REDIRECTS {
            // Nothing secret is sent and the hash is checked, so any server may have the file.
            let next = answer
                .headers()
                .get("location")
                .and_then(|to| answer.url().join(to.to_str().ok()?).ok());
            let Some(next) = next.filter(|_| answer.status().is_redirection()) else {
                break;
            };
            answer = ask(next.as_str()).await?;
        }
        if !answer.status().is_success() {
            return Err(failed(SpeechError::Status(answer.status().as_u16())));
        }
        let mut out = File::create(part).map_err(StoreError::Save)?;
        let mut got = 0;
        while let Some(piece) = answer.chunk().await.map_err(|e| {
            failed(if e.is_timeout() {
                SpeechError::TimedOut
            } else {
                SpeechError::Network
            })
        })? {
            got += piece.len() as u64;
            if got > file.bytes {
                return Err(StoreError::Unexpected(file.name));
            }
            out.write_all(&piece).map_err(StoreError::Save)?;
            progress(got);
        }
        if verify(part, file).await? {
            Ok(())
        } else {
            Err(StoreError::Unexpected(file.name))
        }
    }

    /// Give the finished folder its name, in place of what was there.
    fn put(&self, model: &SpeechModel, parts: TempDir) -> Result<(), StoreError> {
        let folder = self.folder(model);
        delete(&folder).map_err(StoreError::Save)?;
        match fs::rename(parts.path(), &folder) {
            // Another install of it finished between the two lines above.
            Err(_) if self.has(model) => Ok(()),
            done => done.map_err(StoreError::Save),
        }
    }

    /// Delete the model, and what a killed download of it left behind. A
    /// model that is not there is a success.
    pub fn remove(&self, model: &SpeechModel) -> Result<(), StoreError> {
        delete(&self.folder(model)).map_err(StoreError::Remove)?;
        for entry in fs::read_dir(&self.root).into_iter().flatten().flatten() {
            if entry.file_name().to_string_lossy().starts_with(&parts_prefix(model)) {
                delete(&entry.path()).map_err(StoreError::Remove)?;
            }
        }
        Ok(())
    }
}

/// The start of the name of the folder a download is written to.
fn parts_prefix(model: &SpeechModel) -> String {
    format!(".{}.part-", model.folder)
}

fn share(done: u64, model: &SpeechModel) -> f64 {
    done as f64 / model.bytes() as f64
}

fn has_size(path: &Path, bytes: u64) -> bool {
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == bytes)
}

fn delete(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

/// Whether what is on the disk is the expected file.
async fn verify(path: &Path, file: &'static ModelFile) -> Result<bool, StoreError> {
    let path = path.to_owned();
    Ok(off_thread(move || sha256(&path)).await.map_err(StoreError::Save)? == file.sha256)
}

fn sha256(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut digest = Sha256::new();
    let mut block = vec![0; BLOCK];
    loop {
        match file.read(&mut block)? {
            0 => return Ok(digest.finalize().iter().map(|b| format!("{b:02x}")).collect()),
            n => digest.update(&block[..n]),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use freefall_http::testing::{Answer, StubServer};

    use super::super::catalog::Family;
    use super::*;

    const GRAPH: [u8; 5000] = [b'a'; 5000];
    const WORDS: [u8; 10] = [b'b'; 10];
    static TINY: SpeechModel = SpeechModel {
        spec: "tiny:v1",
        languages: &[],
        family: Family::Cohere,
        folder: "tiny",
        repo: "org/tiny",
        revision: "abc123",
        files: &[
            ModelFile {
                name: "onnx/a.onnx",
                bytes: 5000,
                sha256: "c526c6222044dab5674de9c4ac7f4566ebb5e4d8bf9d8ea34c9cc8a7cc3c869c",
            },
            ModelFile {
                name: "vocab.txt",
                bytes: 10,
                sha256: "6d2fe32dc4249ef7e7359c6d874fffbbf335e832e49a2681236e1b686af78794",
            },
        ],
    };

    struct Setup {
        dir: TempDir,
        store: Store,
        server: StubServer,
    }

    fn setup(answers: impl IntoIterator<Item = Answer>) -> Setup {
        let dir = TempDir::new().unwrap();
        let server = StubServer::start(answers);
        let store = Store {
            root: dir.path().join("models"),
            hub: server.url(""),
            other: None,
        };
        Setup { dir, store, server }
    }

    fn both() -> [Answer; 2] {
        [Answer::ok(GRAPH), Answer::ok(WORDS)]
    }

    impl Setup {
        async fn install(&self) -> Result<(), String> {
            self.store
                .install(&TINY, &Http::new(), |_| ())
                .await
                .map_err(|e| e.to_string())
        }

        fn asked(&self) -> Vec<String> {
            self.server.requests().into_iter().map(|r| r.path).collect()
        }

        fn left(&self) -> Vec<String> {
            let entries = fs::read_dir(&self.store.root).into_iter().flatten().flatten();
            entries.map(|e| e.file_name().into_string().unwrap()).collect()
        }
    }

    #[tokio::test]
    async fn installs_a_pinned_revision_and_says_how_far_it_is() {
        let t = setup(both());
        let steps = RefCell::new(vec![]);
        assert!(!t.store.has(&TINY));
        t.store
            .install(&TINY, &Http::new(), |p| steps.borrow_mut().push(p))
            .await
            .unwrap();
        assert!(t.store.has(&TINY));
        assert_eq!(fs::read(t.store.root.join("tiny/onnx/a.onnx")).unwrap(), GRAPH);
        assert_eq!(
            t.asked(),
            [
                "/org/tiny/resolve/abc123/onnx/a.onnx",
                "/org/tiny/resolve/abc123/vocab.txt"
            ]
        );
        assert!(steps.borrow().is_sorted() && steps.borrow().last() == Some(&1.0));
        t.store.remove(&TINY).unwrap();
        assert!(!t.store.has(&TINY) && t.left().is_empty());
    }

    #[tokio::test]
    async fn follows_the_hub_to_the_server_with_the_file() {
        let t = setup(
            [Answer::status(307, "").header("location", "/elsewhere?key=1")]
                .into_iter()
                .chain(both()),
        );
        t.install().await.unwrap();
        assert_eq!(t.asked()[1], "/elsewhere?key=1");
        let away = Answer::status(302, "").header("location", "/again");
        let t = setup(vec![away; 9]);
        assert_eq!(
            t.install().await.unwrap_err(),
            "Download failed (HTTP 302). Check your connection and try again."
        );
    }

    #[tokio::test]
    async fn overlapping_installs_keep_each_download_intact() {
        let t = setup(both());
        let other = StubServer::start(both());
        let same_folder = Store {
            hub: other.url(""),
            ..t.store.clone()
        };
        let http = Http::new();
        let (first, second) = tokio::join!(
            t.store.install(&TINY, &http, |_| ()),
            same_folder.install(&TINY, &http, |_| ())
        );
        first.and(second).unwrap();
        assert!(t.store.has(&TINY));
        assert_eq!(t.left(), ["tiny"]);
    }

    #[tokio::test]
    async fn a_wrong_or_failed_download_never_looks_installed() {
        for (answers, why) in [
            (vec![Answer::ok([b'x'; 5000])], "onnx/a.onnx is not the expected one"),
            (vec![Answer::ok([b'a'; 6000])], "onnx/a.onnx is not the expected one"),
            (
                vec![Answer::ok(GRAPH), Answer::status(404, "")],
                "Download failed (HTTP 404).",
            ),
            (vec![], "Download failed (no server answered)."),
        ] {
            let t = setup(answers);
            let e = t.install().await.unwrap_err();
            assert!(e.contains(why), "{e}");
            assert!(!t.store.has(&TINY) && t.left().is_empty());
        }
    }

    #[tokio::test]
    async fn a_dropped_install_leaves_nothing() {
        let t = setup([
            Answer::ok(GRAPH),
            Answer::ok(WORDS).after(std::time::Duration::from_secs(60)),
        ]);
        let half_way = async {
            while t.asked().len() < 2 {
                tokio::task::yield_now().await;
            }
            assert_eq!(t.left().len(), 1);
        };
        tokio::select! {
            done = t.install() => panic!("{done:?}"),
            () = half_way => assert!(t.left().is_empty()),
        }
    }

    #[tokio::test]
    async fn reuses_files_that_are_already_here() {
        let mut t = setup([Answer::ok(WORDS)]);
        let other = t.dir.path().join("handy");
        fs::create_dir_all(other.join("tiny/onnx")).unwrap();
        fs::write(other.join("tiny/onnx/a.onnx"), GRAPH).unwrap();
        fs::write(other.join("tiny/vocab.txt"), [b'z'; 10]).unwrap(); // the right size, not the right words
        t.store.other = Some(other);
        t.install().await.unwrap();
        assert_eq!(t.asked(), ["/org/tiny/resolve/abc123/vocab.txt"]);
        // Again: nothing to fetch.
        t.install().await.unwrap();
        assert_eq!(t.asked().len(), 1);
    }

    #[tokio::test]
    async fn says_why_the_disk_refused() {
        let t = setup(both());
        fs::write(&t.store.root, "occupied").unwrap();
        let e = t.install().await.unwrap_err();
        assert!(
            e.starts_with("Cannot create the speech model folder: ") && !e.contains("os error"),
            "{e}"
        );
        assert_eq!(fs::read(&t.store.root).unwrap(), b"occupied");

        let t = setup(both());
        fs::create_dir_all(&t.store.root).unwrap();
        fs::write(t.store.root.join("tiny"), "a file where the folder goes").unwrap();
        assert!(
            t.install()
                .await
                .unwrap_err()
                .starts_with("Cannot save the speech model: ")
        );
    }

    #[test]
    fn removing_what_is_not_there_is_a_success() {
        setup([]).store.remove(&TINY).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_model_that_stays_is_not_called_removed() {
        use std::os::unix::fs::PermissionsExt;

        let t = setup([]);
        let folder = t.store.root.join("tiny");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("vocab.txt"), WORDS).unwrap();
        let allow = |mode| fs::set_permissions(&folder, fs::Permissions::from_mode(mode)).unwrap();
        allow(0o500);
        let e = t.store.remove(&TINY).unwrap_err().to_string();
        allow(0o700);
        assert!(e.starts_with("Cannot remove the speech model: "), "{e}");
        assert!(folder.join("vocab.txt").is_file());
    }

    #[test]
    fn removing_also_clears_what_a_killed_download_left() {
        let t = setup([]);
        fs::create_dir_all(t.store.root.join(".tiny.part-x1")).unwrap();
        fs::create_dir_all(t.store.root.join("other")).unwrap();
        t.store.remove(&TINY).unwrap();
        assert_eq!(t.left(), ["other"]);
    }

    #[test]
    fn picks_a_model_that_is_ready() {
        let t = setup([]);
        let [cohere, .., v3] = MODELS else { panic!() };
        let put = |model: &SpeechModel| {
            for file in model.files {
                let path = t.store.folder(model).join(file.name);
                fs::create_dir_all(path.parent().unwrap()).unwrap();
                File::create(path).unwrap().set_len(file.bytes).unwrap();
            }
        };
        let ready = |wanted: &[&str], except| t.store.ready(wanted, except).map(|m| m.spec);
        assert_eq!(ready(&[cohere.spec], ""), None);
        put(v3);
        assert_eq!(ready(&[cohere.spec], ""), Some(v3.spec));
        assert_eq!(ready(&[], v3.spec), None);
        put(cohere);
        assert_eq!(ready(&["", "openai:x"], ""), Some(cohere.spec));
        assert_eq!(ready(&[v3.spec], ""), Some(v3.spec));
        assert_eq!(ready(&[v3.spec], v3.spec), Some(cohere.spec));
    }

    #[test]
    fn the_folder_is_the_one_the_settings_name() {
        let store = |vars: &[(&str, &str)]| {
            Store::new(&vars.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()).root
        };
        assert_eq!(store(&[("HOME", "/h"), ("FREEFALL_MODELS_DIR", "/m")]), Path::new("/m"));
        assert_eq!(
            store(&[("HOME", "/h"), ("FREEFALL_MODELS_DIR", "~/m")]),
            Path::new("/h/m")
        );
        let usual = if cfg!(target_os = "macos") {
            "/h/Library/Application Support/Freefall/models"
        } else {
            "/h/.freefall/models"
        };
        assert_eq!(store(&[("HOME", "/h")]), Path::new(usual));
    }
}
