//! The keys that work in every app.

use freefall_app::{Settings, Shortcut, View};

use crate::own::Own;
use crate::page::{Page, Row, button, label, line};
use crate::shortcuts::Key;

pub fn page(view: &View, own: &Own) -> Page {
    let mut rows: Vec<Row> = Key::ALL.iter().flat_map(|key| of(*key, &view.settings, own)).collect();
    rows.push(line("Always stops everything").noted("Esc twice"));
    Page(rows)
}

fn of(key: Key, settings: &Settings, own: &Own) -> Vec<Row> {
    let (name, what) = match key {
        Key::Talk => ("Hold to talk", "talk"),
        Key::Open => ("Open the box", "open the box"),
        Key::Stop => ("Stop everything", "stop everything"),
    };
    let now = key.shortcut(settings, &own.keyboard);
    if own.recording == Some(key) {
        let waits = line(name)
            .noted("Press the keys")
            .with(button("Cancel", |own| own.record(None)));
        let refusal = own.refusal.as_ref().map(|why| label(why).wrapped());
        return [Some(waits), refusal].into_iter().flatten().collect();
    }
    let to = move |title: &str, shortcut: Option<Shortcut>| {
        let set = move |own: &mut Own| {
            let shortcut = shortcut.clone();
            own.change(move |settings| key.set(shortcut, settings));
        };
        button(title, set).named(format!("{title}, to {what}"))
    };
    let usual = match key {
        Key::Talk if settings.talk.is_some() => Some(to("The usual one", None)),
        Key::Open if settings.open != Some(Shortcut::open()) => Some(to("The usual one", Some(Shortcut::open()))),
        _ => None,
    };
    let none = (key != Key::Talk && now.is_some()).then(|| to("Remove", None));
    let spoken = now.as_ref().map_or("none".into(), Shortcut::words);
    let change = button("Change", move |own| own.record(Some(key))).named(format!("Change {name}, now {spoken}"));
    let row = line(name)
        .noted(now.as_ref().map_or("None".into(), Shortcut::to_string))
        .with_all(usual)
        .with_all(none)
        .with(change);
    let trouble = now.and_then(|shortcut| own.keyboard.trouble(&shortcut));
    let trouble = trouble.map(|why| label(why).wrapped());
    [Some(row), trouble].into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    const TALK: &str = "Change Hold to talk, now Control and Space";
    const STOP: &str = "Change Stop everything, now none";

    fn with(settings: Settings) -> View {
        View {
            settings: Arc::new(settings),
            ..View::default()
        }
    }

    fn keys(text: &str) -> Shortcut {
        text.parse().unwrap()
    }

    #[test]
    fn the_ones_there_are_can_be_read() {
        let page = page(&View::default(), &Own::default());
        assert_eq!(
            page.words(),
            [
                "Hold to talk",
                "⌃Space",
                "Open the box",
                "⇧⌘Space",
                "Stop everything",
                "None",
                "Always stops everything",
                "Esc twice",
            ]
        );
    }

    #[test]
    fn the_next_keys_they_press_are_the_new_ones() {
        let mut own = Own::default();
        page(&View::default(), &own).press(TALK, &mut own);
        let records = page(&View::default(), &own);
        assert!(records.words().starts_with(&["Hold to talk", "Press the keys"]));
        own.pressed(keys("option+cmd+k"), &Settings::default());
        let settings = own.changed(&Settings::default());
        assert_eq!(settings.talk, Some(keys("option+cmd+k")));
        assert!(!page(&with(settings), &own).words().contains(&"Press the keys"));
        // Nobody asked for these.
        own.pressed(keys("option+cmd+j"), &Settings::default());
        assert!(own.todo.is_empty());
    }

    #[test]
    fn esc_or_cancel_leaves_it_as_it_was() {
        let mut own = Own::default();
        page(&View::default(), &own).press(STOP, &mut own);
        own.pressed(keys("escape"), &Settings::default());
        assert!(page(&View::default(), &own).has(STOP));
        page(&View::default(), &own).press(STOP, &mut own);
        page(&View::default(), &own).press("Cancel", &mut own);
        assert!(page(&View::default(), &own).has(STOP));
        assert!(own.todo.is_empty());
    }

    #[test]
    fn keys_they_cannot_have_are_refused_and_it_waits_for_others() {
        let mut own = Own::default();
        page(&View::default(), &own).press(STOP, &mut own);
        for (refused, why) in [
            ("cmd+space", "Spotlight"),
            ("control+space", "already a Freefall shortcut"),
        ] {
            own.pressed(keys(refused), &Settings::default());
            let words = page(&View::default(), &own).words().join("\n");
            assert!(words.contains(why) && words.contains("Press the keys"), "{words}");
        }
        own.pressed(keys("option+cmd+k"), &Settings::default());
        assert_eq!(own.changed(&Settings::default()).stop, Some(keys("option+cmd+k")));
        assert!(!page(&View::default(), &own).words().join("\n").contains("already"));
    }

    #[test]
    fn it_says_when_another_app_has_them() {
        let mut own = Own::default();
        own.keyboard.taken = vec![Shortcut::open()];
        let words = page(&View::default(), &own).words().join("\n");
        assert!(
            words.contains("Another app uses ⇧⌘Space. Pick another shortcut."),
            "{words}"
        );
    }

    #[test]
    fn there_is_a_way_back_to_the_usual_ones() {
        let mut own = Own::default();
        let usual = page(&View::default(), &own);
        assert!(!usual.has("The usual one, to talk") && !usual.has("The usual one, to open the box"));
        let changed = Settings {
            talk: Some(keys("option+cmd+k")),
            open: None,
            stop: Some(keys("option+cmd+j")),
            ..Settings::default()
        };
        let page = page(&with(changed.clone()), &own);
        page.press("The usual one, to talk", &mut own);
        page.press("The usual one, to open the box", &mut own);
        page.press("Remove, to stop everything", &mut own);
        assert_eq!(own.changed(&changed), Settings::default());
        // Without one the box opens from its icon.
        usual.press("Remove, to open the box", &mut own);
        assert_eq!(own.changed(&Settings::default()).open, None);
    }
}
