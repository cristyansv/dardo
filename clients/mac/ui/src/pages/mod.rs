//! One pure function for each page: what the app says and what only the
//! windows know, as rows.

use freefall_app::{Step, View};
use freefall_protocol::Mode;

use crate::clock::took;
use crate::own::{Own, Window};
use crate::page::{Control, Mark, Row, bare, button, entry, label, link};
use settings::Pane;

pub mod command_box;
pub mod first_steps;
pub mod history;
mod permissions;
mod providers;
pub mod settings;
mod sight;
mod speech;

/// In the order of how much it does by itself.
const MODES: [Mode; 4] = [Mode::DryRun, Mode::Background, Mode::Guide, Mode::Drive];

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::DryRun => "Dry run",
        Mode::Background => "Background",
        Mode::Guide => "Guide",
        Mode::Drive => "Drive",
    }
}

/// The shortcut to talk, or what is wrong with it.
fn how_to_talk(view: &View, own: &Own) -> Vec<Row> {
    let talk = view.settings.talk_shortcut(&own.keyboard.changes);
    let Some(why) = own.keyboard.trouble(&talk) else {
        return vec![label(format!("Hold {talk} to talk from any app"))];
    };
    let change = link("Change it", |own| own.open(Window::Settings(Pane::Shortcuts)));
    vec![label(why).wrapped(), bare(change)]
}

/// For what cannot be undone: the button asks in its own place.
fn after_a_question(own: &Own, title: &str, name: String, press: impl Fn(&mut Own) + 'static) -> Vec<Control> {
    if own.sure.as_ref() != Some(&name) {
        let ask = {
            let name = name.clone();
            move |own: &mut Own| own.sure = Some(name.clone())
        };
        return vec![button(title, ask).named(name)];
    }
    let keep = button("Keep", |own| own.sure = None);
    let sure = button(format!("Yes, {}", title.to_lowercase()), move |own| {
        own.sure = None;
        press(own);
    });
    vec![keep, sure]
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

/// "one", "one and two", "one, two and three".
fn list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}
