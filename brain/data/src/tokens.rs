//! The tokens of today: what the models read and wrote since midnight, also
//! before this program began. They tell about how much a day costs, so nobody
//! misses the last minute before a crash.

use std::cell::{Cell, RefCell};
use std::io::{self, Write, stderr};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{fs, mem};

use freefall_kernel::Tokens;
use freefall_kernel::private::{self, reason};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;
use tokio::time::Instant;

/// From one time it is written to the next.
const SELDOM: Duration = Duration::from_secs(60);

pub struct TokensToday {
    file: PathBuf,
    /// The name of today.
    today: Box<dyn Fn() -> String>,
    all: RefCell<Count>,
    /// What the file does not have yet.
    new: RefCell<Count>,
    written: Cell<Instant>,
    told: watch::Sender<Tokens>,
}

/// What was used on one day.
#[derive(Serialize, Deserialize, Default)]
struct Count {
    day: String,
    #[serde(flatten)]
    tokens: Tokens,
}

impl Count {
    /// With what was used on `day`. Another day begins at zero.
    fn with(self, day: &str, used: Tokens) -> Count {
        let before = if self.day == day {
            self.tokens
        } else {
            Tokens::default()
        };
        Count {
            day: day.into(),
            tokens: Tokens {
                input: before.input.saturating_add(used.input),
                cached: before.cached.saturating_add(used.cached),
                output: before.output.saturating_add(used.output),
            },
        }
    }

    fn is_empty(&self) -> bool {
        self.tokens == Tokens::default()
    }
}

impl TokensToday {
    pub fn in_folder(data_dir: &Path) -> TokensToday {
        TokensToday::with_calendar(data_dir, Box::new(today))
    }

    fn with_calendar(data_dir: &Path, today: Box<dyn Fn() -> String>) -> TokensToday {
        let file = data_dir.join("tokens.json");
        TokensToday {
            today,
            all: RefCell::new(read(&file)),
            file,
            new: RefCell::default(),
            written: Cell::new(Instant::now()),
            told: watch::Sender::new(Tokens::default()),
        }
    }

    /// How many there are now, and then each time that changes.
    pub fn follow(&self) -> watch::Receiver<Tokens> {
        // The last ones may be from yesterday.
        self.add(Tokens::default());
        self.told.subscribe()
    }

    pub fn add(&self, used: Tokens) {
        let today = (self.today)();
        for count in [&self.all, &self.new] {
            let before = count.take();
            count.replace(before.with(&today, used));
        }
        if self.written.get().elapsed() >= SELDOM {
            self.write();
        }
        let all = self.all.borrow().tokens;
        self.told.send_if_modified(|told| mem::replace(told, all) != all);
    }

    fn write(&self) {
        let mut new = self.new.borrow_mut();
        if new.is_empty() {
            return;
        }
        // Another brain may have written there since.
        let all = read(&self.file).with(&new.day, new.tokens);
        let text = serde_json::to_vec(&all).expect("a name and numbers are JSON");
        self.written.set(Instant::now());
        match private::replace(&self.file, &text) {
            Ok(()) => {
                *new = Count::default();
                self.all.replace(all);
            }
            Err(e) => complain(&self.file, &e),
        }
    }
}

impl Drop for TokensToday {
    fn drop(&mut self) {
        // Those of yesterday are of no use to anybody.
        self.add(Tokens::default());
        self.write();
    }
}

/// None, if there is no use in it.
fn read(file: &Path) -> Count {
    let text = fs::read(file).ok();
    let count = text.and_then(|text| serde_json::from_slice(&text).ok());
    count.unwrap_or_default()
}

fn complain(file: &Path, error: &io::Error) {
    // An app that is gone reads nothing any more.
    let _ = writeln!(stderr(), "cannot write {}: {}", file.display(), reason(error));
}

/// As 2026-12-22, on the clock of this computer.
fn today() -> String {
    let since_1970 = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    day_of(since_1970.as_secs() as libc::time_t)
}

