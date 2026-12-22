//! How every graph is opened and fed: ONNX Runtime, on the CPU.

use std::path::Path;
use std::process::Command;
use std::sync::LazyLock;
use std::thread::available_parallelism;

use ort::environment::Environment;
use ort::logging::LogLevel;
use ort::session::Session;
use ort::session::builder::AutoDevicePolicy;

/// Enough for a small graph, and all that a computer with few fast cores has.
const THREADS: usize = 4;
/// For an encoder, which takes most of the time: about a third faster than
/// four, with the same error rate.
const ENCODER_THREADS: usize = 8;

/// ONNX Runtime allows one per process.
static ENVIRONMENT: LazyLock<Environment> = LazyLock::new(|| {
    ort::init()
        .with_telemetry(false)
        .build()
        .expect("ONNX Runtime starts once")
});

/// A graph that hears a whole recording at once.
pub(super) fn open_encoder(graph: &Path) -> ort::Result<Session> {
    open_with(encoder_threads(fast_cores()), graph)
}

/// A graph that runs many times, a few milliseconds or less each.
pub(super) fn open(graph: &Path) -> ort::Result<Session> {
    open_with(THREADS, graph)
}

fn open_with(threads: usize, graph: &Path) -> ort::Result<Session> {
    Session::builder(&ENVIRONMENT)?
        // On a Mac the default hands parts of a graph to Core ML.
        .with_auto_device(AutoDevicePolicy::PreferCPU)?
        .with_intra_threads(threads.min(cores()))?
        // During a run the threads wait awake: waking them up for every step
        // of the graph costs more. When it ends they sleep at once, or they
        // would use the battery for nothing.
        .with_intra_op_spinning(true)?
        .with_config_entry("session.force_spinning_stop", "1")?
        .with_log_level(LogLevel::Error)?
        .commit_from_file(graph)
}

fn encoder_threads(fast_cores: Option<usize>) -> usize {
    match fast_cores {
        Some(ENCODER_THREADS..) => ENCODER_THREADS,
        _ => THREADS,
    }
}

/// The cores a Mac keeps for work that somebody waits for.
fn fast_cores() -> Option<usize> {
    let asked = Command::new("/usr/sbin/sysctl")
        .args(["-n", "hw.perflevel0.physicalcpu"])
        .output()
        .ok()?;
    str::from_utf8(&asked.stdout).ok()?.trim().parse().ok()
}

fn cores() -> usize {
    available_parallelism().map_or(1, usize::from)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_encoder_gets_eight_threads_only_where_there_are_eight_fast_cores() {
        for (fast_cores, threads) in [(None, 4), (Some(4), 4), (Some(6), 4), (Some(8), 8), (Some(12), 8)] {
            assert_eq!(encoder_threads(fast_cores), threads, "{fast_cores:?}");
        }
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    #[test]
    fn a_mac_says_how_many_fast_cores_it_has() {
        assert!((1..=cores()).contains(&fast_cores().unwrap()));
    }
}
