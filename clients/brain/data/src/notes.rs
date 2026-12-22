//! What the user wants the model to know in one app only ("sign with 'Best,
//! Sam'" in Mail): one file, which the app, a terminal and the Python brain
//! may change at the same moment.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fmt, thread};

use freefall_planner::AppNotes;
use freefall_pycompat::text::is_printable;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::private::{self, reason};

/// Of the file.
const VERSION: u32 = 1;
const MAX_NAME: usize = 256;

/// Why the notes stay as they are, in words for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotesError(String);

impl fmt::Display for NotesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for NotesError {}

/// By the name of their app, as the user first wrote it.
type ByApp = BTreeMap<String, Vec<String>>;

#[derive(Serialize)]
struct Stored<'a> {
    version: u32,
    apps: &'a ByApp,
}

#[derive(Debug, Clone)]
pub struct Notes {
    file: PathBuf,
}

impl Notes {
    /// Few and short, so that they cannot crowd the prompt.
    pub const MAX_APPS: usize = 10;
    /// Of one app.
    pub const MAX_NOTES: usize = 5;
    pub const MAX_CHARS: usize = 200;

    pub fn in_folder(data_dir: &Path) -> Notes {
        Notes {
            file: data_dir.join("app-notes.json"),
        }
    }

    pub fn path(&self) -> &Path {
        &self.file
    }

    pub fn all(&self) -> Result<BTreeMap<String, Vec<String>>, NotesError> {
        let cannot = |why: &dyn fmt::Display| refusal(format!("cannot read {}: {why}", self.file.display()));
        let text = match fs::read(&self.file) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(ByApp::new()),
            text => text.map_err(|e| cannot(&reason(&e)))?,
        };
        let stored: Value = serde_json::from_slice(&text).map_err(|e| cannot(&e))?;
        let Some(apps) = stored["apps"].as_object() else {
            return Err(cannot(&"no apps table"));
        };
        if stored.get("version").is_some_and(|version| *version != VERSION) {
            return Err(cannot(&"unsupported app-notes version"));
        }
        Ok(within_limits(apps))
    }

    /// For a task, which goes on without notes when nobody can read them.
    pub fn for_app(&self, name: &str) -> Option<AppNotes> {
        let mut all = self.all().ok()?.into_iter();
        all.find(|(app, _)| same_app(app, name))
            .map(|(app, lines)| AppNotes { app, lines })
    }

    /// One more note for an app. The answer is all of them, under the name
    /// the app was first written with.
    pub fn add(&self, app: &str, note: &str) -> Result<AppNotes, NotesError> {
        let (app, note) = (valid_name(app)?, valid_note(note)?);
        let _one_writer = self.lock()?;
        let mut all = self.all()?;
        let app = name_in(&all, app).unwrap_or_else(|| app.to_owned());
        if !all.contains_key(&app) && all.len() >= Notes::MAX_APPS {
            let most = Notes::MAX_APPS;
            return Err(refusal(format!(
                "notes are kept for at most {most} apps; remove one first"
            )));
        }
        let lines = all.entry(app.clone()).or_default();
        if lines.iter().any(|line| line == note) {
            return Err(refusal(format!("{app} already has that note")));
        }
        if lines.len() >= Notes::MAX_NOTES {
            let most = Notes::MAX_NOTES;
            return Err(refusal(format!("{app} already has {most} notes; remove some first")));
        }
        lines.push(note.to_owned());
        let lines = lines.clone();
        self.write(&all)?;
        Ok(AppNotes { app, lines })
    }

    /// The name of the app whose notes are gone; `None`: it had none.
    pub fn remove(&self, app: &str) -> Result<Option<String>, NotesError> {
        let _one_writer = self.lock()?;
        let mut all = self.all()?;
        let app = name_in(&all, app);
        if let Some(app) = &app {
            all.remove(app);
            self.write(&all)?;
        }
        Ok(app)
    }

    /// Of every app, also when nobody can read the file any more.
    pub fn clear(&self) -> Result<(), NotesError> {
        let _one_writer = self.lock()?;
        self.delete()
    }

    /// One writer at a time, in whichever program: closing the file lets go.
    fn lock(&self) -> Result<File, NotesError> {
        let file = private::open(&self.file.with_extension("json.lock"));
        let locked = file.and_then(|file| file.lock().map(|()| file));
        locked.map_err(|e| self.cannot("lock", &e))
    }

    /// A reader finds the old file or the new one, never a part of one.
    fn write(&self, all: &ByApp) -> Result<(), NotesError> {
        if all.is_empty() {
            return self.delete();
        }
        let write = || {
            let text = serde_json::to_vec_pretty(&Stored {
                version: VERSION,
                apps: all,
            })?;
            let mut new = tempfile::Builder::new()
                .prefix("app-notes.json.")
                .suffix(".tmp")
                .tempfile_in(self.file.parent().unwrap_or(Path::new(".")))?;
            new.write_all(&text)?;
            let new = new.into_temp_path();
            when_closed(|| fs::rename(&new, &self.file))
        };
        write().map_err(|e| self.cannot("write", &e))
    }

    fn delete(&self) -> Result<(), NotesError> {
        match when_closed(|| fs::remove_file(&self.file)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(self.cannot("delete", &e)),
            _ => Ok(()),
        }
    }

    fn cannot(&self, what: &str, error: &io::Error) -> NotesError {
        refusal(format!("cannot {what} {}: {}", self.file.display(), reason(error)))
    }
}

