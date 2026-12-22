//! Where the speech models on this computer live, which are ready to run, and
//! fetching or deleting one.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use freefall_http::Http;
use freefall_kernel::SpeechError;
use freefall_kernel::config::Env;
use freefall_kernel::job::off_thread;
use freefall_kernel::private::reason;
use sha2::{Digest, Sha256};

use super::catalog::{MODELS, ModelFile, SpeechModel, find};

const HUB: &str = "https://huggingface.co";
/// The hub answers with a redirect to the server that has the file.
const MAX_REDIRECTS: usize = 5;
const BLOCK: usize = 1 << 20;
/// HTTP: what follows is only the part that was asked for.
const PARTIAL: u16 = 206;
/// Of the disk, for everybody else: a full one stops other programs, too.
const SPARE: u64 = 500_000_000;
/// In a folder that somebody downloads to. The system lets go of it when their
/// program ends, however it does.
const LOCK: &str = "lock";

/// The message is for the user.
#[derive(Debug)]
pub enum StoreError {
    Folder(io::Error),
    /// It needs so many bytes, and there are not as many to spare.
    Full(u64),
    Download(SpeechError),
    /// The size or the hash is wrong.
    Unexpected(&'static str),
    Save(io::Error),
    Remove(io::Error),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StoreError::Folder(e) => write!(f, "Cannot create the speech model folder: {}", reason(e)),
            StoreError::Full(bytes) => write!(f, "The disk is full: the speech model needs {} MB.", bytes / 1_000_000),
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
            StoreError::Save(e) => write!(f, "Cannot save the speech model: {}", reason(e)),
            StoreError::Remove(e) => write!(f, "Cannot remove the speech model: {}", reason(e)),
        }
    }
}

impl std::error::Error for StoreError {}

