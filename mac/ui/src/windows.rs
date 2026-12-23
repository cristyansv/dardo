//! All the windows. Each is made the first time it opens, and is there until
//! the app ends.

use std::cell::OnceCell;

use freefall_stage::brand::NAME;
use objc2::MainThreadMarker;

use crate::draw::Act;
use crate::own::Window;
use crate::shell::{Frame, History, MenuBox, Moved, OnePage};
use crate::shown::{Content, Shown};

pub struct Windows {
    act: Act,
    moved: Moved,
    mtm: MainThreadMarker,
    pub menu_box: MenuBox,
    settings: OnceCell<OnePage>,
    my_words: OnceCell<OnePage>,
    history: OnceCell<History>,
    first_steps: OnceCell<OnePage>,
}

impl Windows {
    pub fn new(act: Act, moved: Moved, mtm: MainThreadMarker) -> Windows {
        Windows {
            menu_box: MenuBox::new(&act, moved.clone(), mtm),
            settings: OnceCell::new(),
            my_words: OnceCell::new(),
            history: OnceCell::new(),
            first_steps: OnceCell::new(),
            act,
            moved,
            mtm,
        }
    }

    pub fn shown(&self) -> Vec<Shown> {
        let settings = self.settings.get().filter(|settings| settings.frame.is_open());
        let my_words = self.my_words.get().filter(|words| words.frame.is_open());
        let history = self.history.get().filter(|history| history.frame.is_open());
        let steps = self.first_steps.get().filter(|steps| steps.frame.is_open());
        let all = [
            self.menu_box.is_open().then_some(Shown::Box),
            settings.map(|_| Shown::Settings),
            my_words.map(|_| Shown::MyWords),
            history.map(|_| Shown::History),
            steps.map(|_| Shown::FirstSteps),
        ];
        all.into_iter().flatten().collect()
    }

    pub fn show(&self, content: Content, is_news: bool) {
        match content {
            Content::Box(page) => self.menu_box.show(page, is_news),
            Content::Settings(page) => self.settings().show(page, is_news),
            Content::MyWords(page) => self.my_words().show(page, is_news),
            Content::History {
                search,
                orders,
                forget,
                order,
            } => self.history().show([search, forget, order], orders, is_news),
            Content::FirstSteps(page) => self.first_steps().show(page, is_news),
        }
    }

    /// It comes to the front, with what it shows in its place.
    pub fn reveal(&self, window: Window) {
        if window == Window::History {
            self.history().reveal();
        }
    }

    pub fn frame(&self, window: Window) -> &Frame {
        match window {
            Window::Settings => &self.settings().frame,
            Window::MyWords => &self.my_words().frame,
            Window::History => &self.history().frame,
            Window::FirstSteps => &self.first_steps().frame,
        }
    }

    fn settings(&self) -> &OnePage {
        self.settings.get_or_init(|| self.one_page("Settings", 500.0))
    }

    fn my_words(&self) -> &OnePage {
        self.my_words.get_or_init(|| self.one_page("My words", 380.0))
    }

    fn history(&self) -> &History {
        self.history
            .get_or_init(|| History::new(&self.act, self.moved.clone(), self.mtm))
    }

    fn first_steps(&self) -> &OnePage {
        self.first_steps.get_or_init(|| self.one_page(NAME, 548.0))
    }

    fn one_page(&self, title: &str, width: f64) -> OnePage {
        OnePage::new(title, width, &self.act, self.moved.clone(), self.mtm)
    }
}