fn day_of(moment: libc::time_t) -> String {
    // SAFETY: a date is numbers, and the name of its time zone where it has
    // one: zeros are good for both. The call fills it in and keeps nothing.
    let date = unsafe {
        let mut date: libc::tm = mem::zeroed();
        #[cfg(unix)]
        libc::localtime_r(&moment, &mut date);
        #[cfg(windows)]
        libc::localtime_s(&mut date, &moment);
        date
    };
    format!("{}-{:02}-{:02}", date.tm_year + 1900, date.tm_mon + 1, date.tm_mday)
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use tempfile::TempDir;
    use tokio::time::advance;

    use super::*;

    const USED: Tokens = Tokens {
        input: 5000,
        cached: 4000,
        output: 60,
    };

    /// A folder, and a calendar that somebody turns.
    fn calendar() -> (TempDir, Rc<RefCell<String>>, impl Fn() -> TokensToday) {
        let home = tempfile::tempdir().unwrap();
        let day = Rc::new(RefCell::new("2026-12-22".to_owned()));
        let (folder, seen) = (home.path().to_owned(), day.clone());
        let open = move || {
            let seen = seen.clone();
            TokensToday::with_calendar(&folder, Box::new(move || seen.borrow().clone()))
        };
        (home, day, open)
    }

    fn times(n: u64) -> Tokens {
        Tokens {
            input: n * USED.input,
            cached: n * USED.cached,
            output: n * USED.output,
        }
    }

    fn file(home: &TempDir) -> Option<String> {
        fs::read_to_string(home.path().join("tokens.json")).ok()
    }

    #[tokio::test]
    async fn whoever_follows_hears_every_change() {
        let (_home, _, open) = calendar();
        let tokens = open();
        tokens.add(USED);
        let mut heard = tokens.follow();
        assert_eq!(*heard.borrow_and_update(), USED);
        tokens.add(Tokens::default());
        assert!(!heard.has_changed().unwrap(), "that is no news");
        tokens.add(USED);
        assert!(heard.has_changed().unwrap());
        assert_eq!(*heard.borrow_and_update(), times(2));
    }

    #[tokio::test]
    async fn the_next_program_goes_on_where_this_one_ended() {
        let (home, _, open) = calendar();
        for n in 1..=3 {
            let tokens = open();
            tokens.add(USED);
            assert_eq!(*tokens.follow().borrow(), times(n));
        }
        let written = r#"{"day":"2026-12-22","input":15000,"cached":12000,"output":180}"#;
        assert_eq!(file(&home).unwrap(), written);
        fs::write(home.path().join("tokens.json"), "half a").unwrap();
        assert_eq!(*open().follow().borrow(), Tokens::default(), "one cannot know");
    }

    #[tokio::test]
    async fn a_new_day_begins_at_zero() {
        let (home, day, open) = calendar();
        let tokens = open();
        tokens.add(USED);
        let mut heard = tokens.follow();
        day.replace("2026-12-23".into());
        // An app that comes now asks for today.
        assert_eq!(*tokens.follow().borrow(), Tokens::default());
        assert_eq!(*heard.borrow_and_update(), Tokens::default());
        tokens.add(USED);
        assert_eq!(*heard.borrow_and_update(), USED);
        drop(tokens);
        assert!(file(&home).unwrap().starts_with(r#"{"day":"2026-12-23","input":5000,"#));
        day.replace("2026-12-24".into());
        assert_eq!(*open().follow().borrow(), Tokens::default());
    }

    #[tokio::test(start_paused = true)]
    async fn it_is_written_once_a_minute_and_at_the_end() {
        let (home, _, open) = calendar();
        let tokens = open();
        let input = || file(&home).map(|text| text.split("\"input\":").nth(1).unwrap()[..5].to_owned());
        tokens.add(USED);
        advance(Duration::from_secs(59)).await;
        tokens.add(USED);
        assert_eq!(input(), None);
        advance(Duration::from_secs(1)).await;
        tokens.add(USED);
        assert_eq!(input().unwrap(), "15000");
        tokens.add(USED);
        assert_eq!(input().unwrap(), "15000");
        drop(tokens);
        assert_eq!(input().unwrap(), "20000");
    }

    /// While the user changes the model, the old brain is still there.
    #[tokio::test(start_paused = true)]
    async fn two_at_once_add_to_the_same_day() {
        let (_home, _, open) = calendar();
        let (one, other) = (open(), open());
        one.add(USED);
        other.add(times(2));
        drop(one);
        advance(SELDOM).await;
        other.add(USED);
        assert_eq!(*other.follow().borrow(), times(4), "with those of the other one");
        drop(other);
        assert_eq!(*open().follow().borrow(), times(4));
    }

    #[tokio::test]
    async fn what_is_left_from_yesterday_does_not_take_the_place_of_today() {
        let (_home, day, open) = calendar();
        let (one, other) = (open(), open());
        one.add(USED);
        day.replace("2026-12-23".into());
        other.add(times(2));
        drop(other);
        drop(one);
        assert_eq!(*open().follow().borrow(), times(2));
    }

    #[tokio::test(start_paused = true)]
    async fn what_cannot_be_written_is_kept_for_the_next_time() {
        let (home, _, open) = calendar();
        let tokens = open();
        let path = home.path().join("tokens.json");
        fs::create_dir(&path).unwrap();
        tokens.add(USED);
        advance(SELDOM).await;
        tokens.add(USED);
        assert_eq!(*tokens.follow().borrow(), times(2));
        fs::remove_dir(&path).unwrap();
        drop(tokens);
        assert_eq!(*open().follow().borrow(), times(2));
    }

    /// In most places the day does not begin when it does in Greenwich.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_day_begins_at_midnight_here() {
        // The hours around the end of 2026.
        for moment in (1_798_675_200..1_798_848_000).step_by(3600) {
            let date = std::process::Command::new("/bin/date")
                .args(["-r", &moment.to_string(), "+%Y-%m-%d"])
                .output()
                .unwrap();
            assert_eq!(day_of(moment), String::from_utf8(date.stdout).unwrap().trim());
        }
        assert_eq!(today().len(), "2026-12-22".len());
    }
}
