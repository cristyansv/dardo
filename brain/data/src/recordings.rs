//! What the user said, so that they can find out what the speech model made of
//! it: a sound for each phrase, and a line about it in a list. They are there
//! for some days, or until the user deletes them.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use freefall_kernel::phrases::Phrase;
use freefall_kernel::{private, wav};
use serde::Serialize;

use crate::{Lately, Moment};

const DAYS: u32 = 7;
const A_DAY: Duration = Duration::from_secs(24 * 3600);
/// Of all sounds together, in bytes: almost six hours.
const MOST: u64 = 1_000_000_000;
/// Of a second, as the microphone gives it: 24,000 samples of two bytes.
const A_SECOND: u64 = 48_000;

const LIST: &str = "voice.jsonl";
const SOUND: &str = ".wav";
/// Of a file that is not whole yet.
const PART: &str = ".tmp";

#[derive(Clone)]
pub struct Recordings {
    folder: PathBuf,
    list: Lately,
    most: u64,
    /// One change after the other, whoever has a copy of this.
    turn: Arc<Mutex<()>>,
}

#[derive(Serialize)]
struct Line<'a> {
    /// When they began, on the clock of this computer.
    at: &'a Moment,
    file: &'a str,
    heard: &'a str,
    /// Why nothing was.
    #[serde(skip_serializing_if = "Option::is_none")]
    failed: Option<String>,
    microphone: &'a str,
    /// How long the sound is.
    seconds: f64,
    /// Where the part of it begins that the speech model got.
    model_from: f64,
    /// How long the model took.
    ms: u64,
}

impl Recordings {
    pub fn in_folder(folder: PathBuf) -> Recordings {
        Recordings {
            list: Lately::new(folder.join(LIST), DAYS.into()),
            folder,
            most: MOST,
            turn: Arc::default(),
        }
    }

    /// The answer is how much there is then. It takes its time: not on the
    /// thread that hears the user.
    pub fn keep(&self, phrase: &Phrase, now: SystemTime) -> io::Result<Duration> {
        let _turn = self.turn();
        let (at, file) = self.free_name(phrase.began);
        let seconds = |samples: usize| (1000 * samples / phrase.rate as usize) as f64 / 1000.0;
        let line = Line {
            at: &at,
            file: &file,
            heard: phrase.words.as_deref().unwrap_or_default(),
            failed: phrase.words.as_ref().err().map(|why| why.reason()),
            microphone: &phrase.microphone,
            seconds: seconds(phrase.before.len() + phrase.sound.len()),
            model_from: seconds(phrase.before.len()),
            ms: phrase.took.as_millis() as u64,
        };
        let mut sound = vec![];
        wav::write(&mut sound, &[&*phrase.before, &*phrase.sound].concat(), phrase.rate);
        private::replace(&self.folder.join(&file), &sound)?;
        self.list.add(&line)?;
        self.throw_away(now)
    }

    /// Those that are too old go. The answer is how much is left.
    pub fn tidy(&self, now: SystemTime) -> io::Result<Duration> {
        let _turn = self.turn();
        self.throw_away(now)
    }

    /// All of them. What the user has put beside them stays.
    pub fn delete(&self) -> io::Result<()> {
        let _turn = self.turn();
        self.list.delete()?;
        for name in self.files()?.into_keys() {
            if name.ends_with(SOUND) || name.ends_with(PART) {
                private::delete(&self.folder.join(name))?;
            }
        }
        // It may not be empty.
        let _ = fs::remove_dir(&self.folder);
        Ok(())
    }

    fn turn(&self) -> MutexGuard<'_, ()> {
        self.turn.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Two never begin at the same moment, unless somebody sets the clock.
    fn free_name(&self, mut began: SystemTime) -> (Moment, String) {
        loop {
            let at = Moment::from(began);
            let file = name(&at);
            if !self.folder.join(&file).exists() {
                return (at, file);
            }
            began += Duration::from_millis(1);
        }
    }

    /// How big each is, by name, which is by age.
    fn files(&self) -> io::Result<BTreeMap<String, u64>> {
        let files = match fs::read_dir(&self.folder) {
            Err(why) if why.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
            files => files?,
        };
        let files = files.flatten().filter_map(|file| {
            let name = file.file_name().into_string().ok()?;
            Some((name, file.metadata().ok()?.len()))
        });
        Ok(files.collect())
    }