/// Whether two names are of one app: "Mail" and "mail.app" are, "Mail" and
/// "Mailspring" are not.
pub fn same_app(a: &str, b: &str) -> bool {
    key(a) == key(b)
}

fn key(name: &str) -> String {
    let name = name.trim().to_lowercase();
    let name = name.strip_suffix(".app").unwrap_or(&name);
    name.strip_suffix(".exe").unwrap_or(name).trim().to_owned()
}

fn name_in(all: &ByApp, app: &str) -> Option<String> {
    all.keys().find(|name| same_app(name, app)).cloned()
}

/// The user may have edited the file: what the rules refuse is left out.
fn within_limits(apps: &Map<String, Value>) -> ByApp {
    let kept = apps.iter().filter_map(|(name, notes)| {
        let notes = notes.as_array()?.iter().filter_map(Value::as_str);
        let notes: Vec<_> = notes
            .filter_map(|note| valid_note(note).ok())
            .map(str::to_owned)
            .take(Notes::MAX_NOTES)
            .collect();
        let name = valid_name(name).ok().filter(|_| !notes.is_empty())?;
        Some((name.to_owned(), notes))
    });
    kept.take(Notes::MAX_APPS).collect()
}

fn valid_name(name: &str) -> Result<&str, NotesError> {
    let name = name.trim();
    if key(name).is_empty() {
        return Err(refusal("app name is empty"));
    }
    if name.chars().count() > MAX_NAME || !is_printable(name) {
        let why = format!("app name must be printable and at most {MAX_NAME} characters");
        return Err(refusal(why));
    }
    Ok(name)
}

fn valid_note(note: &str) -> Result<&str, NotesError> {
    let note = note.trim();
    if note.is_empty() {
        return Err(refusal("note is empty"));
    }
    if !is_printable(note) {
        return Err(refusal("a note is one line of plain text"));
    }
    if note.chars().count() > Notes::MAX_CHARS {
        return Err(refusal(format!("a note is at most {} characters", Notes::MAX_CHARS)));
    }
    Ok(note)
}

fn refusal(why: impl Into<String>) -> NotesError {
    NotesError(why.into())
}

