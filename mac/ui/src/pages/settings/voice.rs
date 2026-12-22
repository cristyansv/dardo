//! What it hears, and how it sounds.

use freefall_app::{Settings, View, Wish};
use freefall_voice::Voice;

use super::toggle;
use crate::own::Own;
use crate::page::{Page, Row, button, choice, label, line, slider};
use crate::pages::speech;

pub fn page(view: &View, own: &Own) -> Page {
    let settings = &view.settings;
    let mut rows = vec![microphone(settings, own), label("What you say becomes text").apart()];
    rows.extend(speech::rows(view, own));
    let speaks = toggle(settings.speaks, |settings, on| settings.speaks = on);
    rows.push(line("Read the answers aloud").apart().with(speaks));
    if settings.speaks {
        rows.push(voice(settings, own));
        rows.push(line("Speed").with(slider(settings.rate, 0.0, 1.0, 0, |rate, own| {
            own.change(move |settings| settings.rate = rate);
        })));
    }
    Page(rows)
}

fn microphone(settings: &Settings, own: &Own) -> Row {
    let mut options = vec![(None, "The usual one".to_owned())];
    options.extend(
        own.microphones
            .iter()
            .map(|one| (Some(one.id.clone()), one.name.clone())),
    );
    if !options.iter().any(|(id, _)| *id == settings.microphone) {
        options.push((settings.microphone.clone(), "One that is not connected".into()));
    }
    line("Microphone").with(choice(options, &settings.microphone, |id, own| {
        let id = id.clone();
        own.change(move |settings| settings.microphone = id);
    }))
}

/// Those that speak the language of the user, if there are any.
fn voice(settings: &Settings, own: &Own) -> Row {
    let fits = |voice: &&Voice| voice.language.split('-').next() == Some(&*settings.language);
    let has_any = own.voices.iter().any(|voice| fits(&voice));
    let is_offered = |voice: &&Voice| !has_any || fits(voice) || settings.voice.as_ref() == Some(&voice.id);
    let mut options = vec![(None, "The usual one".to_owned())];
    let named = |voice: &Voice| (Some(voice.id.clone()), format!("{} ({})", voice.name, voice.language));
    options.extend(own.voices.iter().filter(is_offered).map(named));
    let voices = choice(options, &settings.voice, |id, own| {
        let id = id.clone();
        own.change(move |settings| settings.voice = id);
    });
    line("Voice")
        .with(voices)
        .with(button("Try it", |own| own.wish(Wish::TryVoice)))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_voice::Input;

    use super::*;

    fn with(settings: Settings) -> View {
        View {
            settings: Arc::new(settings),
            ..View::default()
        }
    }

    fn own() -> Own {
        let input = |id: &str, name: &str| Input {
            id: id.into(),
            name: name.into(),
        };
        let voice = |id: &str, name: &str, language: &str| Voice {
            id: id.into(),
            name: name.into(),
            language: language.into(),
        };
        Own {
            microphones: vec![input("1", "MacBook Pro Microphone"), input("2", "AirPods")],
            voices: vec![voice("s", "Samantha", "en-US"), voice("m", "Mónica", "es-ES")],
            ..Own::default()
        }
    }

    #[test]
    fn it_hears_with_the_microphone_they_want() {
        let mut own = own();
        let page = page(&with(Settings::default()), &own);
        assert_eq!(
            page.options("Microphone"),
            (
                vec!["The usual one", "MacBook Pro Microphone", "AirPods"],
                Some("The usual one")
            )
        );
        page.choose("Microphone", "AirPods", &mut own);
        let settings = own.changed(&Settings::default());
        assert_eq!(settings.microphone.as_deref(), Some("2"));
        own.microphones.pop();
        let gone = super::page(&with(settings), &own);
        assert_eq!(gone.options("Microphone").1, Some("One that is not connected"));
    }

    #[test]
    fn a_voice_matters_once_it_reads_aloud() {
        let mut own = own();
        let silent = page(&with(Settings::default()), &own);
        assert!(!silent.has("Voice") && !silent.has("Speed"));
        silent.turn("Read the answers aloud", true, &mut own);
        let speaks = own.changed(&Settings::default());
        assert!(speaks.speaks);

        let page = page(&with(speaks.clone()), &own);
        assert_eq!(
            page.options("Voice"),
            (
                vec!["The usual one", "Samantha (en-US)", "Mónica (es-ES)"],
                Some("The usual one")
            )
        );
        page.choose("Voice", "Mónica (es-ES)", &mut own);
        page.slide("Speed", 0.8, &mut own);
        let expected = Settings {
            voice: Some("m".into()),
            rate: 0.8,
            ..speaks.clone()
        };
        assert_eq!(own.changed(&speaks), expected);
        page.press("Try it", &mut own);
        assert!(matches!(own.wishes()[..], [Wish::TryVoice]));
    }

    #[test]
    fn only_voices_that_speak_their_language_are_there() {
        let speaks = |language: &str, voice: Option<&str>| {
            let settings = Settings {
                speaks: true,
                language: language.into(),
                voice: voice.map(str::to_owned),
                ..Settings::default()
            };
            let page = page(&with(settings), &own());
            page.options("Voice").0.join(", ")
        };
        assert_eq!(speaks("es", None), "The usual one, Mónica (es-ES)");
        assert_eq!(
            speaks("es", Some("s")),
            "The usual one, Samantha (en-US), Mónica (es-ES)"
        );
        assert_eq!(speaks("ko", None), "The usual one, Samantha (en-US), Mónica (es-ES)");
    }
}
