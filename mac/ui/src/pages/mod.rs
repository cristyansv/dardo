//! One pure function for each page: what the app says and what only the
//! windows know, as rows.

use freefall_app::{Step, TalkKey, View};
use freefall_protocol::Mode;

use crate::own::{Own, Window};
use crate::page::{Mark, Row, bare, button, entry, sentence};

pub mod first_steps;
pub mod history;
pub mod how;
pub mod menu_box;
pub mod my_words;
pub mod settings;
mod tokens;
mod version;

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::DryRun => "Dry run",
        Mode::Background => "Background",
        Mode::Guide => "Guide",
        Mode::Drive => "Drive",
    }
}

/// `Err`: why it does not work, and what puts that right.
fn talk_keys(view: &View, own: &Own) -> Result<TalkKey, Vec<Row>> {
    let talk = view.settings.talk_key();
    let Some(why) = own.keyboard.trouble(&talk) else {
        return Ok(talk);
    };
    let change = button("Change it", |own| own.open(Window::Settings));
    Err(vec![sentence(why), bare(change)])
}

/// What the agent did.
fn step(step: &Step) -> Row {
    let mark = if step.ok { Mark::Done } else { Mark::Failed };
    entry(&step.text).marked(mark)
}

fn capital(words: &str) -> String {
    let mut letters = words.chars();
    let first = letters.next().map(|first| first.to_uppercase().to_string());
    first.unwrap_or_default() + letters.as_str()
}
