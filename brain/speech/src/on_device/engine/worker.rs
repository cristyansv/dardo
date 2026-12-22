//! The thread that runs the speech models: one model in memory, one recording
//! at a time. The brain's own thread never waits for it.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, LazyLock};
use std::thread;
use std::time::{Duration, Instant};

use freefall_kernel::SpeechError;
use freefall_kernel::speech::Samples;
use ort::session::RunOptions;
use tokio::sync::oneshot;

use super::mel::RATE;
use super::{Engine, Hints, Loaded, SpeechModel, Store, runtime};
use crate::audio::resampled;

/// Less than a tenth of a second holds no word.
const SHORTEST: usize = RATE as usize / 10;
/// So long after its last run all of a model is still in the memory. A Mac that
/// was short of it took back 500 of its 640 MB within 15 seconds (measured).
const STAYS: Duration = Duration::from_secs(5);

/// One for the whole process: two models at once would only take each other's
/// memory and cores.
pub(super) static WORKER: LazyLock<Worker> = LazyLock::new(|| Worker::start(super::load, STAYS));

pub(super) struct Worker(Sender<Request>);

pub(super) struct Recording {
    pub samples: Samples,
    pub rate: u32,
    pub hints: Hints,
}

struct Request {
    model: &'static SpeechModel,
    store: Store,
    recording: Recording,
    /// Nobody wants its words, only that the model is there.
    warms: bool,
    run: Arc<RunOptions>,
    answer: oneshot::Sender<Result<String, SpeechError>>,
}

/// Ends the run when its caller stops waiting for it.
struct EndOnDrop(Arc<RunOptions>);

impl Drop for EndOnDrop {
    fn drop(&mut self) {
        let _ = self.0.terminate();
    }
}

impl Worker {
    fn start(load: impl Fn(&SpeechModel, &Path) -> Loaded + Send + 'static, stays: Duration) -> Worker {
        let (worker, requests) = mpsc::channel();
        let serve = move || serve(&requests, load, stays);
        thread::Builder::new()
            .name("speech-model".into())
            .spawn(serve)
            .expect("the system has a thread left");
        Worker(worker)
    }

    /// Dropping the future gives the work up: a run that waits for its turn
    /// never starts, and one under way ends at its next step.
    pub async fn transcribe(
        &self,
        model: &'static SpeechModel,
        store: &Store,
        recording: Recording,
    ) -> Result<String, SpeechError> {
        self.ask(model, store, recording, false).await
    }

    /// Runs the model over `recording`, unless all of it is in the memory.
    pub async fn warm(
        &self,
        model: &'static SpeechModel,
        store: &Store,
        recording: Recording,
    ) -> Result<(), SpeechError> {
        self.ask(model, store, recording, true).await.map(drop)
    }

    async fn ask(
        &self,
        model: &'static SpeechModel,
        store: &Store,
        recording: Recording,
        warms: bool,
    ) -> Result<String, SpeechError> {
        let failed = || SpeechError::Local(format!("The speech model {} stopped working. Try again.", model.spec));
        let run = Arc::new(RunOptions::new().map_err(|_| failed())?);
        let _end = EndOnDrop(run.clone());
        let (answer, answered) = oneshot::channel();
        self.0
            .send(Request {
                model,
                store: store.clone(),
                recording,
                warms,
                run,
                answer,
            })
            .map_err(|_| failed())?;
        answered.await.map_err(|_| failed())?
    }
}

struct Ready {
    spec: &'static str,
    engine: Box<dyn Engine>,
    used: Instant,
}

fn serve(requests: &Receiver<Request>, load: impl Fn(&SpeechModel, &Path) -> Loaded, stays: Duration) {
    runtime::hurry();
    let mut ready = None;
    while let Ok(request) = requests.recv() {
        if request.answer.is_closed() {
            continue;
        }
        let is_there = |ready: &Ready| ready.spec == request.model.spec && ready.used.elapsed() < stays;
        if request.warms && ready.as_ref().is_some_and(is_there) {
            let _ = request.answer.send(Ok(String::new()));
            continue;
        }
        // A panic costs one answer and the loaded model, not the thread.
        match catch_unwind(AssertUnwindSafe(|| request.run(&mut ready, &load))) {
            Ok(text) => drop(request.answer.send(text)),
            Err(_) => ready = None,
        }
    }
}

