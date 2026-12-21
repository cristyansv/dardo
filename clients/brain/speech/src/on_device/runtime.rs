//! How every graph is opened and fed: ONNX Runtime, on the CPU.

use std::path::Path;
use std::sync::LazyLock;
use std::thread::available_parallelism;

use ort::environment::Environment;
use ort::logging::LogLevel;
use ort::session::Session;
use ort::session::builder::AutoDevicePolicy;

/// More was slower on the machines measured.
const THREADS: usize = 4;

/// ONNX Runtime allows one per process.
static ENVIRONMENT: LazyLock<Environment> = LazyLock::new(|| {
    ort::init()
        .with_telemetry(false)
        .build()
        .expect("ONNX Runtime starts once")
});

pub(super) fn open(graph: &Path) -> ort::Result<Session> {
    Session::builder(&ENVIRONMENT)?
        // On a Mac the default hands parts of a graph to Core ML.
        .with_auto_device(AutoDevicePolicy::PreferCPU)?
        .with_intra_threads(THREADS.min(available_parallelism().map_or(1, usize::from)))?
        .with_log_level(LogLevel::Error)?
        .commit_from_file(graph)
}

/// The place of the highest number, the first one when several are.
pub(super) fn highest(numbers: &[f32]) -> usize {
    let mut best = 0;
    for (i, x) in numbers.iter().enumerate() {
        if *x > numbers[best] {
            best = i;
        }
    }
    best
}
