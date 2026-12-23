//! What the user asked for lately and what came of it, for as long as they want
//! that kept. It never leaves this computer.

use std::cell::RefCell;
use std::convert::Infallible;
use std::io;
use std::path::Path;

use freefall_kernel::Job;

use crate::{Entry, Lately, complain};

const DAYS: i64 = 14;

/// `record.jsonl`, with a line for each order. While it is off, nothing is
/// written there.
pub struct Record {
    file: Lately,
    /// Drops what is too old. `None`: it is off.
    tidies: RefCell<Option<Job<Infallible>>>,
}

impl Record {
    /// It is off.
    pub fn in_folder(data_dir: &Path) -> Record {
        Record {
            file: Lately::new(data_dir.join("record.jsonl"), DAYS),
            tidies: RefCell::default(),
        }
    }

    pub fn path(&self) -> &Path {
        self.file.path()
    }

    pub fn is_on(&self) -> bool {
        self.tidies.borrow().is_some()
    }

    /// The user wants it, or not any more: then what is there goes, too.
    pub fn keep(&self, on: bool) {
        let mut tidies = self.tidies.borrow_mut();
        if on {
            let file = self.file.clone();
            tidies.get_or_insert_with(|| Job::spawn(async move { file.stays_short().await }));
            return;
        }
        *tidies = None;
        if let Err(e) = self.delete() {
            complain(self.path(), &e);
        }
    }

    /// It goes on after that, if it is on.
    pub fn delete(&self) -> io::Result<()> {
        self.file.delete()
    }

    /// The one place that writes there. An order that cannot be written is
    /// lost, and the user has what they asked for all the same.
    pub fn add(&self, entry: Entry) {
        if self.is_on()
            && let Err(e) = self.file.add(&entry.tidied())
        {
            complain(self.path(), &e);
        }
    }

    /// The oldest one first.
    pub fn all(&self) -> io::Result<Vec<Entry>> {
        self.file.all()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::Duration;

    use tempfile::TempDir;
    use tokio::time::sleep;

    use super::*;
    use crate::{By, Did, End, Moment, Times};

    fn entry(at: Moment, said: &str) -> Entry {
        Entry {
            at,
            said: said.into(),
            by: By::Typed,
            app: None,
            did: vec![Did::ran("type \"hunter2\"", None, 700)],
            ended: End::Done,
            why: None,
            ms: Times::default(),
            talk_ms: None,
            changed: None,
        }
    }

    fn record() -> (TempDir, Record) {
        let home = tempfile::tempdir().unwrap();
        let record = Record::in_folder(&home.path().join("data"));
        (home, record)
    }

    fn said(record: &Record) -> Vec<String> {
        record.all().unwrap().into_iter().map(|entry| entry.said).collect()
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn nothing_is_written_while_it_is_off_and_what_is_there_goes_then() {
        let (_home, record) = record();
        record.add(entry(Moment::now(), "before"));
        assert!(!record.path().exists());
        record.keep(true);
        record.add(entry(Moment::now(), " one "));
        record.keep(true);
        record.add(entry(Moment::now(), "two"));
        assert_eq!(said(&record), ["one", "two"]);
        record.keep(false);
        assert!(!record.path().exists());
        record.add(entry(Moment::now(), "after"));
        assert!(!record.path().exists());
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn somebody_else_can_delete_it_while_it_is_on() {
        let (_home, record) = record();
        record.keep(true);
        record.add(entry(Moment::now(), "one"));
        Record::in_folder(record.path().parent().unwrap()).delete().unwrap();
        record.add(entry(Moment::now(), "two"));
        assert_eq!(said(&record), ["two"]);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn an_order_goes_after_two_weeks() {
        let (_home, record) = record();
        record.keep(true);
        for at in ["2001-01-01T00:00:00.000+00:00".parse().unwrap(), Moment::now()] {
            record.add(entry(at, "it"));
        }
        assert_eq!(said(&record), ["it", "it"]);
        sleep(Duration::from_millis(1)).await;
        assert_eq!(said(&record), ["it"]);
    }

    /// The disk is full, or somebody else owns the folder.
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn an_order_that_cannot_be_written_stops_nobody() {
        let (_home, record) = record();
        record.keep(true);
        fs::create_dir_all(record.path()).unwrap();
        record.add(entry(Moment::now(), "one"));
        fs::remove_dir(record.path()).unwrap();
        record.add(entry(Moment::now(), "two"));
        assert_eq!(said(&record), ["two"]);
    }

    #[cfg(unix)]
    #[tokio::test(flavor = "local", start_paused = true)]
    async fn only_the_user_can_read_it_and_no_password_is_in_it() {
        use std::os::unix::fs::PermissionsExt;
        let (_home, record) = record();
        record.keep(true);
        record.add(entry(Moment::now(), "log me in"));
        let mode = fs::metadata(record.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        let text = fs::read_to_string(record.path()).unwrap();
        assert!(text.contains("type (7 letters)") && !text.contains("hunter2"), "{text}");
    }
}
