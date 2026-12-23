//! What the user sees, and what somebody has to find out for it first.

use freefall_app::View;

use crate::own::Own;
use crate::page::Page;
use crate::pages::{first_steps, history, menu_box, my_words, settings};

/// A page that the user looks at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    Box,
    Settings,
    MyWords,
    History,
    FirstSteps,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// What macOS allows. It changes while they look, and nobody tells.
    Permissions,
    /// What macOS changes the language of the keyboard with.
    Keyboard,
    Microphones,
    /// Whether the app opens when they log in.
    Login,
    /// Whether there is a newer version.
    Version,
}

/// What is in it, as values.
pub enum Content {
    Box(Page),
    Settings(Page),
    MyWords(Page),
    History {
        search: Page,
        /// And which of them they look at.
        orders: (Page, Option<usize>),
        forget: Page,
        order: Page,
    },
    FirstSteps(Page),
}

impl Shown {
    pub fn content(self, view: &View, own: &Own) -> Content {
        match self {
            Shown::Box => Content::Box(menu_box::page(view, own)),
            Shown::Settings => Content::Settings(settings::page(view, own)),
            Shown::MyWords => Content::MyWords(my_words::page(view, own)),
            Shown::History => Content::History {
                search: history::search(own),
                orders: history::orders(view, own),
                forget: history::forget(view, own),
                order: history::order(view, own),
            },
            Shown::FirstSteps => Content::FirstSteps(first_steps::page(view)),
        }
    }

    pub fn needs(self) -> &'static [Need] {
        match self {
            Shown::Box => &[Need::Keyboard, Need::Version],
            Shown::Settings => &[Need::Login, Need::Keyboard, Need::Microphones, Need::Version],
            Shown::FirstSteps => &[Need::Permissions],
            Shown::MyWords | Shown::History => &[],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_shows_it_finds_it_out() {
        let who = |need: Need| {
            let all = [Shown::Box, Shown::Settings, Shown::History, Shown::FirstSteps];
            all.into_iter()
                .filter(move |shown| shown.needs().contains(&need))
                .collect::<Vec<_>>()
        };
        assert_eq!(who(Need::Permissions), [Shown::FirstSteps]);
        assert_eq!(who(Need::Keyboard), [Shown::Box, Shown::Settings]);
        assert_eq!(who(Need::Microphones), [Shown::Settings]);
        assert_eq!(who(Need::Login), [Shown::Settings]);
        assert_eq!(who(Need::Version), [Shown::Box, Shown::Settings]);
    }
}
