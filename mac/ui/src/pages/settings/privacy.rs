//! What it sees and what it remembers.

use freefall_app::{View, Wish};

use super::toggle;
use crate::own::Own;
use crate::page::{Page, Row, bare, button, choice, field, label, line, reading, sentence};
use crate::pages::{after_a_question, permissions, sight};

pub fn page(view: &View, own: &Own) -> Page {
    let settings = &view.settings;
    let mut rows = sight::rows(view, own);
    let sees_itself = toggle(settings.sees_itself, |settings, on| settings.sees_itself = on);
    rows.push(line("It sees its own windows").with(sees_itself));
    rows.push(label("macOS allows").apart());
    rows.extend(permissions::rows(view));
    let remembers = toggle(settings.memory, |settings, on| settings.memory = on);
    rows.push(
        line("Remember your last tasks and what you like")
            .apart()
            .with(remembers),
    );
    rows.extend(memory(view, own));
    rows.extend(notes(view, own));
    if !view.tasks.is_empty() {
        let name = "Delete your last tasks".to_owned();
        let delete = after_a_question(own, "Delete", name.clone(), |own| own.wish(Wish::ForgetTasks));
        rows.push(line(name).apart().with_all(delete));
    }
    Page(rows)
}

fn memory(view: &View, own: &Own) -> Vec<Row> {
    if view.memory.is_empty() {
        return vec![];
    }
    let name = "Forget what it remembers".to_owned();
    let forget = after_a_question(own, "Forget", name, |own| own.wish(Wish::ForgetMemory));
    vec![
        bare(reading(view.memory.join("\n")).named("What it remembers")),
        line("").with_all(forget),
    ]
}

fn notes(view: &View, own: &Own) -> Vec<Row> {
    let mut rows = vec![label("Notes for one app").apart()];
    for (app, notes) in &view.notes {
        let forget = {
            let app = app.clone();
            move |own: &mut Own| own.wish(Wish::ForgetNotes(app.clone()))
        };
        let name = format!("Remove the notes for {app}");
        rows.push(line(app).with_all(after_a_question(own, "Remove", name, forget)));
        rows.extend(notes.iter().map(|note| label(note).close()));
    }
    let (app, note) = &own.note;
    let apps = own.apps.iter().map(|app| (app.clone(), app.clone()));
    let apps = [(String::new(), "Pick an app".into())].into_iter().chain(apps);
    let which = choice(apps.collect(), app, |app, own| own.note.0.clone_from(app));
    let add = |own: &mut Own| {
        let (app, text) = (own.note.0.clone(), own.note.1.trim().to_owned());
        if !app.is_empty() && !text.is_empty() {
            own.wish(Wish::Note { app, text });
        }
    };
    let text = field(note, "Sign as Ana", |text, own| own.note.1 = text, add);
    rows.push(line("New note for").with(which));
    rows.push(bare(text.named("The note")).with(button("Add", add)));
    rows.extend(view.note_problem.as_ref().map(sentence));
    rows
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_app::Settings;

    use super::*;
    use crate::testing::samples;

    #[test]
    fn a_control_changes_its_own_setting_and_no_other() {
        let mut own = Own::default();
        let page = page(&View::default(), &own);
        page.turn("It sees its own windows", true, &mut own);
        page.turn("Remember your last tasks and what you like", false, &mut own);
        let expected = Settings {
            sees_itself: true,
            memory: false,
            ..Settings::default()
        };
        assert_eq!(own.changed(&Settings::default()), expected);
    }

    #[test]
    fn what_it_remembers_is_there_to_read_and_to_forget() {
        let mut own = Own::default();
        assert!(!page(&View::default(), &own).has("What it remembers"));
        let view = View {
            memory: vec!["Prefers short answers".into(), "Booked the dentist".into()],
            ..View::default()
        };
        assert_eq!(
            page(&view, &own).text("What it remembers"),
            "Prefers short answers\nBooked the dentist"
        );
        page(&view, &own).press("Forget what it remembers", &mut own);
        assert!(own.todo.is_empty(), "it asks first");
        page(&view, &own).press("Yes, forget", &mut own);
        assert!(matches!(own.wishes()[..], [Wish::ForgetMemory]));
    }

    #[test]
    fn a_note_is_for_one_app() {
        let mut own = Own {
            apps: vec!["Mail".into(), "Notes".into()],
            ..Own::default()
        };
        let view = View::default();
        page(&view, &own).write("The note", " Sign as Ana ", &mut own);
        page(&view, &own).press("Add", &mut own);
        assert!(own.todo.is_empty(), "for which one?");
        page(&view, &own).choose("New note for", "Mail", &mut own);
        page(&view, &own).enter("The note", &mut own);
        assert!(matches!(
            &own.wishes()[..],
            [Wish::Note { app, text }] if app == "Mail" && text == "Sign as Ana"
        ));
        // It is there until it is taken: they may have to change it.
        let refused = View {
            note_problem: Some("Mail already has that note".into()),
            ..View::default()
        };
        own.hear(&refused);
        assert!(page(&refused, &own).words().contains(&"Mail already has that note"));
        assert_eq!(own.note.1, " Sign as Ana ");
        let taken = View {
            notes: [("Mail".to_owned(), vec!["Sign as Ana".to_owned()])].into(),
            ..View::default()
        };
        own.hear(&taken);
        assert_eq!(own.note, ("Mail".into(), String::new()));
        assert!(
            page(&taken, &own)
                .words()
                .ends_with(&["Notes for one app", "Mail", "Sign as Ana", "New note for"])
        );
    }

    #[test]
    fn the_notes_of_an_app_go_after_a_question() {
        let mut own = Own::default();
        let notes = |apps: &[&str]| {
            let one = |app: &&str| (app.to_string(), vec!["Sign as Ana".to_owned()]);
            View {
                notes: apps.iter().map(one).collect(),
                ..View::default()
            }
        };
        let view = notes(&["Mail", "Notes"]);
        page(&view, &own).press("Remove the notes for Mail", &mut own);
        assert!(own.todo.is_empty());
        assert!(page(&view, &own).has("Remove the notes for Notes"), "it asks about one");
        page(&view, &own).press("Yes, remove", &mut own);
        assert!(matches!(&own.wishes()[..], [Wish::ForgetNotes(app)] if app == "Mail"));
    }

    #[test]
    fn the_list_of_tasks_can_go() {
        let mut own = Own::default();
        assert!(!page(&samples::new(), &own).has("Delete your last tasks"));
        let view = View {
            tasks: Arc::new(vec![samples::task("Book the dentist", "done", samples::NOW, vec![])]),
            ..View::default()
        };
        page(&view, &own).press("Delete your last tasks", &mut own);
        page(&view, &own).press("Yes, delete", &mut own);
        assert!(matches!(own.wishes()[..], [Wish::ForgetTasks]));
    }
}
