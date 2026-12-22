//! What it may do and what it shows.

use freefall_app::{Speed, View};
use freefall_protocol::Mode;
use freefall_voice::login_item::State;

use super::toggle;
use crate::own::{Login, Own, Todo, Window};
use crate::page::{Control, Page, button, label, line, segments, switch};
use crate::pages::{MODES, capital, mode_name};

pub fn page(view: &View, own: &Own) -> Page {
    let settings = &view.settings;
    let modes = MODES.into_iter().filter(|mode| settings.drive || *mode != Mode::Drive);
    let modes = modes.map(|mode| (mode, mode_name(mode).into())).collect();
    let mode = segments(modes, &settings.mode, |mode, own| {
        let mode = *mode;
        own.change(move |settings| settings.mode = mode);
    });
    let mut page = Page::from([
        line("Mode").with(mode),
        line("Allow Drive, which uses your mouse and keyboard")
            .with(toggle(settings.drive, |settings, on| settings.drive = on)),
        line("Show the companion")
            .apart()
            .with(toggle(settings.companion, |settings, on| settings.companion = on)),
    ]);
    if settings.companion {
        page.add(
            line("It follows your pointer").with(toggle(settings.follows_pointer, |settings, on| {
                settings.follows_pointer = on;
            })),
        );
        page.add(line("How fast it glides").with(speeds(settings.speed)));
    }
    page.add(
        line("Draw on your screen")
            .apart()
            .with(toggle(settings.drawing, |settings, on| settings.drawing = on)),
    );
    if settings.drawing {
        page.add(
            line("The model sees its drawings").with(toggle(settings.drawings_seen, |settings, on| {
                settings.drawings_seen = on;
            })),
        );
    }
    let history = button("Open", |own| own.open(Window::History)).named("Open the history");
    page.add(line("History").apart().with(history));
    let first_steps = line("First steps").with(button("See them again", |own| own.open(Window::FirstSteps)));
    let Login { state, trouble } = &own.login;
    if *state == State::Unavailable {
        page.add(first_steps.apart());
        return page;
    }
    let opens = switch(*state != State::Off, |on, own| own.todo.push(Todo::OpenAtLogin(on)));
    page.add(line("Open at login").apart().with(opens));
    if let Some(why) = trouble {
        page.add(label(capital(why)).wrapped());
    } else if *state == State::NeedsApproval {
        page.add(label("Approve it in System Settings > General > Login Items"));
    }
    page.add(first_steps);
    page
}

fn speeds(now: Speed) -> Control {
    let speeds = [(Speed::Slow, "Slow"), (Speed::Normal, "Normal"), (Speed::Fast, "Fast")];
    let speeds = speeds.map(|(speed, name)| (speed, name.into())).into();
    segments(speeds, &now, |speed, own| {
        let speed = *speed;
        own.change(move |settings| settings.speed = speed);
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_app::{Settings, Speed};
    use freefall_protocol::Mode;
    use freefall_voice::login_item::State;

    use super::*;
    use crate::own::{Todo, Window};

    fn view(settings: Settings) -> View {
        View {
            settings: Arc::new(settings),
            ..View::default()
        }
    }

    #[test]
    fn a_control_changes_its_own_setting_and_no_other() {
        let usual = Settings::default();
        let page = page(&view(usual.clone()), &Own::default());
        let mut own = Own::default();
        let mut after = |act: &dyn Fn(&mut Own)| {
            act(&mut own);
            own.changed(&usual)
        };
        let with = |change: &dyn Fn(&mut Settings)| {
            let mut settings = usual.clone();
            change(&mut settings);
            settings
        };
        assert_eq!(
            after(&|own| page.choose("Mode", "Guide", own)),
            with(&|s| s.mode = Mode::Guide)
        );
        assert_eq!(
            after(&|own| page.turn("Allow Drive, which uses your mouse and keyboard", true, own)),
            with(&|s| s.drive = true)
        );
        assert_eq!(
            after(&|own| page.turn("Show the companion", false, own)),
            with(&|s| s.companion = false)
        );
        assert_eq!(
            after(&|own| page.turn("It follows your pointer", false, own)),
            with(&|s| s.follows_pointer = false)
        );
        assert_eq!(
            after(&|own| page.choose("How fast it glides", "Fast", own)),
            with(&|s| s.speed = Speed::Fast)
        );
        assert_eq!(
            after(&|own| page.turn("Draw on your screen", false, own)),
            with(&|s| s.drawing = false)
        );
        assert_eq!(
            after(&|own| page.turn("The model sees its drawings", false, own)),
            with(&|s| s.drawings_seen = false)
        );
    }

    #[test]
    fn what_means_nothing_now_is_not_there() {
        let off = Settings {
            companion: false,
            drawing: false,
            ..Settings::default()
        };
        let page = page(&view(off), &Own::default());
        for name in [
            "It follows your pointer",
            "How fast it glides",
            "The model sees its drawings",
        ] {
            assert!(!page.has(name), "{name}");
        }
    }

    #[test]
    fn drive_is_a_mode_once_it_is_allowed() {
        let modes = |settings: Settings| {
            let page = page(&view(settings), &Own::default());
            let (options, chosen) = page.options("Mode");
            (options.join(" "), chosen.unwrap().to_owned())
        };
        assert_eq!(
            modes(Settings::default()),
            ("Dry run Background Guide".into(), "Background".into())
        );
        let drives = Settings {
            drive: true,
            mode: Mode::Drive,
            ..Settings::default()
        };
        assert_eq!(modes(drives), ("Dry run Background Guide Drive".into(), "Drive".into()));
    }

    #[test]
    fn it_opens_at_login_when_macos_lets_it() {
        let with = |state| {
            let login = Login { state, trouble: None };
            let own = Own {
                login,
                ..Own::default()
            };
            page(&View::default(), &own)
        };
        let mut own = Own::default();
        assert!(!with(State::Off).is_on("Open at login"));
        with(State::Off).turn("Open at login", true, &mut own);
        assert!(matches!(own.todo[..], [Todo::OpenAtLogin(true)]));
        assert!(with(State::On).is_on("Open at login"));
        // The user has to approve it in the System Settings, and can take it back here.
        let waits = with(State::NeedsApproval);
        assert!(waits.is_on("Open at login"));
        assert!(
            waits
                .words()
                .contains(&"Approve it in System Settings > General > Login Items")
        );
        // Only an app in its bundle can.
        assert!(!with(State::Unavailable).has("Open at login"));
    }

    #[test]
    fn it_says_why_macos_did_not_let_it() {
        let why = "could not turn on opening at login: not allowed";
        let login = Login {
            state: State::Off,
            trouble: Some(why.into()),
        };
        let own = Own {
            login,
            ..Own::default()
        };
        let page = page(&View::default(), &own);
        assert!(!page.is_on("Open at login"));
        assert!(
            page.words()
                .contains(&"Could not turn on opening at login: not allowed")
        );
    }

    #[test]
    fn the_first_steps_can_be_seen_again() {
        let mut own = Own::default();
        page(&View::default(), &own).press("See them again", &mut own);
        assert!(matches!(own.todo[..], [Todo::Open(Window::FirstSteps)]));
    }
}
