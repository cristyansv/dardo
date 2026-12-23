//! One pure function for each page: what the app says and what only the
//! windows know, as rows.

use freefall_app::{TalkKey, View};

use crate::own::{Own, Window};
use crate::page::{Row, bare, button, label, sentence};

pub mod first_steps;
pub mod history;
pub mod how;
pub mod menu_box;
pub mod my_words;
mod order;
pub mod settings;
mod tokens;
mod version;

/// `Err`: why it does not work, and what puts that right.
fn talk_keys(view: &View, own: &Own) -> Result<TalkKey, Vec<Row>> {
    let talk = view.settings.talk_key();
    let Some(why) = own.keyboard.trouble(&talk) else {
        return Ok(talk);
    };
    let change = button("Change it", |own| own.open(Window::Settings));
    Err(vec![sentence(why), bare(change)])
}

/// The note is small, under the row that it is about.
fn with_a_note(row: Row, note: Option<String>) -> Vec<Row> {
    let note = note.map(|note| label(note).wrapped().close());
    [Some(row), note].into_iter().flatten().collect()
}

fn capital(words: &str) -> String {
    let mut letters = words.chars();
    let first = letters.next().map(|first| first.to_uppercase().to_string());
    first.unwrap_or_default() + letters.as_str()
}
