//! The words of their own that it knows, such as names.

use freefall_app::View;

use crate::own::Own;
use crate::page::{Page, bare, button, field, line, title};

const ADD: &str = "Add a word";

pub fn page(view: &View, own: &Own) -> Page {
    let typed = |text, own: &mut Own| own.new_word = text;
    let new = field(&own.new_word, ADD, typed, |own| {
        let word = std::mem::take(&mut own.new_word);
        own.change(move |settings| settings.words.push(word));
    });
    let mut rows = vec![title("My words"), bare(new.named(ADD))];
    // They see the new one come.
    rows.extend(view.settings.words.iter().rev().map(|word| {
        let gone = word.clone();
        let remove = button("✕", move |own| {
            let gone = gone.clone();
            own.change(move |settings| settings.words.retain(|word| *word != gone));
        });
        line(word).with(remove.named(format!("Remove {word}")))
    }));
    Page(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::samples::with_words;

    #[test]
    fn a_word_comes_and_goes() {
        let view = with_words(&["STAGE", "Ada Byron"]);
        let mut own = Own::default();
        assert_eq!(page(&view, &own).words(), ["My words", "Ada Byron", "STAGE"]);
        page(&view, &own).write(ADD, "Supabase", &mut own);
        assert!(own.todo.is_empty(), "not before they press Return");
        page(&view, &own).enter(ADD, &mut own);
        assert_eq!(own.changed(&view.settings).words, ["STAGE", "Ada Byron", "Supabase"]);
        assert_eq!(own.new_word, "", "the next one can come");
        page(&view, &own).press("Remove STAGE", &mut own);
        assert_eq!(own.changed(&view.settings).words, ["Ada Byron"]);
    }
}
