//! What the tasks of a session did, one JSON line per note. It never leaves
//! this computer, and what was typed is not in it.

use std::cell::RefCell;
use std::fs::File;
use std::io::{self, Write, stderr};
use std::path::{Path, PathBuf};

use freefall_kernel::SessionClock;
use freefall_kernel::private::{self, reason};
use freefall_planner::{Journal, untyped};
use serde::Serialize;
use serde_json::Value;

pub struct RunLog {
    clock: SessionClock,
    path: PathBuf,
    /// `None` once it cannot be written.
    file: RefCell<Option<File>>,
}

#[derive(Serialize)]
struct Line {
    /// Seconds since the log began.
    t: f64,
    #[serde(rename = "type")]
    what: &'static str,
    #[serde(flatten)]
    details: Value,
}

impl RunLog {
    /// Begin the log of a session, in a file of its own.
    pub fn start(folder: &Path, session: &str) -> RunLog {
        let path = folder.join(format!("{session}.jsonl"));
        let file = private::open(&path).inspect_err(|e| complain(&path, e)).ok();
        RunLog {
            clock: SessionClock::start(),
            path,
            file: RefCell::new(file),
        }
    }
}

impl Journal for RunLog {
    fn note(&self, what: &'static str, details: Value) {
        let mut log = self.file.borrow_mut();
        let Some(file) = &mut *log else { return };
        let t = (self.clock.now() * 10_000.0).round() / 10_000.0;
        let details = without_typed(details);
        if let Err(e) = write(file, &Line { t, what, details }) {
            complain(&self.path, &e);
            // A line after half a line could not be read.
            *log = None;
        }
    }
}

/// In every text, however deep it is.
fn without_typed(details: Value) -> Value {
    match details {
        Value::String(text) => untyped(&text).into(),
        Value::Array(each) => each.into_iter().map(without_typed).collect(),
        Value::Object(fields) => fields
            .into_iter()
            .map(|(name, value)| (name, without_typed(value)))
            .collect(),
        other => other,
    }
}

fn write(file: &mut File, line: &Line) -> io::Result<()> {
    let mut text = serde_json::to_vec(line)?;
    text.push(b'\n');
    file.write_all(&text)
}

fn complain(path: &Path, error: &io::Error) {
    // An app that is gone reads nothing any more.
    let _ = writeln!(
        stderr(),
        "cannot write {}: {}. This session goes on without a log.",
        path.display(),
        reason(error)
    );
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::Duration;

    use serde_json::json;
    use tempfile::TempDir;
    use tokio::time::advance;

    use super::*;

    fn runs() -> (TempDir, std::path::PathBuf) {
        let home = tempfile::tempdir().unwrap();
        let runs = home.path().join("runs");
        (home, runs)
    }

    #[tokio::test(start_paused = true)]
    async fn each_note_is_a_line_with_its_moment() {
        let (_home, runs) = runs();
        let log = RunLog::start(&runs, "s_1a");
        log.note("turn", json!({"turn": 1, "news": ["é\n"]}));
        advance(Duration::from_micros(1_234_560)).await;
        log.note("run_done", json!({"status": "done"}));
        let lines = "{\"t\":0.0,\"type\":\"turn\",\"news\":[\"é\\n\"],\"turn\":1}\n\
                     {\"t\":1.2346,\"type\":\"run_done\",\"status\":\"done\"}\n";
        assert_eq!(fs::read_to_string(runs.join("s_1a.jsonl")).unwrap(), lines);
    }

    #[test]
    fn what_was_typed_is_not_in_it() {
        let (_home, runs) = runs();
        let log = RunLog::start(&runs, "s_1");
        log.note("reply", json!({"text": "type #3 \"hunter2\"\npress return"}));
        log.note("turn", json!({"news": ["type \"hunter2\" failed: interrupted"]}));
        let kept = fs::read_to_string(runs.join("s_1.jsonl")).unwrap();
        assert!(!kept.contains("hunter2") && kept.contains("press return"), "{kept}");
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_can_read_it() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let (home, runs) = runs();
        RunLog::start(&runs, "s_1");
        assert_eq!((mode(&runs), mode(&runs.join("s_1.jsonl"))), (0o700, 0o600));
        // A folder of the user's own keeps the rights they gave it.
        let shared = home.path().join("shared");
        fs::create_dir(&shared).unwrap();
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o755)).unwrap();
        RunLog::start(&shared, "s_1");
        assert_eq!((mode(&shared), mode(&shared.join("s_1.jsonl"))), (0o755, 0o600));
    }

    #[test]
    fn a_session_goes_on_without_a_log() {
        let (_home, runs) = runs();
        fs::write(&runs, "a file where the folder would go").unwrap();
        let log = RunLog::start(&runs, "s_1");
        log.note("turn", json!({}));
        assert!(log.file.borrow().is_none());
    }

    #[test]
    fn a_line_that_cannot_be_written_is_the_last_one_tried() {
        let (_home, runs) = runs();
        let log = RunLog::start(&runs, "s_1");
        log.note("turn", json!({}));
        // It can only be read, as if the disk were full.
        *log.file.borrow_mut() = fs::File::open(runs.join("s_1.jsonl")).ok();
        log.note("turn", json!({}));
        assert!(log.file.borrow().is_none());
        log.note("turn", json!({}));
    }
}
