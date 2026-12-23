//! Hands that touch nothing and remember what they were told.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};

use freefall_lines::keys::Key;

use crate::frames::{Focus, Frames};
use crate::order::Refusal;
use crate::places::Place;
use crate::plan::{Event, Input, To};
use crate::poster::Poster;
use crate::workspace::{Opened, Opening, Workspace};

/// What went out. All its clones are the same one.
#[derive(Clone, Default)]
pub struct FakePoster(Arc<Mutex<Out>>);

#[derive(Default)]
struct Out {
    events: Vec<(Input, To)>,
    /// Shortcuts that menus have at other keys, and those.
    moved: HashMap<Vec<Key>, Vec<Key>>,
    /// What happens on the desk once so many went out.
    then: Option<(usize, Box<dyn FnMut() + Send>)>,
    room: Option<usize>,
}

impl FakePoster {
    fn out(&self) -> MutexGuard<'_, Out> {
        self.0.lock().unwrap()
    }

    /// Since the last time somebody asked, without the rests.
    pub fn sent(&self) -> Vec<(Input, To)> {
        std::mem::take(&mut self.out().events)
    }

    pub fn after(&self, events: usize, then: impl FnMut() + Send + 'static) {
        self.out().then = Some((events, Box::new(then)));
    }

    /// The user's keyboard has no key for a sign: menus have these keys for
    /// that shortcut.
    pub fn moves(&self, keys: &[Key], there: &[Key]) {
        self.out().moved.insert(keys.to_vec(), there.to_vec());
    }

    /// The Mac takes only so many more.
    pub fn take_only(&self, events: usize) {
        self.out().room = Some(events);
    }
}

impl Poster for FakePoster {
    fn post(&mut self, event: &Event, to: To) -> Result<(), Refusal> {
        let mut out = self.out();
        if matches!(event.input, Input::Rest(_) | Input::Taken) {
            return Ok(());
        }
        match &mut out.room {
            Some(0) => return Err(Refusal::told("no room")),
            Some(room) => *room -= 1,
            None => {}
        }
        out.events.push((event.input.clone(), to));
        if let Some((left, then)) = &mut out.then {
            *left -= 1;
            if *left == 0 {
                then();
                out.then = None;
            }
        }
        Ok(())
    }

    fn in_menus(&self, keys: &[Key]) -> Option<Vec<Key>> {
        self.out().moved.get(keys).cloned()
    }
}

/// Knows the places it was told. All its clones are the same one.
#[derive(Clone, Default)]
pub struct FakeWorkspace(Arc<Mutex<Inside>>);

#[derive(Default)]
struct Inside {
    places: HashMap<String, Place>,
    browsers: Vec<PathBuf>,
    opener: Option<Opened>,
    /// What happens on the desk when something opens.
    then: Option<Box<dyn FnMut() + Send>>,
    is_silent: bool,
    /// Whoever asked still waits for these.
    unanswered: Vec<Sender<Option<Opened>>>,
    opened: Vec<(Opening, bool)>,
    copied: Vec<Vec<u8>>,
}

impl FakeWorkspace {
    fn inside(&self) -> MutexGuard<'_, Inside> {
        self.0.lock().unwrap()
    }

    pub fn knows(&self, name: &str, place: Place) {
        self.inside().places.insert(name.into(), place);
    }

    pub fn browses_with(&self, app: impl Into<PathBuf>) {
        self.inside().browsers.push(app.into());
    }

    /// The process that whatever opens next opens in. Without one it fails.
    pub fn opens_in(&self, pid: i32, name: &str) {
        self.opens(Opened {
            pid,
            name: name.into(),
            in_dock: true,
        });
    }

    pub fn opens(&self, opener: Opened) {
        self.inside().opener = Some(opener);
    }

    pub fn then(&self, then: impl FnMut() + Send + 'static) {
        self.inside().then = Some(Box::new(then));
    }

    /// The Mac does not say whether anything opens.
    pub fn say_nothing(&self) {
        self.inside().is_silent = true;
    }

    /// Since the last time somebody asked, and whether it came to the front.
    pub fn opened(&self) -> Vec<(Opening, bool)> {
        std::mem::take(&mut self.inside().opened)
    }

    pub fn copied(&self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.inside().copied)
    }
}

impl Workspace for FakeWorkspace {
    fn find(&self, name: &str) -> Option<Place> {
        self.inside().places.get(&name.to_lowercase()).cloned()
    }

    fn like(&self, name: &str) -> Vec<String> {
        let inside = self.inside();
        let names = inside
            .places
            .keys()
            .filter(|known| known.contains(&name.to_lowercase()));
        let mut names: Vec<String> = names.cloned().collect();
        names.sort();
        names
    }

    fn bundle_id(&self, _: &Path) -> Option<String> {
        None
    }

    fn is_browser(&self, app: &Path) -> bool {
        self.inside().browsers.iter().any(|browser| browser == app)
    }

    fn open(&self, what: &Opening, front: bool) -> Result<Receiver<Option<Opened>>, Refusal> {
        let mut inside = self.inside();
        inside.opened.push((what.clone(), front));
        if let Some(then) = &mut inside.then {
            then();
        }
        let (told, opened) = channel();
        if inside.is_silent {
            inside.unanswered.push(told);
        } else {
            let _ = told.send(inside.opener.clone());
        }
        Ok(opened)
    }

    fn copy(&self, png: &[u8]) -> bool {
        self.inside().copied.push(png.to_vec());
        true
    }
}

/// Freefall's own windows. They are where a test puts them on its desk. All its
/// clones are the same one.
#[derive(Clone, Default)]
pub struct FakeFrames(Arc<Mutex<Ours>>);

#[derive(Default)]
struct Ours {
    focus: Option<Focus>,
    /// What happens on the desk when they step aside.
    then: Option<Box<dyn FnMut() + Send>>,
    stepped: usize,
}

impl FakeFrames {
    fn ours(&self) -> MutexGuard<'_, Ours> {
        self.0.lock().unwrap()
    }

    /// What of them has the keys. By default nothing.
    pub fn have(&self, focus: Focus) {
        self.ours().focus = Some(focus);
    }

    pub fn then(&self, then: impl FnMut() + Send + 'static) {
        self.ours().then = Some(Box::new(then));
    }

    /// How often they were told to step aside, since the last time somebody
    /// asked.
    pub fn stepped(&self) -> usize {
        std::mem::take(&mut self.ours().stepped)
    }
}

impl Frames for FakeFrames {
    fn focus(&self) -> Focus {
        self.ours().focus.unwrap_or(Focus::Nothing)
    }

    fn step_aside(&self) {
        let mut ours = self.ours();
        ours.stepped += 1;
        if let Some(then) = &mut ours.then {
            then();
        }
    }
}