    fn throw_away(&self, now: SystemTime) -> io::Result<Duration> {
        let mut sounds = self.files()?;
        // Nobody writes one now: a program ended before it was whole.
        for part in sounds.keys().filter(|name| name.ends_with(PART)) {
            private::delete(&self.folder.join(part))?;
        }
        sounds.retain(|name, _| name.ends_with(SOUND));
        let mut bytes: u64 = sounds.values().sum();
        let oldest = name(&now.checked_sub(DAYS * A_DAY).unwrap_or(UNIX_EPOCH).into());
        while let Some(first) = sounds.first_entry()
            && (*first.key() < oldest || bytes > self.most)
        {
            private::delete(&self.folder.join(first.key()))?;
            bytes -= first.remove();
        }
        match sounds.is_empty() {
            // Who has no recordings is not asked whether to delete them.
            true => self.list.delete()?,
            false => self.list.drop_the_old(&now.into())?,
        }
        // With the few bytes at the head of each: nobody counts so exactly.
        Ok(Duration::from_millis(1000 * bytes / A_SECOND))
    }
}

/// Of the file for a phrase that began then, as `2026-12-23 00.41.07.123.wav`.
/// No colon: Finder shows it as a slash.
fn name(at: &Moment) -> String {
    let at = at.to_string().replace('T', " ").replace(':', ".");
    format!("{}{SOUND}", &at[..23])
}

#[cfg(test)]
mod tests {
    use freefall_kernel::SpeechError;
    use serde_json::{Value, json};
    use tempfile::TempDir;

    use super::*;

    struct Home {
        home: TempDir,
        recordings: Recordings,
    }

    impl Home {
        fn new() -> Home {
            let home = tempfile::tempdir().unwrap();
            Home {
                recordings: Recordings::in_folder(home.path().join("voice")),
                home,
            }
        }

        fn at(&self, name: &str) -> PathBuf {
            self.home.path().join("voice").join(name)
        }

        fn names(&self) -> Vec<String> {
            self.recordings.files().unwrap().into_keys().collect()
        }

        fn lines(&self) -> Vec<Value> {
            let list = fs::read_to_string(self.at(LIST)).unwrap_or_default();
            list.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
        }

        /// The words of those that are left.
        fn heard(&self) -> Vec<String> {
            let words = |line: &Value| line["heard"].as_str().unwrap().to_owned();
            self.lines().iter().map(words).collect()
        }

        /// The answer is how many seconds there are then.
        fn keep(&self, phrase: &Phrase) -> u64 {
            self.recordings.keep(phrase, phrase.began).unwrap().as_secs()
        }
    }

