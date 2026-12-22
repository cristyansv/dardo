//! The panes of the settings.

use freefall_app::{Settings, View};

use crate::own::Own;
use crate::page::{Control, Page, switch};

mod about;
mod general;
mod models;
mod privacy;
mod safety;
mod shortcuts;
mod voice;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    General,
    Models,
    Safety,
    Privacy,
    Voice,
    Shortcuts,
    About,
}

impl Pane {
    pub const ALL: [Pane; 7] = [
        Pane::General,
        Pane::Models,
        Pane::Safety,
        Pane::Privacy,
        Pane::Voice,
        Pane::Shortcuts,
        Pane::About,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Pane::General => "General",
            Pane::Models => "Models",
            Pane::Safety => "Safety",
            Pane::Privacy => "Privacy",
            Pane::Voice => "Voice",
            Pane::Shortcuts => "Shortcuts",
            Pane::About => "About",
        }
    }

    /// One of Apple's.
    pub fn symbol(self) -> &'static str {
        match self {
            Pane::General => "gearshape",
            Pane::Models => "brain",
            Pane::Safety => "checkmark.shield",
            Pane::Privacy => "hand.raised",
            Pane::Voice => "waveform",
            Pane::Shortcuts => "keyboard",
            Pane::About => "info.circle",
        }
    }

    pub fn page(self, view: &View, own: &Own) -> Page {
        match self {
            Pane::General => general::page(view, own),
            Pane::Models => models::page(view, own),
            Pane::Safety => safety::page(view, own),
            Pane::Privacy => privacy::page(view, own),
            Pane::Voice => voice::page(view, own),
            Pane::Shortcuts => shortcuts::page(view, own),
            Pane::About => about::page(view, own),
        }
    }
}

/// A switch for one of the settings.
fn toggle(is_on: bool, set: fn(&mut Settings, bool)) -> Control {
    switch(is_on, move |on, own| own.change(move |settings| set(settings, on)))
}
