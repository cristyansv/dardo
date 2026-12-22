//! What only the windows know, and what the user has just asked them for.

use freefall_app::{Settings, Shortcut, View, Wish};
use freefall_voice::{Input, login_item};

use crate::clock::Clock;
use crate::pages::first_steps;
use crate::shortcuts::{Key, Keyboard};

/// The place of its key, as macOS numbers them.
pub const ESC: u16 = 53;

/// Everything a control can change by itself.
pub struct Own {
    pub clock: Clock,
    pub keyboard: Keyboard,
    pub login: Login,
    pub microphones: Vec<Input>,

    /// What they look for in the history.
    pub search: String,
    /// The task they look at there, by when it began.
    pub task: Option<f64>,
    /// It asks them there whether to delete it all.
    pub forgets: bool,

    /// The next keys they press are the ones to talk.
    pub is_recording: bool,
    /// Why the last ones cannot be.
    pub refusal: Option<String>,

    /// The app could do nothing without the first steps when it spoke last.
    pub was_needed: bool,
    /// And it wanted to know where the icon is.
    pub was_sought: bool,
    /// What the app knows of the talk keys.
    pub talk_keys: Option<Result<Shortcut, String>>,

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
    /// A page of the web, in their browser.
    Browse(String),
    OpenAtLogin(bool),
    Close(Window),
    /// The app hears where the icon is.
    Icon,
    /// Quit, and come back.
    Restart,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    Settings,
    History,
    FirstSteps,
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
            login: Login {
                state: login_item::State::Off,
                trouble: None,
            },
            microphones: vec![],
            search: String::new(),
            task: None,
            forgets: false,
            is_recording: false,
            refusal: None,
            was_needed: false,
            was_sought: false,
            talk_keys: None,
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

    /// The app says elsewhere too which they are, or why they do not work.
    pub fn look_at_the_talk_keys(&mut self, settings: &Settings) {
        let keys = settings.talk_shortcut(&self.keyboard.changes);
        let keys = self.keyboard.trouble(&keys).map_or(Ok(keys), Err);
        if self.talk_keys.as_ref() != Some(&keys) {
            self.talk_keys = Some(keys.clone());
            self.wish(Wish::TalkKeys(keys));
        }
    }

    /// Esc leaves the ones to talk as they were, and after keys that cannot be
    /// it waits for others.
    pub fn pressed(&mut self, keys: Shortcut, settings: &Settings) {
        if !self.is_recording {
            return;
        }
        if keys.code == ESC && keys.modifiers.is_empty() {
            return self.record(false);
        }
        let others = [Key::Open, Key::Stop];
        let others = others.map(|other| other.shortcut(settings, &self.keyboard));
        let others: Vec<_> = others.into_iter().flatten().collect();
        self.refusal = keys.refusal(&others);
        if self.refusal.is_none() {
            self.is_recording = false;
            self.change(move |settings| settings.talk = Some(keys));
        }
    }

    pub fn record(&mut self, on: bool) {
        self.is_recording = on;
        self.refusal = None;
    }

    /// They see something else now: what a page waited for does not come.
    pub fn turn_away(&mut self) {
        self.record(false);
        self.forgets = false;
    }

    /// What cannot wait for the user to look for it opens by itself, and goes
    /// once it is done.
    pub fn hear(&mut self, view: &View) {
        let is_needed = first_steps::is_needed(view);
        match (std::mem::replace(&mut self.was_needed, is_needed), is_needed) {
            (false, true) => self.open(Window::FirstSteps),
            (true, false) => self.todo.push(Todo::Close(Window::FirstSteps)),
            _ => {}
        }
        if !std::mem::replace(&mut self.was_sought, view.seeks_icon) && view.seeks_icon {
            self.todo.push(Todo::Icon);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::samples::{installed, ready};

    #[test]
    fn the_first_steps_open_by_themselves_once_and_go_once_they_are_done() {
        let mut own = Own::default();
        let mut comes_of = |view: &View| {
            own.hear(view);
            std::mem::take(&mut own.todo)
        };
        let nobody_knows_who_gets_it = View {
            sharing: None,
            ..installed()
        };
        assert!(comes_of(&nobody_knows_who_gets_it).is_empty());
        assert!(matches!(comes_of(&installed())[..], [Todo::Open(Window::FirstSteps)]));
        assert!(comes_of(&installed()).is_empty(), "they closed them");
        assert!(matches!(comes_of(&ready())[..], [Todo::Close(Window::FirstSteps)]));
        assert!(comes_of(&ready()).is_empty(), "they may read them again");
        let somebody_new_gets_it = View { asks: true, ..ready() };
        assert!(matches!(
            comes_of(&somebody_new_gets_it)[..],
            [Todo::Open(Window::FirstSteps)]
        ));
    }

    #[test]
    fn the_app_hears_once_where_the_icon_is_each_time_it_asks() {
        let mut own = Own::default();
        let mut comes_of = |seeks_icon: bool| {
            let view = View { seeks_icon, ..ready() };
            own.hear(&view);
            std::mem::take(&mut own.todo)
        };
        for _ in 0..2 {
            assert!(comes_of(false).is_empty());
            assert!(matches!(comes_of(true)[..], [Todo::Icon]));
            assert!(comes_of(true).is_empty());
        }
    }

    #[test]
    fn the_app_hears_once_which_the_talk_keys_are_or_why_they_do_not_work() {
        let mut own = Own::default();
        let settings = Settings::default();
        own.look_at_the_talk_keys(&settings);
        own.look_at_the_talk_keys(&settings);
        assert!(matches!(&own.wishes()[..], [Wish::TalkKeys(Ok(keys))] if *keys == Shortcut::talk()));
        own.keyboard.taken = vec![Shortcut::talk()];
        own.look_at_the_talk_keys(&settings);
        assert!(matches!(&own.wishes()[..], [Wish::TalkKeys(Err(why))] if why.starts_with("Another app uses ⌃Space")));
    }
}
