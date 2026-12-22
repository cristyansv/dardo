//! What the user sees, and what somebody has to find out for it first.

use freefall_app::View;

use crate::own::Own;
use crate::page::Page;
use crate::pages::first_steps::{self, Step};
use crate::pages::{history, menu_box, settings};

/// A page that the user looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    Box,
    Settings,
    History,
    Step(Step),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// Which models work now.
    Models,
    /// What macOS allows. It changes while they look, and nobody tells.
    Permissions,
    /// What macOS changes the language of the keyboard with.
    Keyboard,
    Apps,
    Microphones,
    /// Whether the app opens when they log in.
    Login,
}

/// What is in it, as values.
pub enum Content {
    Box(Page),
    Settings(Page),
    History {
        search: Page,
        /// And which of them they look at.
        tasks: (Page, Option<usize>),
        task: Page,
    },
    Step {
        page: Page,
        /// The way on.
        foot: Page,
    },
}

impl Shown {
    pub fn content(self, view: &View, own: &Own) -> Content {
        match self {
            Shown::Box => Content::Box(menu_box::page(view, own)),
            Shown::Settings => Content::Settings(settings::page(view, own)),
            Shown::History => Content::History {
                search: history::search(own),
                tasks: history::tasks(view, own),
                task: history::task(view, own),
            },
            Shown::Step(_) => Content::Step {
                page: first_steps::page(view, own),
                foot: first_steps::foot(view, own),
            },
        }
    }

    pub fn needs(self) -> &'static [Need] {
        match self {
            Shown::Box | Shown::Step(Step::Try) => &[Need::Keyboard],
            Shown::Settings => &[Need::Login, Need::Keyboard, Need::Microphones],
            Shown::Step(Step::Agent) => &[Need::Models],
            Shown::Step(Step::Sharing) => &[Need::Apps],
            Shown::Step(Step::Permissions) => &[Need::Permissions],
            Shown::History | Shown::Step(Step::Voice) => &[],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_shows_it_finds_it_out() {
        let who = |need: Need| {
            let steps = Step::ALL.map(Shown::Step);
            let all = [Shown::Box, Shown::Settings].into_iter().chain(steps);
            all.filter(move |shown| shown.needs().contains(&need))
                .collect::<Vec<_>>()
        };
        assert_eq!(who(Need::Models), [Shown::Step(Step::Agent)]);
        assert_eq!(who(Need::Permissions), [Shown::Step(Step::Permissions)]);
        assert_eq!(
            who(Need::Keyboard),
            [Shown::Box, Shown::Settings, Shown::Step(Step::Try)]
        );
        assert_eq!(who(Need::Apps), [Shown::Step(Step::Sharing)]);
        assert_eq!(who(Need::Microphones), [Shown::Settings]);
        assert_eq!(who(Need::Login), [Shown::Settings]);
    }
}
