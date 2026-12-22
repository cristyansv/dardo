//! How what the user says becomes text.

use freefall_app::{SpeechModel, View, Wish};
use freefall_kernel::language;

use super::after_a_question;
use crate::own::Own;
use crate::page::{Mark, Row, button, choice, line, progress, sentence};

/// By their names in English. Any other code works too.
const LANGUAGES: [&str; 16] = [
    "ar", "zh", "nl", "en", "fr", "de", "hi", "it", "ja", "ko", "pl", "pt", "ru", "es", "tr", "uk",
];

pub fn rows(view: &View, own: &Own) -> Vec<Row> {
    let mut rows = vec![as_the_brain_does(view)];
    for model in &view.speech {
        rows.push(on_this_mac(model, view, own));
        let download = view.download.as_ref().filter(|download| download.spec == model.spec);
        let refusal = download.and_then(|download| download.share.as_ref().err());
        rows.extend(refusal.map(sentence));
    }
    rows.push(spoken(&view.settings.language));
    rows
}

fn as_the_brain_does(view: &View) -> Row {
    let is_chosen = view.settings.speech.is_none();
    let known = view.speech.iter().find(|model| model.spec == view.listener);
    let with = known.map_or(&view.listener, |model| &model.name);
    line("The usual one")
        .marked(Mark::Chosen(is_chosen))
        .noted(if is_chosen { with } else { "" })
        .opens(|own| use_model(None, own))
}

fn on_this_mac(model: &SpeechModel, view: &View, own: &Own) -> Row {
    let spec = model.spec.clone();
    let is_chosen = view.settings.speech.as_ref() == Some(&spec);
    let row = line(format!("{}, {}", model.name, model.about)).marked(Mark::Chosen(is_chosen));
    let coming = view.download.as_ref().filter(|download| download.spec == spec);
    if let Some(Ok(share)) = coming.map(|download| &download.share) {
        let cancel = button("Cancel", |own| {
            own.speech = None;
            own.wish(Wish::CancelDownload);
        });
        let bar = progress(*share).named(format!("Download of {}", model.name));
        return row.with(bar).with(cancel.named("Cancel the download"));
    }
    if !model.is_here {
        let get = move |own: &mut Own| {
            own.speech = Some(spec.clone());
            own.wish(Wish::Download(spec.clone()));
        };
        let name = format!("Download {}", model.name);
        return row
            .noted(size(model.megabytes))
            .opens(get.clone())
            .with(button("Download", get).named(name));
    }
    let delete = {
        let spec = spec.clone();
        move |own: &mut Own| {
            if is_chosen {
                use_model(None, own);
            }
            own.wish(Wish::Delete(spec.clone()));
        }
    };
    let delete = after_a_question(own, "Delete", format!("Delete {}", model.name), delete);
    row.opens(move |own| use_model(Some(spec.clone()), own))
        .with_all(delete)
}

fn use_model(spec: Option<String>, own: &mut Own) {
    own.speech = None;
    own.change(move |settings| settings.speech = spec);
}

fn size(megabytes: u32) -> String {
    match megabytes {
        ..1000 => format!("{megabytes} MB"),
        _ => format!("{:.1} GB", f64::from(megabytes) / 1000.0),
    }
}

