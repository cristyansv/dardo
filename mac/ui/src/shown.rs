//! What the user sees, and what somebody has to find out for it first.

use freefall_app::View;

use crate::own::Own;
use crate::page::Page;
use crate::pages::first_steps::{self, Step};
use crate::pages::settings::Pane;
use crate::pages::{command_box, history};

/// A page that the user looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    Box,
    Pane(Pane),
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
    Voices,
    /// Whether the app opens when they log in.
    Login,
}

/// What is in it, as values.
pub enum Content {
    Box(Page),
    Pane(Page),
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
            Shown::Box => Content::Box(command_box::page(view, own)),
            Shown::Pane(pane) => Content::Pane(pane.page(view, own)),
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
            Shown::Box | Shown::Pane(Pane::Shortcuts) | Shown::Step(Step::Try) => &[Need::Keyboard],
            Shown::Pane(Pane::General) => &[Need::Login],
            Shown::Pane(Pane::Models) | Shown::Step(Step::Agent) => &[Need::Models],
            Shown::Pane(Pane::Privacy) => &[Need::Permissions, Need::Apps],
            Shown::Pane(Pane::Voice) => &[Need::Microphones, Need::Voices],
            Shown::Step(Step::Sharing) => &[Need::Apps],
            Shown::Step(Step::Permissions) => &[Need::Permissions],
            Shown::Pane(Pane::Safety | Pane::About) | Shown::History | Shown::Step(Step::Voice) => &[],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_shows_it_finds_it_out() {
        let who = |need: Need| {
            let panes = Pane::ALL.map(Shown::Pane);
            let steps = Step::ALL.map(Shown::Step);
            let all = [Shown::Box].into_iter().chain(panes).chain(steps);
            all.filter(move |shown| shown.needs().contains(&need))
                .collect::<Vec<_>>()
        };
        assert_eq!(who(Need::Models), [Shown::Pane(Pane::Models), Shown::Step(Step::Agent)]);
        assert_eq!(
            who(Need::Permissions),
            [Shown::Pane(Pane::Privacy), Shown::Step(Step::Permissions)]
        );
        assert_eq!(
            who(Need::Keyboard),
            [Shown::Box, Shown::Pane(Pane::Shortcuts), Shown::Step(Step::Try)]
        );
        assert_eq!(
            who(Need::Apps),
            [Shown::Pane(Pane::Privacy), Shown::Step(Step::Sharing)]
        );
        assert_eq!(who(Need::Microphones), [Shown::Pane(Pane::Voice)]);
        assert_eq!(who(Need::Voices), [Shown::Pane(Pane::Voice)]);
        assert_eq!(who(Need::Login), [Shown::Pane(Pane::General)]);
    }
}