/// Windows does not replace or delete a file that another program has open
/// ("access denied" and "in use"). A virus scanner closes it in a moment.
fn when_closed(change: impl Fn() -> io::Result<()>) -> io::Result<()> {
    for wait in [1, 4, 16, 32, 64] {
        match change() {
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32)) => thread::sleep(Duration::from_millis(wait)),
            done => return done,
        }
    }
    change()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::{fs, thread};

    use serde_json::json;
    use tempfile::TempDir;

    use super::*;

    const SIGN: &str = "Sign emails with 'Best, Sam'";

    fn notes() -> (TempDir, Notes) {
        let home = tempfile::tempdir().unwrap();
        let notes = Notes::in_folder(&home.path().join("data"));
        (home, notes)
    }

    /// A file that somebody else wrote.
    fn written(text: &str) -> (TempDir, Notes) {
        let (home, notes) = notes();
        fs::create_dir(home.path().join("data")).unwrap();
        fs::write(notes.path(), text).unwrap();
        (home, notes)
    }

    fn of(app: &str, lines: &[&str]) -> AppNotes {
        AppNotes {
            app: app.into(),
            lines: lines.iter().map(ToString::to_string).collect(),
        }
    }

    fn refusal<T: fmt::Debug>(refused: Result<T, NotesError>) -> String {
        refused.unwrap_err().to_string()
    }

    #[test]
    fn notes_are_found_by_the_name_of_their_app() {
        let (home, notes) = notes();
        assert_eq!(notes.add("Mail", SIGN), Ok(of("Mail", &[SIGN])));
        // The same app, under the name it was first written with.
        let both = of("Mail", &[SIGN, "Never send without asking"]);
        assert_eq!(notes.add("mail.app", "Never send without asking"), Ok(both.clone()));
        notes.add(" Slack ", " Reply in the thread ").unwrap();
        for name in ["Mail", "MAIL", " Mail.app ", "Mail.exe"] {
            assert_eq!(notes.for_app(name), Some(both.clone()), "{name}");
        }
        for name in ["Mailspring", "Gmail", "Mai", "", " ", ".app"] {
            assert_eq!(notes.for_app(name), None, "{name}");
        }
        let elsewhere = Notes::in_folder(&home.path().join("data"));
        let all = ByApp::from([
            ("Mail".into(), both.lines),
            ("Slack".into(), vec!["Reply in the thread".into()]),
        ]);
        assert_eq!(elsewhere.all(), Ok(all));
    }

    #[test]
    fn an_app_or_all_of_them_are_forgotten() {
        let (_home, notes) = notes();
        assert_eq!(notes.remove("Mail"), Ok(None));
        notes.add("Mail", SIGN).unwrap();
        notes.add("Slack", "Reply in the thread").unwrap();
        assert_eq!(notes.remove("mail"), Ok(Some("Mail".into())));
        assert_eq!(notes.remove("Mail"), Ok(None));
        assert!(notes.for_app("Slack").is_some());
        notes.remove("Slack").unwrap();
        assert!(!notes.path().exists(), "nothing is left to keep");
        notes.add("Mail", SIGN).unwrap();
        notes.clear().unwrap();
        assert!(!notes.path().exists());
        assert_eq!(notes.clear(), Ok(()));
    }

    #[test]
    fn they_cannot_crowd_the_prompt() {
        let (_home, notes) = notes();
        for i in 0..Notes::MAX_APPS {
            notes.add(&format!("App {i}"), "note").unwrap();
        }
        let refused = refusal(notes.add("One too many", "note"));
        assert_eq!(refused, "notes are kept for at most 10 apps; remove one first");
        for i in 1..Notes::MAX_NOTES {
            notes.add("App 0", &format!("another {i}")).unwrap();
        }
        let refused = refusal(notes.add("app 0", "one more"));
        assert_eq!(refused, "App 0 already has 5 notes; remove some first");
        // Characters, not bytes.
        assert!(notes.add("App 1", &"é".repeat(Notes::MAX_CHARS)).is_ok());
        let refused = refusal(notes.add("App 1", &"é".repeat(Notes::MAX_CHARS + 1)));
        assert_eq!(refused, "a note is at most 200 characters");
    }

    #[test]
    fn what_is_no_note_is_refused() {
        let (_home, notes) = notes();
        let long = "x".repeat(257);
        let no_name = "app name must be printable and at most 256 characters";
        for (app, note, why) in [
            ("Mail", "", "note is empty"),
            ("Mail", "   ", "note is empty"),
            ("Mail", "line one\nline two", "a note is one line of plain text"),
            ("", "note", "app name is empty"),
            ("   ", "note", "app name is empty"),
            (".app", "note", "app name is empty"),
            ("Ma\0il", "note", no_name),
            (&long, "note", no_name),
        ] {
            assert_eq!(refusal(notes.add(app, note)), why, "{app:?} {note:?}");
        }
        assert!(!notes.path().exists());
    }

    #[test]
    fn the_same_note_twice_is_refused() {
        let (_home, notes) = notes();
        notes.add("Mail", SIGN).unwrap();
        assert_eq!(refusal(notes.add("mail.app", SIGN)), "Mail already has that note");
        let shouted = SIGN.to_uppercase();
        assert_eq!(notes.add("Mail", &shouted), Ok(of("Mail", &[SIGN, &shouted])));
    }

    #[test]
    fn a_file_edited_by_hand_keeps_what_the_rules_allow() {
        let mut apps = json!({
            "App 00": ["a", "b\nc", "x".repeat(201), 7, " d ", "e", "f", "g", "h"],
            "": ["no app"],
            "App 0": "no list",
            "App 01": ["", " "],
        });
        for i in 10..30 {
            apps[format!("App {i}")] = json!(["ok"]);
        }
        let (_home, notes) = written(&json!({"apps": apps}).to_string());
        assert_eq!(notes.for_app("app 00"), Some(of("App 00", &["a", "d", "e", "f", "g"])));
        assert_eq!(notes.all().unwrap().len(), Notes::MAX_APPS);
        assert!(notes.for_app("App 01").is_none());
        // It has no version, and can be changed all the same.
        assert_eq!(notes.remove("App 00"), Ok(Some("App 00".into())));
    }

    #[test]
    fn a_file_nobody_can_read_means_no_notes_and_stays_as_it_is() {
        for (text, why) in [
            ("{not json", "key must be a string at line 1 column 2"),
            ("", "EOF while parsing a value at line 1 column 0"),
            ("[]", "no apps table"),
            (r#"{"version": 1, "apps": []}"#, "no apps table"),
            // Of a newer Freefall.
            (
                r#"{"version": 2, "apps": {"Mail": ["x"]}}"#,
                "unsupported app-notes version",
            ),
            (
                r#"{"version": null, "apps": {"Mail": ["x"]}}"#,
                "unsupported app-notes version",
            ),
        ] {
            let (_home, notes) = written(text);
            let why = format!("cannot read {}: {why}", notes.path().display());
            assert_eq!(notes.for_app("Mail"), None);
            assert_eq!(refusal(notes.all()), why);
            assert_eq!(refusal(notes.add("Mail", SIGN)), why);
            assert_eq!(refusal(notes.remove("Mail")), why);
            assert_eq!(fs::read_to_string(notes.path()).unwrap(), text);
            notes.clear().unwrap();
            assert!(notes.add("Mail", SIGN).is_ok());
        }
    }

    #[test]
    fn the_file_is_the_one_the_python_brain_writes() {
        let (home, notes) = notes();
        notes.add("Mail", "Signé «Sam»").unwrap();
        let text = "{\n  \"version\": 1,\n  \"apps\": {\n    \"Mail\": [\n      \"Signé «Sam»\"\n    ]\n  }\n}";
        assert_eq!(
            fs::read_to_string(home.path().join("data/app-notes.json")).unwrap(),
            text
        );
        assert!(home.path().join("data/app-notes.json.lock").exists());
    }

    #[cfg(unix)]
    #[test]
    fn only_the_user_can_read_them() {
        use std::os::unix::fs::PermissionsExt;
        let (_home, notes) = notes();
        notes.add("Mail", SIGN).unwrap();
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(notes.path().parent().unwrap()), 0o700);
        assert_eq!(mode(notes.path()), 0o600);
        assert_eq!(mode(&notes.path().with_extension("json.lock")), 0o600);
    }

    #[test]
    fn writers_at_the_same_moment_lose_nothing() {
        let (home, notes) = notes();
        thread::scope(|scope| {
            for i in 0..Notes::MAX_APPS {
                // Each has the file open on its own, like the app and a terminal.
                let notes = Notes::in_folder(&home.path().join("data"));
                scope.spawn(move || {
                    for note in 0..3 {
                        notes.add(&format!("App {}", (i + note) % 10), &format!("{i}")).unwrap();
                    }
                });
            }
        });
        let kept: usize = notes.all().unwrap().values().map(Vec::len).sum();
        assert_eq!(kept, 30);
        let files = fs::read_dir(home.path().join("data")).unwrap().count();
        assert_eq!(files, 2, "the notes and their lock, and no half-written file");
    }

    #[test]
    fn a_folder_that_cannot_be_made_is_said_plainly() {
        let home = tempfile::tempdir().unwrap();
        fs::write(home.path().join("data"), "a file where the folder would go").unwrap();
        let notes = Notes::in_folder(&home.path().join("data"));
        let refused = refusal(notes.add("Mail", SIGN));
        assert!(
            refused.starts_with("cannot lock ") && !refused.contains("os error"),
            "{refused}"
        );
    }

    #[test]
    fn a_file_another_program_has_open_is_tried_again() {
        let fails = |times: usize, code| {
            let tried = Cell::new(0);
            let done = when_closed(|| {
                tried.set(tried.get() + 1);
                if tried.get() > times {
                    return Ok(());
                }
                Err(io::Error::from_raw_os_error(code))
            });
            (done.is_ok(), tried.get())
        };
        assert_eq!(fails(2, 5), (true, 3));
        assert_eq!(fails(2, 32), (true, 3));
        assert_eq!(fails(usize::MAX, 32), (false, 6), "it does not wait forever");
        assert_eq!(fails(2, 13), (false, 1), "nothing else gets better by waiting");
    }
}