fn spoken(now: &String) -> Row {
    let code = |code: &str| (code.to_owned(), language::name(code).to_owned());
    let mut options = vec![(String::new(), "Automatic".to_owned())];
    options.extend(LANGUAGES.map(code));
    if !options.iter().any(|(known, _)| known == now) {
        options.push(code(now));
    }
    line("The language you speak").with(choice(options, now, |code, own| {
        let code = code.clone();
        own.change(move |settings| settings.language = code);
    }))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_app::{Download, Settings};

    use super::*;
    use crate::page::{Kind, Mark, Page};
    use crate::testing::samples::speech_models;

    const NANO: &str = "cohere:transcribe-2-nano";
    const LARGE: &str = "whisper-local:large-v3-turbo";

    /// The small one is here, and the brain uses it by itself.
    fn view() -> View {
        View {
            settings: Arc::new(Settings {
                welcomed: true,
                ..Settings::default()
            }),
            listener: NANO.into(),
            speech: speech_models(),
            ..View::default()
        }
    }

    fn uses(spec: &str) -> View {
        let settings = Settings {
            speech: Some(spec.into()),
            ..Settings::default()
        };
        View {
            settings: Arc::new(settings),
            ..view()
        }
    }

    fn page(view: &View, own: &Own) -> Page {
        Page(rows(view, own))
    }

    fn chosen(page: &Page) -> &str {
        let is_chosen = |row: &&Row| row.mark == Some(Mark::Chosen(true));
        &page.0.iter().find(is_chosen).expect("one is chosen").words
    }

    #[test]
    fn it_is_as_the_brain_does_it_or_with_a_model_of_this_mac() {
        let mut own = Own::default();
        let page = page(&view(), &own);
        assert_eq!(chosen(&page), "The usual one");
        assert!(page.words().contains(&"Cohere Nano"), "and that is with this one");
        page.open("Cohere Nano, fast and good in 14 languages", &mut own);
        assert_eq!(own.changed(&Settings::default()).speech.as_deref(), Some(NANO));

        let page = super::tests::page(&uses(NANO), &own);
        assert_eq!(chosen(&page), "Cohere Nano, fast and good in 14 languages");
        page.open("The usual one", &mut own);
        assert_eq!(own.changed(&uses(NANO).settings).speech, None);
    }

    #[test]
    fn one_that_is_not_here_comes_first_and_is_used_then() {
        let mut own = Own::default();
        let page = |view: &View, own: &Own| super::tests::page(view, own);
        assert!(page(&view(), &own).words().contains(&"1.6 GB"));
        page(&view(), &own).press("Download Whisper Large", &mut own);
        assert!(matches!(&own.wishes()[..], [Wish::Download(spec)] if spec == LARGE));

        let comes = |share| View {
            download: Some(Download {
                spec: LARGE.into(),
                share,
            }),
            ..view()
        };
        own.hear(&comes(Ok(0.4)));
        assert!(own.todo.is_empty(), "it is not here yet");
        let half = page(&comes(Ok(0.4)), &own);
        let bars = half.0.iter().flat_map(|row| &row.controls);
        let bars: Vec<_> = bars.filter(|control| control.kind == Kind::Progress(0.4)).collect();
        assert_eq!(bars.len(), 1);
        assert!(!half.has("Download Whisper Large"));

        let mut here = view();
        here.speech[1].is_here = true;
        own.hear(&here);
        assert_eq!(own.changed(&here.settings).speech.as_deref(), Some(LARGE));
        own.hear(&here);
        assert!(own.todo.is_empty(), "only once");
    }

    #[test]
    fn a_download_can_be_stopped_and_can_fail() {
        let mut own = Own::default();
        page(&view(), &own).press("Download Whisper Large", &mut own);
        own.todo.clear();
        let spec = LARGE.to_owned();
        let with = |share| View {
            download: Some(Download {
                spec: spec.clone(),
                share,
            }),
            ..view()
        };
        page(&with(Ok(0.1)), &own).press("Cancel the download", &mut own);
        assert!(matches!(own.wishes()[..], [Wish::CancelDownload]));
        assert_eq!(own.speech, None, "nobody wants it any more");
        let failed = page(&with(Err("There is no internet.".into())), &own);
        assert!(failed.words().contains(&"There is no internet."));
        assert!(failed.has("Download Whisper Large"), "they can try again");
    }

    #[test]
    fn one_that_is_used_is_let_go_before_it_is_deleted() {
        let mut own = Own::default();
        page(&uses(NANO), &own).press("Delete Cohere Nano", &mut own);
        assert!(own.todo.is_empty(), "it asks first");
        page(&uses(NANO), &own).press("Yes, delete", &mut own);
        let mut wishes = own.wishes();
        assert!(matches!(&wishes[1], Wish::Delete(spec) if spec == NANO));
        let mut settings = Settings::clone(&uses(NANO).settings);
        match wishes.remove(0) {
            Wish::Change(change) => change(&mut settings),
            _ => panic!("it is still in use"),
        }
        assert_eq!(settings.speech, None);
    }

    #[test]
    fn the_language_is_known_or_found_out() {
        let mut own = Own::default();
        let name = "The language you speak";
        let page = |language: &str| {
            let settings = Settings {
                language: language.into(),
                ..Settings::default()
            };
            let view = View {
                settings: Arc::new(settings),
                ..view()
            };
            super::tests::page(&view, &Own::default())
        };
        let (options, chosen) = (
            page("").options(name).0.len(),
            page("").options(name).1.unwrap().to_owned(),
        );
        assert_eq!((options, &*chosen), (17, "Automatic"));
        page("").choose(name, "Spanish", &mut own);
        assert_eq!(own.changed(&Settings::default()).language, "es");
        // Any other code works too.
        assert_eq!(page("yue").options(name).1, Some("yue"));
    }
}
