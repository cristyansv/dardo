//! Chromium browsers and Electron apps show accessibility nothing of their
//! pages until they are asked to. It costs them memory and work, so they are
//! asked only while Freefall looks, and what was switched on here is switched
//! off again.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use freefall_system::{App, Attribute, Desk, Handle, Process};

/// Never `AXEnhancedUserInterface`: that one also changes how windows move.
const SWITCH: &str = "AXManualAccessibility";
const RETRY: Duration = Duration::from_secs(2);
/// The newest ones that are noted down.
const NOTED: usize = 64;

/// Built on Chromium, and nothing in the app says so.
const BROWSERS: [&str; 16] = [
    "com.google.Chrome",
    "com.google.Chrome.beta",
    "com.google.Chrome.dev",
    "com.google.Chrome.canary",
    "org.chromium.Chromium",
    "com.microsoft.edgemac",
    "com.microsoft.edgemac.Beta",
    "com.microsoft.edgemac.Dev",
    "com.microsoft.edgemac.Canary",
    "com.brave.Browser",
    "com.brave.Browser.beta",
    "com.brave.Browser.nightly",
    "company.thebrowser.Browser",
    "com.vivaldi.Vivaldi",
    "com.operasoftware.Opera",
    "com.operasoftware.OperaGX",
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tree {
    /// It is no app that hides its pages, as far as anybody knows.
    Shown,
    /// It was on already: a screen reader needs it.
    Theirs,
    Ours,
    Refused(Instant),
}

pub(crate) struct Trees {
    known: Vec<(Process, Tree)>,
    lookers: usize,
    /// Where `Ours` are noted down, for after a crash.
    note: Option<PathBuf>,
}

impl Trees {
    pub const fn new() -> Trees {
        Trees {
            known: Vec::new(),
            lookers: 0,
            note: None,
        }
    }

    /// Somebody starts to look. Several can at once: one that ends must not
    /// take from the next one what it just found switched on.
    pub fn open(&mut self, note: Option<PathBuf>) {
        self.lookers += 1;
        self.note = note.or(self.note.take());
    }

    pub fn close(&mut self, desk: &dyn Desk, app_of: impl Fn(i32) -> Handle) {
        self.lookers = self.lookers.saturating_sub(1);
        if self.lookers == 0 {
            switch_off(&self.ours(), desk, app_of);
            self.known.clear();
            self.write_down();
        }
    }

    /// Before anything in that app is looked at. `insist`: whatever app it
    /// is, its page shows nothing.
    pub fn show(&mut self, app: &Handle, insist: bool, desk: &dyn Desk, now: Instant) {
        let Some(process) = desk.process(app.pid()).filter(|_| self.lookers > 0) else {
            return;
        };
        let known = self.known.iter().position(|(known, _)| *known == process);
        match known.map(|at| self.known[at].1) {
            Some(Tree::Theirs | Tree::Ours) => return,
            Some(Tree::Shown) if !insist => return,
            Some(Tree::Refused(then)) if now.duration_since(then) < RETRY => return,
            _ => {}
        }
        let hides = |app: App| app.pid == process.pid && hides_its_pages(&app);
        let tree = match insist || desk.apps().into_iter().any(hides) {
            true => switch_on(app, now),
            false => Tree::Shown,
        };
        match known {
            Some(at) => self.known[at].1 = tree,
            None => self.known.push((process, tree)),
        }
        if tree == Tree::Ours {
            self.write_down();
        }
    }

    fn ours(&self) -> Vec<Process> {
        let ours = self.known.iter().filter(|(_, tree)| *tree == Tree::Ours);
        ours.map(|(process, _)| *process).collect()
    }

    /// Without it only an app stays as it is after a crash, until it quits.
    fn write_down(&self) {
        if let Some(note) = &self.note {
            let _ = save(note, &self.ours());
        }
    }
}

/// What a run that crashed left switched on.
pub(crate) fn undo_a_crash(note: &Path, desk: &dyn Desk, app_of: impl Fn(i32) -> Handle) {
    switch_off(&load(note), desk, app_of);
    let _ = fs::remove_file(note);
}

fn hides_its_pages(app: &App) -> bool {
    let electron = "Contents/Frameworks/Electron Framework.framework";
    let is_electron = app.path.as_ref().is_some_and(|path| path.join(electron).exists());
    is_electron || app.bundle.as_deref().is_some_and(|bundle| BROWSERS.contains(&bundle))
}

fn switch_on(app: &Handle, now: Instant) -> Tree {
    if app.get(SWITCH).and_then(Attribute::flag) == Some(true) {
        return Tree::Theirs;
    }
    match app.set(SWITCH, Attribute::Flag(true)) {
        true => Tree::Ours,
        false => Tree::Refused(now),
    }
}

/// Only in the very processes it was switched on in.
fn switch_off(ours: &[Process], desk: &dyn Desk, app_of: impl Fn(i32) -> Handle) {
    let running = ours.iter().filter(|ours| desk.process(ours.pid) == Some(**ours));
    for process in running {
        app_of(process.pid).set(SWITCH, Attribute::Flag(false));
    }
}

/// Process id, seconds and microseconds of its start.
type Row = [u64; 3];
const SECOND: u64 = 1_000_000;

fn save(note: &Path, ours: &[Process]) -> io::Result<()> {
    if ours.is_empty() {
        return fs::remove_file(note);
    }
    let newest = &ours[ours.len().saturating_sub(NOTED)..];
    let row = |ours: &Process| [ours.pid as u64, ours.started / SECOND, ours.started % SECOND];
    let rows: Vec<Row> = newest.iter().map(row).collect();
    // Whoever reads it finds the old note or the new one, never half of one.
    let draft = note.with_extension("new");
    fs::write(&draft, serde_json::to_vec(&rows)?)?;
    fs::rename(&draft, note)
}

fn load(note: &Path) -> Vec<Process> {
    let read = fs::read(note).ok();
    let rows: Option<Vec<Row>> = read.and_then(|read| serde_json::from_slice(&read).ok());
    let process = |[pid, seconds, micros]: Row| {
        let pid = pid.try_into().ok()?;
        let started = seconds.checked_mul(SECOND)?.checked_add(micros)?;
        Some(Process { pid, started })
    };
    rows.unwrap_or_default().into_iter().filter_map(process).collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_system::testing::{FakeDesk, FakeElement};

    use super::*;

    const CHROME: i32 = 7;
    const NOTES: i32 = 8;
    const ON: &str = "AXManualAccessibility = true";
    const OFF: &str = "AXManualAccessibility = false";

    fn app(pid: i32) -> Arc<FakeElement> {
        FakeElement::new("AXApplication").of(pid).taking(&[SWITCH])
    }

    fn desk() -> FakeDesk {
        let desk = FakeDesk::new();
        desk.open_app(CHROME, "Chrome", "com.google.Chrome");
        desk.open_app(NOTES, "Notes", "com.apple.Notes");
        desk
    }

    fn opened() -> Trees {
        let mut trees = Trees::new();
        trees.open(None);
        trees
    }

    fn show(trees: &mut Trees, desk: &FakeDesk, app: &Arc<FakeElement>, insist: bool, now: Instant) {
        let app: Handle = app.clone();
        trees.show(&app, insist, desk, now);
    }

    #[test]
    fn browsers_and_electron_apps_hide_their_pages() {
        let bundles = tempfile::tempdir().unwrap();
        let app = |bundle: &str| App {
            pid: 1,
            name: "App".into(),
            bundle: Some(bundle.into()),
            path: Some(bundles.path().join(bundle)),
            program: None,
            in_dock: true,
        };
        assert!(BROWSERS.iter().all(|bundle| hides_its_pages(&app(bundle))));
        for other in ["com.apple.Safari", "org.mozilla.firefox", "com.apple.TextEdit"] {
            assert!(!hides_its_pages(&app(other)), "{other}");
        }
        let slack = app("com.tinyspeck.slackmacgap");
        assert!(!hides_its_pages(&slack));
        let electron = "com.tinyspeck.slackmacgap/Contents/Frameworks/Electron Framework.framework";
        fs::create_dir_all(bundles.path().join(electron)).unwrap();
        assert!(hides_its_pages(&slack));
    }

    #[test]
    fn a_browser_is_asked_once_and_put_back_at_the_end() {
        let (desk, chrome, notes, now) = (desk(), app(CHROME), app(NOTES), Instant::now());
        let mut trees = opened();
        for _ in 0..3 {
            show(&mut trees, &desk, &chrome, false, now);
            show(&mut trees, &desk, &notes, false, now);
        }
        assert_eq!((chrome.done(), notes.done()), (vec![ON.to_string()], vec![]));
        let handle = |pid| if pid == CHROME { chrome.clone() } else { notes.clone() } as Handle;
        trees.close(&desk, handle);
        assert_eq!((chrome.done(), notes.done()), (vec![ON.into(), OFF.into()], vec![]));

        show(&mut trees, &desk, &chrome, true, now);
        assert_eq!(
            chrome.done().len(),
            2,
            "nobody looks any more, so nobody would put it back"
        );
    }

    #[test]
    fn what_was_on_before_is_not_ours_to_switch_off() {
        let (desk, now) = (desk(), Instant::now());
        let chrome = app(CHROME).with(SWITCH, Attribute::Flag(true));
        let mut trees = opened();
        show(&mut trees, &desk, &chrome, false, now);
        trees.close(&desk, |_| chrome.clone());
        assert!(chrome.done().is_empty());
    }

    #[test]
    fn an_app_that_refused_is_asked_again_later() {
        let (desk, start) = (desk(), Instant::now());
        let deaf = FakeElement::new("AXApplication").of(CHROME);
        let mut trees = opened();
        show(&mut trees, &desk, &deaf, false, start);
        let reads = deaf.reads();
        show(&mut trees, &desk, &deaf, false, start + Duration::from_secs(1));
        assert_eq!(deaf.reads(), reads, "not for every picture");
        let hears = deaf.taking(&[SWITCH]);
        show(&mut trees, &desk, &hears, false, start + RETRY);
        show(&mut trees, &desk, &hears, false, start + RETRY * 9);
        assert_eq!(hears.done(), [ON]);
    }

    #[test]
    fn any_app_whose_page_shows_nothing_can_be_asked() {
        let (desk, notes, now) = (desk(), app(NOTES), Instant::now());
        let mut trees = opened();
        show(&mut trees, &desk, &notes, false, now);
        assert!(notes.done().is_empty());
        show(&mut trees, &desk, &notes, true, now);
        assert_eq!(notes.done(), [ON]);
    }

    #[test]
    fn one_that_ends_takes_nothing_from_one_that_still_looks() {
        let (desk, chrome, now) = (desk(), app(CHROME), Instant::now());
        let mut trees = opened();
        show(&mut trees, &desk, &chrome, false, now);
        trees.open(None);
        trees.close(&desk, |_| chrome.clone());
        assert_eq!(chrome.done(), [ON]);
        trees.close(&desk, |_| chrome.clone());
        assert_eq!(chrome.done(), [ON, OFF]);
    }

    #[test]
    fn a_crash_is_undone_only_in_the_same_processes() {
        let (desk, chrome, now) = (desk(), app(CHROME), Instant::now());
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("switched.json");
        let mut trees = Trees::new();
        trees.open(Some(note.clone()));
        show(&mut trees, &desk, &chrome, false, now);
        drop(trees); // crashed: nobody closed it
        assert_eq!(fs::read_to_string(&note).unwrap(), "[[7,0,1]]");

        let asked = |processes: &[Process]| {
            save(&note, processes).unwrap();
            let app = app(CHROME);
            undo_a_crash(&note, &desk, |_| app.clone());
            assert!(!note.exists(), "it is done");
            app.done()
        };
        let of = |pid, started| Process { pid, started };
        assert_eq!(asked(&[of(CHROME, 1)]), [OFF]);
        assert!(
            asked(&[of(CHROME, 9), of(99, 1)]).is_empty(),
            "another run of it, and one that is gone"
        );
        fs::write(&note, "not json").unwrap();
        assert!(load(&note).is_empty());
    }

    #[test]
    fn the_note_goes_when_everything_is_put_back() {
        let (desk, chrome, now) = (desk(), app(CHROME), Instant::now());
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("switched.json");
        let mut trees = Trees::new();
        trees.open(Some(note.clone()));
        show(&mut trees, &desk, &chrome, false, now);
        assert!(note.exists());
        trees.close(&desk, |_| chrome.clone());
        assert!(!note.exists());
    }

    #[test]
    fn the_note_keeps_the_newest_ones() {
        let folder = tempfile::tempdir().unwrap();
        let note = folder.path().join("switched.json");
        let process = |pid| Process {
            pid,
            started: 1_700_000_000_000_042,
        };
        let many: Vec<_> = (700..800).map(process).collect();
        save(&note, &many).unwrap();
        assert_eq!(load(&note), many[100 - NOTED..]);
    }
}
