//! All the windows. Each is made the first time it opens, and is there until
//! the app ends.

use std::cell::OnceCell;

use objc2::MainThreadMarker;

use crate::draw::Act;
use crate::own::Window;
use crate::pages::first_steps::Step;
use crate::shell::{CommandBox, FirstSteps, Frame, History, Moved, Settings};
use crate::shown::{Content, Shown};

pub struct Windows {
    act: Act,
    moved: Moved,
    mtm: MainThreadMarker,
    pub command_box: CommandBox,
    settings: OnceCell<Settings>,
    history: OnceCell<History>,
    first_steps: OnceCell<FirstSteps>,
}

impl Windows {
    pub fn new(act: Act, moved: Moved, mtm: MainThreadMarker) -> Windows {
        Windows {
            command_box: CommandBox::new(&act, moved.clone(), mtm),
            settings: OnceCell::new(),
            history: OnceCell::new(),
            first_steps: OnceCell::new(),
            act,
            moved,
            mtm,
        }
    }

    /// `step`: which of the first steps they are at.
    pub fn shown(&self, step: Step) -> Vec<Shown> {
        let settings = self.settings.get().filter(|settings| settings.frame.is_open());
        let history = self.history.get().filter(|history| history.frame.is_open());
        let steps = self.first_steps.get().filter(|steps| steps.frame.is_open());
        let all = [
            self.command_box.is_open().then_some(Shown::Box),
            settings.map(|settings| Shown::Pane(settings.pane())),
            history.map(|_| Shown::History),
            steps.map(|_| Shown::Step(step)),
        ];
        all.into_iter().flatten().collect()
    }

    pub fn show(&self, content: Content, is_news: bool) {
        match content {
            Content::Box(page) => self.command_box.show(page, is_news),
            Content::Pane(page) => self.settings().show(page, is_news),
            Content::History { search, tasks, task } => self.history().show(search, tasks, task, is_news),
            Content::Step { page, foot } => self.first_steps().show(page, foot, is_news),
        }
    }

    pub fn frame(&self, window: Window) -> &Frame {
        match window {
            Window::Settings(pane) => {
                self.settings().turn_to(pane);
                &self.settings().frame
            }
            Window::History => &self.history().frame,
            Window::FirstSteps | Window::Sharing => &self.first_steps().frame,
        }
    }

    fn settings(&self) -> &Settings {
        self.settings
            .get_or_init(|| Settings::new(&self.act, self.moved.clone(), self.mtm))
    }

    fn history(&self) -> &History {
        self.history
            .get_or_init(|| History::new(&self.act, self.moved.clone(), self.mtm))
    }

    fn first_steps(&self) -> &FirstSteps {
        self.first_steps
            .get_or_init(|| FirstSteps::new(&self.act, self.moved.clone(), self.mtm))
    }
}
