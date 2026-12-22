//! What only the windows know, and what the user has just asked them for.

use freefall_app::{Settings, Shortcut, View, Wish};
use freefall_voice::{Input, Voice, login_item};

use crate::clock::Clock;
use crate::pages::first_steps::Step;
use crate::pages::settings::Pane;
use crate::report::Machine;
use crate::shortcuts::{Key, Keyboard};
use crate::shown::Shown;

/// The place of its key, as macOS numbers them.
pub const ESC: u16 = 53;

/// Everything a control can change by itself.
pub struct Own {
    pub clock: Clock,
    pub keyboard: Keyboard,
    pub machine: Machine,
    pub login: Login,
    /// The names of the apps that run.
    pub apps: Vec<String>,
    pub microphones: Vec<Input>,
    pub voices: Vec<Voice>,
    /// What we wrote on the clipboard last.
    pub copied: String,

    /// What they are writing in the box.
    pub ask: String,
    /// They hold the button to talk.
    pub talks: bool,
    /// They chose Drive, and have to allow it first.
    pub wants_drive: bool,
    /// Which of the first steps they are at.
    pub step: Step,
    /// Only that one: somebody new would get what it sees.
    pub is_alone: bool,
    /// Whose model they want there. `None`: of whoever thinks now.
    pub whose: Option<String>,
    /// What they look for in the history.
    pub search: String,
    /// The task they look at there, by when it began.
    pub task: Option<f64>,

    /// What cannot be undone and they have to confirm, by its name.
    pub sure: Option<String>,
    /// Whose model they are writing the name of, and what there is of it.
    pub model: Option<(String, String)>,
    /// The name of the key they are pasting, and what there is of it.
    pub key: Option<(String, String)>,
    /// The speech model that is to be used as soon as it is here.
    pub speech: Option<String>,
    /// The shortcut that is the next keys they press.
    pub recording: Option<Key>,
    /// Why it cannot be the last ones.
    pub refusal: Option<String>,
    /// The app they are writing a note for, and the note.
    pub note: (String, String),

    /// The first steps have opened by themselves.
    pub is_greeted: bool,
    /// Somebody new was there when the app spoke last.
    pub was_asked: bool,
    /// What the app knows to be wrong with the talk keys.
    pub talk_trouble: Option<String>,

    /// For whoever holds the windows, in this order.
    pub todo: Vec<Todo>,
}

/// Whether the app opens when the user logs in.
pub struct Login {
    pub state: login_item::State,
    /// Why it is not as they wanted.
    pub trouble: Option<String>,
}

pub enum Todo {
    Wish(Wish),
    /// The box, or no box any more.
    Toggle,
    Open(Window),
    Copy(String),
    /// Write the answer into the app the user comes from.
    Insert,
    OpenAtLogin(bool),
    /// The window with the first steps.
    CloseSteps,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    Settings(Pane),
    History,
    FirstSteps,
    /// Only who gets what, for the user to agree.
    Sharing,
}

impl Default for Own {
    fn default() -> Own {
        Own {
            clock: Clock {
                now: 0.0,
                offset: |_| 0.0,
                is_twelve_hours: false,
            },
            keyboard: Keyboard::default(),
            machine: Machine::default(),
            login: Login {
                state: login_item::State::Off,
                trouble: None,
            },
            apps: vec![],
            microphones: vec![],
            voices: vec![],
            copied: String::new(),
            ask: String::new(),
            talks: false,
            wants_drive: false,
            step: Step::Agent,
            is_alone: false,
            whose: None,
            search: String::new(),
            task: None,
            sure: None,
            model: None,
            key: None,
            speech: None,
            recording: None,
            refusal: None,
            note: Default::default(),
            is_greeted: false,
            was_asked: false,
            talk_trouble: None,
            todo: vec![],
        }
    }
}

impl Own {
    pub fn wish(&mut self, wish: Wish) {
        self.todo.push(Todo::Wish(wish));
    }

    pub fn change(&mut self, change: impl FnOnce(&mut Settings) + Send + 'static) {
        self.wish(Wish::Change(Box::new(change)));
    }

    pub fn open(&mut self, window: Window) {
        self.todo.push(Todo::Open(window));
    }

