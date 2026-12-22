//! What it sees, and who gets it.

use freefall_app::View;

use crate::own::Own;
use crate::page::{Row, choice, line, sentence};

pub fn rows(view: &View, own: &Own) -> Vec<Row> {
    let only = &view.settings.only_app;
    // Also one that does not run now.
    let chosen = only.iter().filter(|app| !own.apps.contains(app));
    let apps = own.apps.iter().chain(chosen);
    let options = apps.map(|app| (Some(app.clone()), format!("Only {app}")));
    let options = [(None, "The whole screen".into())].into_iter().chain(options);
    let sees = choice(options.collect(), only, |app, own| {
        let app = app.clone();
        own.change(move |settings| settings.only_app = app);
    });
    let who = view.sharing.as_ref();
    let who = who.map(|sharing| sentence(sharing.sentence(&view.settings)));
    [Some(line("What it sees").with(sees)), who]
        .into_iter()
        .flatten()
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_app::Settings;

    use super::*;
    use crate::page::Page;
    use crate::testing::samples;

    fn with(only_app: Option<&str>) -> (View, Own) {
        let view = View {
            settings: Arc::new(Settings {
                only_app: only_app.map(str::to_owned),
                ..Settings::default()
            }),
            ..samples::new()
        };
        let own = Own {
            apps: vec!["Mail".into(), "Notes".into()],
            ..Own::default()
        };
        (view, own)
    }

    #[test]
    fn it_sees_the_whole_screen_or_one_app() {
        let (view, mut own) = with(None);
        let page = Page(rows(&view, &own));
        assert_eq!(
            page.options("What it sees"),
            (
                vec!["The whole screen", "Only Mail", "Only Notes"],
                Some("The whole screen")
            )
        );
        page.choose("What it sees", "Only Notes", &mut own);
        let only_notes = own.changed(&view.settings);
        assert_eq!(only_notes.only_app.as_deref(), Some("Notes"));
        page.choose("What it sees", "The whole screen", &mut own);
        assert_eq!(own.changed(&only_notes).only_app, None);
    }

    #[test]
    fn an_app_that_does_not_run_now_stays_the_one() {
        let (view, own) = with(Some("Calendar"));
        let page = Page(rows(&view, &own));
        assert_eq!(page.options("What it sees").1, Some("Only Calendar"));
        assert!(page.words().join(" ").contains("the windows of Calendar"));
    }

    #[test]
    fn nothing_is_said_of_who_gets_it_until_that_is_known() {
        let (view, own) = with(None);
        assert!(Page(rows(&view, &own)).words()[1].contains("to Anthropic"));
        let page = Page(rows(&View { sharing: None, ..view }, &own));
        assert_eq!(page.words(), ["What it sees"]);
    }
}