    /// Hours after a moment in December 2026.
    fn after(hours: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_797_951_840 + 3600 * hours) + Duration::from_millis(412)
    }

    /// Two seconds, with one second before them.
    fn phrase(words: &str, began: SystemTime) -> Phrase {
        Phrase {
            began,
            before: vec![1; 24_000].into(),
            sound: vec![-2; 48_000].into(),
            rate: 24_000,
            words: Ok(words.into()),
            took: Duration::from_millis(132),
            microphone: "AirPods".into(),
        }
    }

    #[test]
    fn a_phrase_is_a_sound_and_a_line() {
        let home = Home::new();
        assert_eq!(home.keep(&phrase("tierra WhatsApp", after(0))), 3);
        let at = Moment::from(after(0)).to_string();
        let file = format!("{} {}.wav", &at[..10], at[11..23].replace(':', "."));
        assert_eq!(home.names(), [&*file, LIST]);
        assert_eq!(
            home.lines(),
            [json!({
                "at": at,
                "file": file,
                "heard": "tierra WhatsApp",
                "microphone": "AirPods",
                "seconds": 3.0,
                "model_from": 1.0,
                "ms": 132,
            })]
        );
        let sound = fs::read(home.at(&file)).unwrap();
        assert_eq!(
            (&sound[..4], &sound[24..28]),
            (&b"RIFF"[..], &24_000u32.to_le_bytes()[..])
        );
        let (before, heard) = sound[44..].split_at(48_000);
        assert!(before.chunks(2).all(|sample| sample == 1i16.to_le_bytes()));
        assert!(heard.len() == 96_000 && heard.chunks(2).all(|sample| sample == (-2i16).to_le_bytes()));
    }

    #[cfg(unix)]
    #[test]
    fn nobody_else_can_hear_or_read_them() {
        use std::os::unix::fs::PermissionsExt;
        let home = Home::new();
        home.keep(&phrase("one", after(0)));
        let mode = |name: &str| fs::metadata(home.at(name)).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(""), 0o700);
        assert!(home.names().iter().all(|name| mode(name) == 0o600));
    }

    #[test]
    fn what_nobody_understood_is_kept_too() {
        let home = Home::new();
        home.keep(&phrase("", after(0)));
        let words = Err(SpeechError::TimedOut);
        // At the same moment, which cannot be.
        home.keep(&Phrase {
            words,
            ..phrase("", after(0))
        });
        let lines = home.lines();
        assert_eq!((&lines[0]["heard"], &lines[0]["failed"]), (&json!(""), &Value::Null));
        assert_eq!(
            (&lines[1]["heard"], &lines[1]["failed"]),
            (&json!(""), &json!("timed out"))
        );
        assert_eq!(home.names().len(), 3);
    }

    #[test]
    fn each_goes_after_seven_days() {
        let home = Home::new();
        for (words, hours) in [("one", 0), ("two", 5), ("three", 30)] {
            home.keep(&phrase(words, after(hours)));
        }
        let left = |hours, seconds| {
            let left = home.recordings.tidy(after(hours)).unwrap();
            assert_eq!(left.as_secs(), seconds);
            home.heard()
        };
        assert_eq!(left(7 * 24, 9), ["one", "two", "three"]);
        assert_eq!(left(7 * 24 + 1, 6), ["two", "three"]);
        // With the next phrase, too.
        assert_eq!(home.keep(&phrase("four", after(7 * 24 + 6))), 6);
        assert_eq!(home.heard(), ["three", "four"]);
        assert_eq!(left(30 * 24, 0), [""; 0]);
        assert_eq!(home.names(), [""; 0], "nor are the words left");
    }

    /// What was understood of them takes no room.
    #[test]
    fn the_oldest_sounds_go_when_they_are_too_many() {
        let mut home = Home::new();
        home.recordings.most = 2 * (44 + 3 * A_SECOND);
        for (hours, words) in ["one", "two", "three"].into_iter().enumerate() {
            home.keep(&phrase(words, after(hours as u64)));
        }
        let is_there = |line: &Value| home.at(line["file"].as_str().unwrap()).exists();
        let there: Vec<_> = home.lines().iter().map(is_there).collect();
        assert_eq!(there, [false, true, true]);
    }

    #[test]
    fn delete_leaves_only_what_is_not_ours() {
        let home = Home::new();
        home.recordings.delete().unwrap();
        home.keep(&phrase("one", after(0)));
        fs::write(home.at("half.wav.x7.tmp"), "RIFF").unwrap();
        home.recordings.delete().unwrap();
        assert!(!home.at("").exists());
        home.keep(&phrase("two", after(1)));
        fs::write(home.at("what I said.txt"), "cierra WhatsApp").unwrap();
        home.recordings.delete().unwrap();
        assert_eq!(home.names(), ["what I said.txt"]);
        assert_eq!(home.recordings.tidy(after(99 * 24)).unwrap(), Duration::ZERO);
        assert_eq!(home.names(), ["what I said.txt"]);
    }

    #[test]
    fn what_a_crash_left_goes_and_what_the_user_took_does_not_count() {
        let home = Home::new();
        home.keep(&phrase("one", after(0)));
        home.keep(&phrase("two", after(1)));
        fs::remove_file(home.at(&home.names()[0])).unwrap();
        fs::write(home.at("half.wav.x7.tmp"), "RIFF").unwrap();
        assert_eq!(home.recordings.tidy(after(2)).unwrap().as_secs(), 3);
        assert_eq!(home.names().len(), 2);
        fs::remove_file(home.at(&home.names()[0])).unwrap();
        assert!(home.recordings.tidy(after(3)).unwrap().is_zero());
        assert_eq!(home.names(), [""; 0], "no words stay that nobody can delete");
    }
}