    pub fn copy(&mut self, text: String) {
        self.todo.push(Todo::Copy(text));
    }

    pub fn talk(&mut self, is_down: bool) {
        self.talks = is_down;
        self.wish(Wish::Talk(is_down));
    }

    /// The box closes, and nobody would hear that the button goes up.
    pub fn let_go(&mut self) {
        if self.talks {
            self.talk(false);
        }
    }

    /// Where the steps begin. `are_open`: the user sees them already, and is
    /// somewhere in them.
    pub fn begin(&mut self, window: Window, view: &View, are_open: bool) {
        let goes_on = are_open && !self.is_alone;
        match window {
            Window::Sharing => {
                self.step = Step::Sharing;
                self.is_alone = !goes_on;
            }
            Window::FirstSteps if !goes_on => {
                self.is_alone = false;
                self.whose = None;
                self.step = if view.settings.welcomed {
                    Step::Agent
                } else {
                    Step::first(view)
                };
            }
            _ => {}
        }
    }

    /// What they had not finished is over with the page it was on. The box
    /// comes and goes over the others.
    pub fn look_elsewhere(&mut self, before: &[Shown], now: &[Shown]) {
        // The next keys are for that.
        self.record(None);
        if before.iter().any(|shown| *shown != Shown::Box && !now.contains(shown)) {
            self.sure = None;
            self.model = None;
            self.key = None;
        }
    }

    /// The app says elsewhere too why they do not work.
    pub fn look_at_the_talk_keys(&mut self, settings: &Settings) {
        let trouble = self.keyboard.trouble(&settings.talk_shortcut(&self.keyboard.changes));
        if trouble != self.talk_trouble {
            self.talk_trouble.clone_from(&trouble);
            self.wish(Wish::TalkKeys(trouble));
        }
    }

    /// The keys that a shortcut they are changing is to have. Esc leaves it
    /// as it was, and after keys that cannot be it waits for others.
    pub fn pressed(&mut self, keys: Shortcut, settings: &Settings) {
        let Some(key) = self.recording else { return };
        if keys.code == ESC && keys.modifiers.is_empty() {
            return self.record(None);
        }
        let others = Key::ALL.into_iter().filter(|other| *other != key);
        let others: Vec<_> = others
            .filter_map(|other| other.shortcut(settings, &self.keyboard))
            .collect();
        self.refusal = keys.refusal(&others);
        if self.refusal.is_none() {
            self.recording = None;
            self.change(move |settings| key.set(Some(keys), settings));
        }
    }

    pub fn record(&mut self, key: Option<Key>) {
        self.recording = key;
        self.refusal = None;
    }

