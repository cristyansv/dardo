//! A file with a line for each thing that happened lately. After so many days a
//! line goes.

use std::convert::Infallible;
use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use freefall_kernel::private;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tokio::time::sleep;

use crate::{Moment, complain};

const DAY: i64 = 24 * 60 * 60 * 1000;
/// From one look for old lines to the next. A Mac that slept over midnight tells
/// nobody that it is another day.
const OFTEN: Duration = Duration::from_secs(60 * 60);

/// Only the user can read it. A line is JSON, and its `at` is a [`Moment`].
#[derive(Debug, Clone)]
pub struct Lately {
    file: PathBuf,
    /// How old a line may be, in milliseconds.
    lasts: i64,
}

#[derive(Deserialize)]
struct Dated {
    at: Moment,
}

impl Lately {
    pub fn new(file: PathBuf, days: i64) -> Lately {
        Lately {
            file,
            lasts: days * DAY,
        }
    }

    pub fn path(&self) -> &Path {
        &self.file
    }

    pub fn add(&self, line: &impl Serialize) -> io::Result<()> {
        let mut text = serde_json::to_vec(line)?;
        text.push(b'\n');
        // Opened for each line: the user can delete it whenever they want, and
        // another program may write there, too.
        private::open(&self.file)?.write_all(&text)
    }

    /// In the order in which they were written, without what nobody can read.
    pub fn all<T: DeserializeOwned>(&self) -> io::Result<Vec<T>> {
        let text = self.text()?;
        Ok(text
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect())
    }

    pub fn delete(&self) -> io::Result<()> {
        private::delete(&self.file)
    }

    /// Drops what is too old: now, and again each hour from then on.
    pub async fn stays_short(&self) -> Infallible {
        loop {
            if let Err(e) = self.drop_the_old(&Moment::now()) {
                complain(&self.file, &e);
            }
            sleep(OFTEN).await;
        }
    }

    pub(crate) fn drop_the_old(&self, now: &Moment) -> io::Result<()> {
        // What has no date goes with those around it.
        let is_old = |line: &str| serde_json::from_str(line).map_or(true, |Dated { at }| now.since(&at) > self.lasts);
        let text = self.text()?;
        let mut young = text.as_str();
        while let Some((_, later)) = young.split_once('\n').filter(|(line, _)| is_old(line)) {
            young = later;
        }
        match young.len() {
            0 => self.delete(),
            all if all == text.len() => Ok(()),
            _ => private::replace(&self.file, young.as_bytes()),
        }
    }

    fn text(&self) -> io::Result<String> {
        match fs::read(&self.file) {
            Ok(text) => Ok(String::from_utf8_lossy(&text).into_owned()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(String::new()),
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use freefall_kernel::Job;
    use tempfile::TempDir;

    use super::*;

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Seen {
        at: Moment,
        what: String,
    }

    const NOW: u64 = 1_797_982_867_123;

    /// So many milliseconds before now.
    fn seen(before: u64, what: &str) -> Seen {
        Seen {
            at: (UNIX_EPOCH + Duration::from_millis(NOW - before)).into(),
            what: what.into(),
        }
    }

    /// Lines that last two days.
    fn lately() -> (TempDir, Lately) {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("made/for/it.jsonl");
        (home, Lately::new(file, 2))
    }

    fn left(lately: &Lately) -> Vec<String> {
        lately
            .all()
            .unwrap()
            .into_iter()
            .map(|Seen { what, .. }| what)
            .collect()
    }

    #[test]
    fn each_thing_is_a_line_at_the_end() {
        let (_home, lately) = lately();
        assert_eq!(left(&lately), [""; 0], "nothing happened yet");
        let (one, other) = (seen(7, "one\nof two lines"), seen(5, "the other"));
        lately.add(&one).unwrap();
        lately.add(&other).unwrap();
        let text = fs::read_to_string(lately.path()).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(text.ends_with("\"what\":\"the other\"}\n"), "{text}");
        assert_eq!(lately.all::<Seen>().unwrap(), [one, other]);
        fs::write(lately.path(), format!("half a l\n{text}{{\"at\":")).unwrap();
        assert_eq!(left(&lately), ["one\nof two lines", "the other"]);
        lately.delete().unwrap();
        lately.delete().unwrap();
        assert_eq!(left(&lately), [""; 0]);
    }

    #[test]
    fn what_is_too_old_goes_and_the_rest_is_as_it_was() {
        const TWO_DAYS: u64 = 2 * DAY as u64;
        let now = seen(0, "").at;
        let (_home, lately) = lately();
        for (before, what) in [
            (9 * TWO_DAYS, "long ago"),
            (TWO_DAYS + 1, "too old"),
            (TWO_DAYS, "old"),
            (5, "new"),
        ] {
            lately.add(&seen(before, what)).unwrap();
        }
        let text = fs::read_to_string(lately.path()).unwrap();
        fs::write(lately.path(), format!("half a l\n{text}{{\"at\":")).unwrap();
        lately.drop_the_old(&now).unwrap();
        assert_eq!(left(&lately), ["old", "new"]);
        assert!(
            fs::read_to_string(lately.path())
                .unwrap()
                .ends_with("\"new\"}\n{\"at\":")
        );
        let written = || fs::metadata(lately.path()).unwrap().modified().unwrap();
        let before = written();
        lately.drop_the_old(&now).unwrap();
        assert_eq!(written(), before, "it is only written when something goes");
    }

    #[test]
    fn nothing_is_left_of_it_when_everything_is_too_old() {
        let (_home, lately) = lately();
        lately.drop_the_old(&Moment::now()).unwrap();
        lately.add(&seen(0, "old")).unwrap();
        let later: Moment = (UNIX_EPOCH + Duration::from_millis(NOW + 3 * DAY as u64)).into();
        lately.drop_the_old(&later).unwrap();
        assert!(!lately.path().exists());
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn it_looks_when_the_program_starts_and_each_hour_after_that() {
        let (_home, lately) = lately();
        let new = Seen {
            at: SystemTime::now().into(),
            what: "new".into(),
        };
        let add = || {
            lately
                .add(&Seen {
                    at: "2001-01-01T00:00:00.000+00:00".parse().unwrap(),
                    what: "old".into(),
                })
                .unwrap();
            lately.add(&new).unwrap();
        };
        add();
        let file = lately.clone();
        let _looks = Job::spawn(async move { file.stays_short().await });
        sleep(Duration::from_millis(1)).await;
        assert_eq!(left(&lately), ["new"]);
        lately.delete().unwrap();
        add();
        sleep(OFTEN - Duration::from_millis(2)).await;
        assert_eq!(left(&lately), ["old", "new"]);
        sleep(Duration::from_millis(2)).await;
        assert_eq!(left(&lately), ["new"]);
    }
}