impl Request {
    fn run(
        &self,
        ready: &mut Option<Ready>,
        load: impl Fn(&SpeechModel, &Path) -> Loaded,
    ) -> Result<String, SpeechError> {
        let spec = self.model.spec;
        // Another model leaves the memory before this one comes in.
        let engine = match ready.take().filter(|ready| ready.spec == spec) {
            Some(ready) => ready.engine,
            None => self.open(load)?,
        };
        let used = Instant::now();
        let Ready { engine, .. } = ready.insert(Ready { spec, engine, used });
        let wave: Vec<f32> = resampled(&self.recording.samples, self.recording.rate, RATE)
            .map(|x| (x / 32_768.0) as f32)
            .collect();
        if wave.len() < SHORTEST {
            return Ok(String::new());
        }
        engine
            .transcribe(&wave, &self.recording.hints, &self.run)
            .map_err(|e| SpeechError::Local(format!("The speech model {spec} failed: {e}")))
    }

    fn open(&self, load: impl Fn(&SpeechModel, &Path) -> Loaded) -> Result<Box<dyn Engine>, SpeechError> {
        let spec = self.model.spec;
        if !self.store.has(self.model) {
            return Err(SpeechError::Local(format!(
                "The speech model {spec} is not here yet. The app fetches it by itself; in a terminal, run: freefall \
                 speech-model install {spec}"
            )));
        }
        load(self.model, &self.store.folder(self.model)).map_err(|e| {
            SpeechError::Local(format!(
                "The speech model {spec} does not open ({e}). Download it again."
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::panic::resume_unwind;
    use std::sync::Mutex;

    use freefall_kernel::config::Env;
    use futures_util::FutureExt;
    use ort::value::Tensor;

    use super::*;
    use crate::on_device::catalog::{Family, ModelFile};

    const fn model(spec: &'static str, files: &'static [ModelFile]) -> SpeechModel {
        SpeechModel {
            spec,
            title: "a model",
            about: "for a test",
            languages: &[],
            family: Family::Cohere,
            folder: "",
            repo: "",
            revision: "",
            files,
        }
    }
    static A: SpeechModel = model("a:1", &[]);
    static B: SpeechModel = model("b:1", &[]);
    static BROKEN: SpeechModel = model("broken:1", &[]);
    static MISSING: SpeechModel = model(
        "missing:1",
        &[ModelFile {
            name: "no file",
            bytes: 1,
            sha256: "",
        }],
    );

    /// ONNX for y = x.
    const SMALLEST_GRAPH: &[u8] =
        b"\x08\x08B\x02\x10\r:7\n\x10\n\x01x\x12\x01y\"\x08Identity\x12\x01gZ\x0f\n\x01x\x12\n\
        \n\x08\x08\x01\x12\x04\n\x02\x08\x01b\x0f\n\x01y\x12\n\n\x08\x08\x01\x12\x04\n\x02\x08\x01";

    /// An engine that says what happens to it. The languages are its script.
    struct Fake {
        spec: &'static str,
        events: Sender<String>,
        go: Arc<Mutex<Receiver<()>>>,
    }

    impl Fake {
        fn say(&self, what: &str) {
            let _ = self.events.send(format!("{} {what}", self.spec));
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            self.say("leaves");
        }
    }

    impl Engine for Fake {
        fn transcribe(&mut self, wave: &[f32], script: &Hints, run: &RunOptions) -> ort::Result<String> {
            self.say("hears");
            match script.languages[..] {
                ["panic"] => resume_unwind(Box::new("on purpose")),
                ["wait"] => self.go.lock().unwrap().recv().unwrap(),
                _ => {}
            }
            let folder = tempfile::tempdir().unwrap();
            fs::write(folder.path().join("graph"), SMALLEST_GRAPH).unwrap();
            let mut graph = runtime::open(&folder.path().join("graph")).unwrap();
            let done = graph
                .run_with_options(ort::inputs![Tensor::from_array(([1], vec![0f32]))?], run)
                .map(|_| ());
            self.say(if done.is_ok() { "finishes" } else { "is stopped" });
            done.map(|()| format!("{} samples", wave.len()))
        }
    }

    struct Setup {
        worker: Worker,
        events: Receiver<String>,
        go: Sender<()>,
    }

    fn setup() -> Setup {
        setup_where_it_stays(STAYS)
    }

    fn setup_where_it_stays(stays: Duration) -> Setup {
        let (say, events) = mpsc::channel();
        let (go, wait) = mpsc::channel();
        let wait = Arc::new(Mutex::new(wait));
        let load = move |model: &SpeechModel, _: &Path| -> Loaded {
            if model.spec == BROKEN.spec {
                return Err("half a file".into());
            }
            let engine = Fake {
                spec: model.spec,
                events: say.clone(),
                go: wait.clone(),
            };
            engine.say("loads");
            Ok(Box::new(engine))
        };
        Setup {
            worker: Worker::start(load, stays),
            events,
            go,
        }
    }

    fn recording(script: &'static str) -> Recording {
        Recording {
            samples: [1; 2400].into(),
            rate: 24_000,
            hints: Hints {
                languages: vec![script],
                ..Hints::default()
            },
        }
    }

    impl Setup {
        async fn ask(&self, model: &'static SpeechModel, script: &'static str) -> Result<String, String> {
            self.ask_with(&Store::new(&Env::default()), model, script).await
        }

        async fn ask_with(
            &self,
            store: &Store,
            model: &'static SpeechModel,
            script: &'static str,
        ) -> Result<String, String> {
            let text = self.worker.transcribe(model, store, recording(script)).await;
            text.map_err(|e| e.to_string())
        }

        async fn warm(&self, model: &'static SpeechModel) {
            let store = Store::new(&Env::default());
            self.worker.warm(model, &store, recording("")).await.unwrap();
        }

        fn events(&self) -> Vec<String> {
            self.events.try_iter().collect()
        }
    }

    #[tokio::test]
    async fn keeps_one_model_and_frees_it_before_the_next() {
        let t = setup();
        assert_eq!(t.ask(&A, "").await.unwrap(), "1600 samples");
        t.ask(&A, "").await.unwrap();
        assert_eq!(
            t.events(),
            ["a:1 loads", "a:1 hears", "a:1 finishes", "a:1 hears", "a:1 finishes"]
        );
        t.ask(&B, "").await.unwrap();
        assert_eq!(t.events(), ["a:1 leaves", "b:1 loads", "b:1 hears", "b:1 finishes"]);
    }

    #[tokio::test]
    async fn only_a_model_that_nobody_used_for_a_while_has_to_be_woken() {
        let t = setup_where_it_stays(Duration::MAX);
        t.warm(&A).await;
        t.warm(&A).await;
        assert_eq!(t.events(), ["a:1 loads", "a:1 hears", "a:1 finishes"]);
        t.warm(&B).await;
        assert_eq!(t.events(), ["a:1 leaves", "b:1 loads", "b:1 hears", "b:1 finishes"]);

        let t = setup_where_it_stays(Duration::ZERO);
        t.ask(&A, "").await.unwrap();
        t.warm(&A).await;
        let twice = ["a:1 loads", "a:1 hears", "a:1 finishes", "a:1 hears", "a:1 finishes"];
        assert_eq!(t.events(), twice);
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn its_thread_does_not_wait_behind_other_programs() {
        let (told, hurries) = mpsc::channel();
        let load = move |_: &SpeechModel, _: &Path| -> Loaded {
            told.send(runtime::is_in_a_hurry()).unwrap();
            Err("nothing to load".into())
        };
        let worker = Worker::start(load, STAYS);
        let store = Store::new(&Env::default());
        assert!(worker.transcribe(&A, &store, recording("")).await.is_err());
        assert!(hurries.recv().unwrap());
    }

    #[tokio::test]
    async fn a_dropped_request_never_starts_or_ends_at_once() {
        let t = setup();
        let mut under_way = Box::pin(t.ask(&A, "wait"));
        assert!(under_way.as_mut().now_or_never().is_none());
        assert_eq!(t.events.recv().unwrap(), "a:1 loads");
        assert_eq!(t.events.recv().unwrap(), "a:1 hears");
        assert!(t.ask(&B, "").now_or_never().is_none()); // waits for its turn, and is dropped
        drop(under_way);
        t.go.send(()).unwrap();
        t.ask(&A, "").await.unwrap();
        assert_eq!(t.events(), ["a:1 is stopped", "a:1 hears", "a:1 finishes"]);
    }

    #[tokio::test]
    async fn one_that_comes_later_is_found() {
        let folder = tempfile::tempdir().unwrap();
        let env = [("FREEFALL_MODELS_DIR".into(), folder.path().to_str().unwrap().into())];
        let (t, store) = (setup(), Store::new(&env.into_iter().collect()));
        t.ask_with(&store, &MISSING, "").await.unwrap_err();
        let file = store.folder(&MISSING).join(MISSING.files[0].name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "x").unwrap();
        assert_eq!(t.ask_with(&store, &MISSING, "").await.unwrap(), "1600 samples");
    }

    #[tokio::test]
    async fn a_failure_costs_one_answer() {
        let t = setup();
        assert_eq!(
            t.ask(&MISSING, "").await.unwrap_err(),
            "The speech model missing:1 is not here yet. The app fetches it by itself; in a terminal, run: freefall \
             speech-model install missing:1"
        );
        assert_eq!(
            t.ask(&BROKEN, "").await.unwrap_err(),
            "The speech model broken:1 does not open (half a file). Download it again."
        );
        assert_eq!(
            t.ask(&A, "panic").await.unwrap_err(),
            "The speech model a:1 stopped working. Try again."
        );
        assert_eq!(t.ask(&A, "").await.unwrap(), "1600 samples");
        assert_eq!(
            t.events(),
            [
                "a:1 loads",
                "a:1 hears",
                "a:1 leaves",
                "a:1 loads",
                "a:1 hears",
                "a:1 finishes"
            ]
        );
    }
}
