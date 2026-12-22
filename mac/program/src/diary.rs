//! The diary of the app, in a file that a person can read.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use freefall_kernel::private;
use objc2::rc::{Retained, autoreleasepool};
use objc2_foundation::{NSDate, NSDateFormatter, NSLocale, ns_string};

/// In bytes: some days of talk.
const LONGEST: u64 = 1_000_000;

pub struct Diary {
    file: PathBuf,
    clock: Retained<NSDateFormatter>,
}

impl Diary {
    pub fn new(file: PathBuf) -> Diary {
        let clock = NSDateFormatter::new();
        // The same for everybody, whatever calendar they live by.
        clock.setLocale(Some(&NSLocale::localeWithLocaleIdentifier(ns_string!("en_US_POSIX"))));
        clock.setDateFormat(Some(ns_string!("yyyy-MM-dd HH:mm:ss.SSS")));
        Diary { file, clock }
    }

    fn now(&self) -> String {
        autoreleasepool(|_| self.clock.stringFromDate(&NSDate::now()).to_string())
    }
}

impl freefall_app::Diary for Diary {
    fn write(&self, line: &str) {
        let line = format!("{}  {line}\n", self.now());
        // Whoever uses the app misses nothing, and can do nothing about it.
        let _ = add(&self.file, &line);
    }

    fn delete(&self) -> io::Result<()> {
        private::delete(&self.file)
    }
}

fn add(file: &Path, line: &str) -> io::Result<()> {
    if fs::metadata(file).is_ok_and(|now| now.len() > LONGEST) {
        forget_half(file)?;
    }
    private::open(file)?.write_all(line.as_bytes())
}

/// The older one.
fn forget_half(file: &Path) -> io::Result<()> {
    let all = fs::read(file)?;
    let half = &all[all.len() / 2..];
    let cut = half
        .iter()
        .position(|byte| *byte == b'\n')
        .map_or(half.len(), |end| end + 1);
    private::replace(file, &half[cut..])
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use freefall_app::Diary as _;

    use super::*;

    #[test]
    fn each_line_has_its_time_and_only_the_user_can_read_it() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("made/for/it.txt");
        for line in ["Somebody talks", "Heard 15 letters"] {
            Diary::new(file.clone()).write(line);
        }
        let shape = |line: &str| line.replace(|c: char| c.is_ascii_digit(), "0");
        let written = fs::read_to_string(&file).unwrap();
        let lines: Vec<_> = written.lines().map(shape).collect();
        assert_eq!(
            lines,
            [
                "0000-00-00 00:00:00.000  Somebody talks",
                "0000-00-00 00:00:00.000  Heard 00 letters"
            ]
        );
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn the_older_half_goes_when_it_is_too_long() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("diary.txt");
        let lines = |from: usize| (from..100_000).map(|n| format!("line {n:05}\n")).collect::<String>();
        fs::write(&file, lines(0)).unwrap();
        Diary::new(file.clone()).write("the next");
        let written = fs::read_to_string(&file).unwrap();
        let (old, next) = written.split_at(lines(50_001).len());
        assert!(old == lines(50_001), "{}", &old[..60]);
        assert!(next.ends_with("  the next\n") && next.lines().count() == 1, "{next}");
        assert_eq!(fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        // It has room again.
        Diary::new(file.clone()).write("one more");
        assert!(fs::read_to_string(&file).unwrap().starts_with("line 50001\n"));
    }

    #[test]
    fn it_is_gone_when_they_want_it_gone_and_the_next_line_begins_another() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("diary.txt");
        let diary = Diary::new(file.clone());
        diary.write("The microphone opens: AirPods");
        diary.delete().unwrap();
        assert!(!file.exists());
        diary.delete().expect("it may be gone already");
        diary.write("Somebody talks");
        let written = fs::read_to_string(&file).unwrap();
        assert!(
            written.ends_with("  Somebody talks\n") && written.lines().count() == 1,
            "{written}"
        );
    }

    #[test]
    fn nobody_hears_that_it_cannot_be_written() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("a file");
        fs::write(&file, "").unwrap();
        Diary::new(file.join("diary.txt")).write("Somebody talks");
        assert_eq!(fs::read_to_string(&file).unwrap(), "");
    }
}
