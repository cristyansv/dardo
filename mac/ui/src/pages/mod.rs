//! One pure function for each page: what the app says and what only the
//! windows know, as rows.

use freefall_app::{Shortcut, Step, View};
use freefall_protocol::Mode;

use crate::clock::took;
use crate::own::{Own, Window};
use crate::page::{Mark, Row, bare, button, entry, sentence};

pub mod first_steps;
pub mod history;
pub mod menu_box;
pub mod settings;

/// Of all of the program: its one number.
const VERSION: &str = env!("CARGO_PKG_VERSION");

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::DryRun => "Dry run",
        Mode::Background => "Background",
        Mode::Guide => "Guide",
        Mode::Drive => "Drive",
    }
}

/// `Err`: why it does not work, and what puts that right.
fn talk_keys(view: &View, own: &Own) -> Result<Shortcut, Vec<Row>> {
    let talk = view.settings.talk_shortcut(&own.keyboard.changes);
    let Some(why) = own.keyboard.trouble(&talk) else {
        return Ok(talk);
    };
    let change = button("Change it", |own| own.open(Window::Settings));
    Err(vec![sentence(why), bare(change)])
}

/// What the agent did, and how long it took.
fn step(step: &Step) -> Row {
    let mark = if step.ok { Mark::Done } else { Mark::Failed };
    let seconds = step.took.iter().sum::<f64>() / 1000.0;
    let note = if seconds > 0.0 { took(seconds) } else { String::new() };
    entry(&step.text).marked(mark).noted(note)
}

fn capital(words: &str) -> String {
    let mut letters = words.chars();
    let first = letters.next().map(|first| first.to_uppercase().to_string());
    first.unwrap_or_default() + letters.as_str()
}