    /// Lets go of what the app has taken care of, and opens what cannot wait
    /// for the user to look for it.
    pub fn hear(&mut self, view: &View) {
        let was_asked = std::mem::replace(&mut self.was_asked, view.asks);
        let is_greeted = std::mem::replace(&mut self.is_greeted, true);
        match view.settings.welcomed {
            // The steps ask it too.
            false if !is_greeted => self.open(Window::FirstSteps),
            true if view.asks && !was_asked => self.open(Window::Sharing),
            _ => {}
        }
        self.wants_drive &= !view.settings.drive;
        let is_here = |spec: &mut String| view.speech.iter().any(|model| model.spec == *spec && model.is_here);
        if let Some(spec) = self.speech.take_if(is_here) {
            self.change(|settings| settings.speech = Some(spec));
        }
        let (app, note) = &mut self.note;
        if view
            .notes
            .get(app)
            .is_some_and(|notes| notes.iter().any(|taken| taken == note.trim()))
        {
            note.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    fn view(welcomed: bool, asks: bool) -> View {
        let settings = Settings {
            welcomed,
            ..Settings::default()
        };
        View {
            settings: Arc::new(settings),
            asks,
            ..View::default()
        }
    }

    fn opened(own: &mut Own, view: &View) -> Vec<Window> {
        own.hear(view);
        let window = |todo| match todo {
            Todo::Open(window) => Some(window),
            _ => None,
        };
        own.todo.drain(..).filter_map(window).collect()
    }

    #[test]
    fn the_first_steps_open_by_themselves_once() {
        let mut own = Own::default();
        assert_eq!(opened(&mut own, &view(false, true)), [Window::FirstSteps]);
        assert_eq!(opened(&mut own, &view(false, true)), [], "they closed them");
        assert_eq!(opened(&mut Own::default(), &view(true, false)), []);
    }

    #[test]
    fn whoever_is_new_is_asked_about_once() {
        let mut own = Own::default();
        assert_eq!(opened(&mut own, &view(true, false)), []);
        assert_eq!(opened(&mut own, &view(true, true)), [Window::Sharing]);
        assert_eq!(opened(&mut own, &view(true, true)), [], "not now, they said");
        assert_eq!(opened(&mut own, &view(true, false)), []);
        assert_eq!(
            opened(&mut own, &view(true, true)),
            [Window::Sharing],
            "somebody else is"
        );
    }

    #[test]
    fn the_steps_go_on_where_they_were_and_begin_again_for_whoever_did_them() {
        let mut own = Own::default();
        let mut half = view(false, true);
        Arc::make_mut(&mut half.settings).model = Some("claude-code:claude-opus-5-6".into());
        own.begin(Window::FirstSteps, &half, false);
        assert_eq!((own.step, own.is_alone), (Step::Sharing, false));
        own.begin(Window::FirstSteps, &view(true, false), false);
        assert_eq!(own.step, Step::Agent);
        own.begin(Window::Sharing, &view(true, true), false);
        assert_eq!((own.step, own.is_alone), (Step::Sharing, true));
    }

    #[test]
    fn what_was_not_finished_is_over_with_its_page() {
        let models = Shown::Pane(Pane::Models);
        let mut own = Own {
            sure: Some("Remove the key".into()),
            key: Some(("OPENAI_API_KEY".into(), "sk-".into())),
            recording: Some(Key::Stop),
            ..Own::default()
        };
        own.look_elsewhere(&[models], &[Shown::Box, models]);
        assert!(own.sure.is_some() && own.key.is_some(), "the box is over it");
        assert_eq!(own.recording, None, "what they type now is for the box");
        own.look_elsewhere(&[Shown::Box, models], &[models]);
        assert!(own.sure.is_some() && own.key.is_some());
        own.look_elsewhere(&[models], &[Shown::Pane(Pane::Voice)]);
        assert!(own.sure.is_none() && own.key.is_none());
    }

    #[test]
    fn steps_that_are_open_stay_where_the_user_is() {
        let mut own = Own {
            step: Step::Voice,
            ..Own::default()
        };
        own.begin(Window::FirstSteps, &view(false, false), true);
        assert_eq!(own.step, Step::Voice);
        own.begin(Window::Sharing, &view(false, true), true);
        assert_eq!(
            (own.step, own.is_alone),
            (Step::Sharing, false),
            "the rest of them is still there"
        );
        own.is_alone = true;
        own.begin(Window::FirstSteps, &view(true, true), true);
        assert_eq!((own.step, own.is_alone), (Step::Agent, false));
    }

    #[test]
    fn a_box_that_closes_lets_go_of_the_button_to_talk() {
        let mut own = Own::default();
        own.let_go();
        assert!(own.todo.is_empty());
        own.talk(true);
        own.let_go();
        own.let_go();
        assert!(matches!(own.wishes()[..], [Wish::Talk(true), Wish::Talk(false)]));
    }

    #[test]
    fn the_app_hears_once_why_the_talk_keys_do_not_work() {
        let mut own = Own::default();
        let settings = Settings::default();
        own.look_at_the_talk_keys(&settings);
        assert!(own.todo.is_empty(), "nobody thinks that they do not");
        own.keyboard.taken = vec![Shortcut::talk()];
        own.look_at_the_talk_keys(&settings);
        own.look_at_the_talk_keys(&settings);
        assert!(matches!(&own.wishes()[..], [Wish::TalkKeys(Some(why))] if why.starts_with("Another app uses ⌃Space")));
        own.keyboard.taken.clear();
        own.look_at_the_talk_keys(&settings);
        assert!(matches!(own.wishes()[..], [Wish::TalkKeys(None)]));
    }
}