impl StoreError {
    /// For the end of a sentence: what went wrong, and nothing to do about it.
    pub fn reason(&self) -> String {
        match self {
            StoreError::Folder(e) | StoreError::Save(e) | StoreError::Remove(e) => reason(e),
            StoreError::Full(bytes) => format!("the disk is full, and it needs {} MB", bytes / 1_000_000),
            StoreError::Download(e) => e.reason(),
            StoreError::Unexpected(_) => "what came was not the model".into(),
        }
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
    /// expected hash, so a stopped download never looks installed. What it had
    /// is the beginning of the next one. `progress`: how much of it is here,
    /// from 0 to 1, each time that more has come.
    pub async fn install(
        &self,
        model: &'static SpeechModel,
        http: &Http,
        progress: impl FnMut(f64),
    ) -> Result<(), StoreError> {
        let (parts, _lock) = self.parts(model).map_err(StoreError::Folder)?;
        if let Err(why) = self.fill(&parts, model, http, progress).await {
            if matches!(why, StoreError::Full(_) | StoreError::Save(_)) {
                // Somebody else needs that room.
                let _ = delete(&parts);
            }
            return Err(why);
        }
        self.put(model, &parts)
    }

    async fn fill(
        &self,
        parts: &Path,
        model: &'static SpeechModel,
        http: &Http,
        mut progress: impl FnMut(f64),
    ) -> Result<(), StoreError> {
        let had = model
            .files
            .iter()
            .map(|file| size(&parts.join(file.name)).min(file.bytes));
        let missing = model.bytes() - had.sum::<u64>();
        if room(parts).is_some_and(|room| room < missing + SPARE) {
            return Err(StoreError::Full(model.bytes()));
        }
        let mut done = 0;
        for file in model.files {
            let part = parts.join(file.name);
            fs::create_dir_all(part.parent().unwrap_or(parts)).map_err(StoreError::Save)?;
            let is_here = has_size(&part, file.bytes) && verify(&part, file).await?;
            if !is_here && self.copy(model, file, &part).await? {
                progress(share(done + file.bytes, model));
            } else if !is_here {
                self.download(model, file, &part, http, |got| progress(share(done + got, model)))
                    .await?;
            }
            done += file.bytes;
        }
        Ok(())
    }

    /// A folder to download to, and nobody else does while the lock lives: what
    /// is left of a download that did not come to its end, else a new one.
    fn parts(&self, model: &SpeechModel) -> io::Result<(PathBuf, File)> {
        let own = |folder: PathBuf| {
            let lock = File::create(folder.join(LOCK))?;
            lock.try_lock()?;
            Ok((folder, lock))
        };
        if let Some(left) = self.left(model).find_map(|folder| own(folder).ok()) {
            return Ok(left);
        }
        fs::create_dir_all(&self.root)?;
        let new = tempfile::Builder::new()
            .prefix(&parts_prefix(model))
            .tempdir_in(&self.root)?;
        own(new.keep())
    }

    /// Where downloads of it began.
    fn left(&self, model: &SpeechModel) -> impl Iterator<Item = PathBuf> {
        let prefix = parts_prefix(model);
        let entries = fs::read_dir(&self.root).into_iter().flatten().flatten();
        let parts = entries.filter(move |entry| entry.file_name().to_string_lossy().starts_with(&prefix));
        parts.map(|entry| entry.path())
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
        let had = size(part);
        // As large as that and not the right one: it is no beginning of it.
        let had = if had < file.bytes { had } else { 0 };
        let ask = async |url: &str| {
            let mut request = http.get(url);
            if had > 0 {
                request = request.header("range", format!("bytes={had}-"));
            }
            http.send(request).await.map_err(|e| failed(e.into()))
        };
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
        // Not every server knows how to go on.
        let mut got = if answer.status().as_u16() == PARTIAL { had } else { 0 };
        let mut out = open_at(part, got).map_err(StoreError::Save)?;
        while let Some(piece) = answer.chunk().await.map_err(|e| {
            failed(if e.is_timeout() {
                SpeechError::TimedOut
            } else {
                SpeechError::Network
            })
        })? {
            got += piece.len() as u64;
            if got > file.bytes {
                break;
            }
            out.write_all(&piece).map_err(StoreError::Save)?;
            progress(got);
        }
        if got == file.bytes && verify(part, file).await? {
            return Ok(());
        }
        // The page of a hotel's network, for one. Nothing can go on from it.
        let _ = fs::remove_file(part);
        Err(StoreError::Unexpected(file.name))
    }

    /// Give the finished folder its name, in place of what was there.
    fn put(&self, model: &SpeechModel, parts: &Path) -> Result<(), StoreError> {
        let folder = self.folder(model);
        let done = delete(&folder)
            .and_then(|()| fs::remove_file(parts.join(LOCK)))
            .and_then(|()| fs::rename(parts, &folder));
        match done {
            // Another install of it finished between two of these.
            Err(_) if self.has(model) => delete(parts).map_err(StoreError::Save),
            done => done.map_err(StoreError::Save),
        }
    }

    /// Delete the model, and what a download of it left before its end. A
    /// model that is not there is a success.
    pub fn remove(&self, model: &SpeechModel) -> Result<(), StoreError> {
        let mut folders = [self.folder(model)].into_iter().chain(self.left(model));
        folders.try_for_each(|folder| delete(&folder).map_err(StoreError::Remove))
    }
}

/// The start of the name of the folder a download is written to.
fn parts_prefix(model: &SpeechModel) -> String {
    format!(".{}.part-", model.folder)
}

fn share(done: u64, model: &SpeechModel) -> f64 {
    done as f64 / model.bytes() as f64
}

/// Of what is there of it.
fn size(path: &Path) -> u64 {
    fs::metadata(path).map_or(0, |file| file.len())
}

/// On its disk, in bytes. `None`: nobody knows.
#[cfg(unix)]
fn room(folder: &Path) -> Option<u64> {
    let disk = rustix::fs::statvfs(folder).ok()?;
    Some(disk.f_bavail.saturating_mul(disk.f_frsize))
}

#[cfg(not(unix))]
fn room(_: &Path) -> Option<u64> {
    None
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

/// To write behind the first `kept` bytes, and what came after them is gone.
fn open_at(path: &Path, kept: u64) -> io::Result<File> {
    let mut file = File::options().create(true).write(true).truncate(false).open(path)?;
    file.set_len(kept)?;
    file.seek(SeekFrom::Start(kept))?;
    Ok(file)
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
    use tempfile::TempDir;

    use super::super::catalog::Family;
    use super::*;

    const GRAPH: [u8; 5000] = [b'a'; 5000];
    const WORDS: [u8; 10] = [b'b'; 10];
    static TINY: SpeechModel = SpeechModel {
        spec: "tiny:v1",
        title: "a model",
        about: "for a test",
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

        /// From where on it asked for each, when not from the start.
        fn ranges(&self) -> Vec<Option<String>> {
            let requests = self.server.requests();
            requests.iter().map(|r| r.header("range").map(str::to_owned)).collect()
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
            assert!(!t.store.has(&TINY) && !t.left().contains(&"tiny".into()));
        }
    }

    #[tokio::test]
    async fn a_stopped_install_goes_on_the_next_time() {
        let t = setup([
            Answer::ok(GRAPH),
            Answer::ok(WORDS).after(std::time::Duration::from_secs(60)),
            Answer::ok(WORDS),
        ]);
        let half_way = async {
            while t.asked().len() < 2 {
                tokio::task::yield_now().await;
            }
        };
        tokio::select! {
            done = t.install() => panic!("{done:?}"),
            () = half_way => assert!(!t.store.has(&TINY)),
        }
        let (shares, http) = (RefCell::new(vec![]), Http::new());
        let install = t.store.install(&TINY, &http, |share| shares.borrow_mut().push(share));
        install.await.unwrap();
        assert_eq!(*shares.borrow(), [1.0], "of what has come since");
        assert!(t.store.has(&TINY) && t.asked()[2].ends_with("vocab.txt"));
        assert_eq!(t.left(), ["tiny"]);
        let entries = fs::read_dir(t.store.root.join("tiny")).unwrap();
        assert_eq!(entries.count(), 2, "nothing but the files of the model");
    }

    #[tokio::test]
    async fn a_file_that_broke_off_goes_on_where_it_was() {
        let rest = || Answer::status(206, &GRAPH[2000..]);
        for (answers, asked) in [
            (vec![rest(), Answer::ok(WORDS)], 2),
            // It does not know how to go on.
            (vec![Answer::ok(GRAPH), Answer::ok(WORDS)], 2),
            (
                vec![
                    Answer::status(307, "").header("location", "/elsewhere"),
                    rest(),
                    Answer::ok(WORDS),
                ],
                3,
            ),
        ] {
            let t = setup(answers);
            let begun = t.store.root.join(".tiny.part-x1/onnx");
            fs::create_dir_all(&begun).unwrap();
            fs::write(begun.join("a.onnx"), &GRAPH[..2000]).unwrap();
            let shares = RefCell::new(vec![]);
            let http = Http::new();
            let install = t.store.install(&TINY, &http, |share| shares.borrow_mut().push(share));
            install.await.unwrap();
            assert_eq!(fs::read(t.store.root.join("tiny/onnx/a.onnx")).unwrap(), GRAPH);
            let mut ranges = vec![Some("bytes=2000-".to_owned()); asked - 1];
            ranges.push(None);
            assert_eq!((t.ranges(), t.left()), (ranges, vec!["tiny".into()]));
            assert!(shares.borrow().is_sorted() && shares.borrow().last() == Some(&1.0));
        }
    }

    #[tokio::test]
    async fn nothing_goes_on_from_what_was_wrong() {
        let page = "<html>Welcome to our hotel</html>";
        let t = setup([Answer::ok(page), Answer::ok(GRAPH), Answer::ok(WORDS)]);
        t.install().await.unwrap_err();
        t.install().await.unwrap();
        assert_eq!(t.ranges(), [None, None, None]);
        // Another program wrote into it while it was there.
        let t = setup([Answer::ok(GRAPH), Answer::ok(WORDS)]);
        let begun = t.store.root.join(".tiny.part-x1/onnx");
        fs::create_dir_all(&begun).unwrap();
        fs::write(begun.join("a.onnx"), [b'x'; 5000]).unwrap();
        t.install().await.unwrap();
        assert_eq!(t.ranges(), [None, None]);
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
    fn a_reason_ends_a_sentence() {
        let refused = io::Error::from(io::ErrorKind::PermissionDenied);
        for (error, reason) in [
            (StoreError::Full(481_000_000), "the disk is full, and it needs 481 MB"),
            (StoreError::Download(SpeechError::Status(503)), "HTTP 503"),
            (StoreError::Unexpected("a.onnx"), "what came was not the model"),
            (StoreError::Save(refused), "permission denied"),
        ] {
            assert_eq!(error.reason(), reason);
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_full_disk_gets_its_room_back() {
        static HUGE: SpeechModel = SpeechModel {
            files: &[ModelFile {
                bytes: 1 << 60,
                ..TINY.files[0]
            }],
            ..TINY
        };
        let begun = |t: &Setup| {
            let begun = t.store.root.join(".tiny.part-x1");
            fs::create_dir_all(&begun).unwrap();
            begun
        };
        let t = setup([]);
        fs::write(begun(&t).join("vocab.txt"), WORDS).unwrap();
        let e = t.store.install(&HUGE, &Http::new(), |_| ()).await.unwrap_err();
        assert_eq!(
            e.to_string(),
            "The disk is full: the speech model needs 1152921504606 MB."
        );
        assert!(t.asked().is_empty() && t.left().is_empty(), "nothing begins");

        // It was full before the end.
        let t = setup(both());
        fs::write(begun(&t).join("onnx"), "a file where a folder goes").unwrap();
        let e = t.install().await.unwrap_err();
        assert!(
            e.starts_with("Cannot save the speech model: ") && t.left().is_empty(),
            "{e}"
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
    fn removing_also_clears_what_a_stopped_download_left() {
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
