//! The box that opens from the menu bar: how things are, what is wrong if
//! anything is, and a few rows as in a menu.

use freefall_app::{Fix, Status, Talk, View, Wish};
use freefall_protocol::Mode;
use freefall_stage::brand::NAME;

use super::permissions::permission;
use super::settings::Pane;
use super::{VERSION, talk_keys};
use crate::own::{Own, Todo, Window};
use crate::page::{Mark, Page, Row, Tone, bare, line, primary, sentence, switch};

pub fn page(view: &View, own: &Own) -> Page {
    let status = view.status();
    let how = line(status.words()).marked(Mark::Dot(tone(status)));
    let is_live = matches!(view.talk, Talk::LiveStarts | Talk::Live { .. });
    let live = line("Live").with(switch(is_live, |on, own| own.wish(Wish::Live(on))));
    let is_behind = view.settings.mode == Mode::Background;
    let background = line("Background").with(switch(is_behind, stay_behind));
    let settings = line("Settings").noted(VERSION);
    let settings = settings.opens(|own| own.open(Window::Settings(Pane::General)));
    let quit = line("Quit").opens(|own| own.todo.push(Todo::Quit));
    let menu = [live.apart(), background, settings.apart(), quit];
    let rows = [how].into_iter().chain(what_is_wrong(view, own)).chain(menu);
    Page(rows.collect())
}

fn tone(status: Status) -> Tone {
    match status {
        Status::Ready => Tone::Good,
        Status::Listening | Status::Thinking | Status::Working => Tone::Busy,
        Status::NeedsYou | Status::Asking => Tone::Waits,
        Status::Starting | Status::Paused => Tone::Off,
    }
}

/// Otherwise it uses their mouse and keyboard, and they have just said so.
fn stay_behind(on: bool, own: &mut Own) {
    own.change(move |settings| {
        settings.mode = if on { Mode::Background } else { Mode::Drive };
        settings.drive |= !on;
    });
}

/// In a sentence, and under it what puts it right.
fn what_is_wrong(view: &View, own: &Own) -> Vec<Row> {
    let mut rows = vec![];
    if let Some(problem) = &view.problem {
        let fix = match problem.fix {
            Fix::Allow(lack) => primary(format!("Allow {}", lack.name()), move |own| {
                own.wish(Wish::Allow(permission(lack)));
            }),
            Fix::Models | Fix::Again => primary("Try again", |own| own.wish(Wish::Again)),
        };
        rows.extend([sentence(&problem.notice.full), bare(fix)]);
    } else if view.asks {
        let read = primary("Read what is sent", |own| own.open(Window::Sharing));
        rows.extend([sentence(format!("{NAME} sends nothing before you agree.")), bare(read)]);
    }
    rows.extend(talk_keys(view, own).err().into_iter().flatten());
    rows
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_app::{Notice, Problem, Settings, Shortcut};
    use freefall_data::Lack;
    use freefall_protocol::Label;
    use freefall_voice::Permission;

    use super::*;

    fn ready() -> View {
        doing(Label::Listening)
    }

    fn doing(label: Label) -> View {
        View {
            doing: Some(label),
            ..View::default()
        }
    }

    fn with(settings: Settings) -> View {
        View {
            settings: Arc::new(settings),
            ..ready()
        }
    }

    fn broken(fix: Fix) -> View {
        View {
            problem: Some(Problem {
                notice: Notice::new("It does not work", "It does not work, and this is why."),
                fix,
            }),
            ..ready()
        }
    }

    fn shown(view: &View) -> Page {
        page(view, &Own::default())
    }

    #[test]
    fn there_is_only_this() {
        let words = ["Ready", "Live", "Background", "Settings", VERSION, "Quit"];
        assert_eq!(shown(&ready()).words(), words);
        assert_eq!(VERSION, env!("CARGO_PKG_VERSION"), "and nobody writes it by hand");
    }

    #[test]
    fn it_begins_with_how_things_are() {
        for (view, tone, words) in [
            (ready(), Tone::Good, "Ready"),
            (doing(Label::Thinking), Tone::Busy, "Thinking"),
            (doing(Label::Working), Tone::Busy, "Working"),
            (doing(Label::Asking), Tone::Waits, "Waiting for you"),
            (broken(Fix::Again), Tone::Waits, "Needs you"),
            (doing(Label::Paused), Tone::Off, "Paused"),
            (View::default(), Tone::Off, "Starting"),
        ] {
            let first = &shown(&view).0[0];
            assert_eq!((&*first.words, first.mark), (words, Some(Mark::Dot(tone))));
        }
    }

    #[test]
    fn live_is_on_from_the_moment_they_turn_it_on() {
        let live = |talk| shown(&View { talk, ..ready() }).is_on("Live");
        let with = "Claude".into();
        assert!(live(Talk::LiveStarts) && live(Talk::Live { with, fps: None }));
        assert!(!live(Talk::Off) && !live(Talk::Held));
        let mut own = Own::default();
        shown(&ready()).turn("Live", true, &mut own);
        shown(&ready()).turn("Live", false, &mut own);
        assert!(matches!(own.wishes()[..], [Wish::Live(true), Wish::Live(false)]));
    }

    #[test]
    fn it_works_behind_their_windows_or_with_their_mouse() {
        let mut own = Own::default();
        let behind = Settings::default();
        assert!(shown(&with(behind.clone())).is_on("Background"));
        shown(&ready()).turn("Background", false, &mut own);
        let drives = own.changed(&behind);
        assert_eq!((drives.mode, drives.drive), (Mode::Drive, true), "nothing is asked");
        assert!(!shown(&with(drives.clone())).is_on("Background"));
        shown(&with(drives.clone())).turn("Background", true, &mut own);
        assert_eq!(own.changed(&drives).mode, Mode::Background);
    }

    #[test]
    fn it_leads_to_the_settings_and_to_the_end() {
        let mut own = Own::default();
        shown(&ready()).open("Settings", &mut own);
        shown(&ready()).open("Quit", &mut own);
        assert!(matches!(
            own.todo[..],
            [Todo::Open(Window::Settings(Pane::General)), Todo::Quit]
        ));
    }

    #[test]
    fn a_problem_comes_with_what_puts_it_right() {
        let mut own = Own::default();
        let page = shown(&broken(Fix::Allow(Lack::Screen)));
        assert_eq!(page.words()[1], "It does not work, and this is why.");
        page.press("Allow Screen Recording", &mut own);
        assert!(matches!(own.wishes()[..], [Wish::Allow(Permission::Screen)]));
        for fix in [Fix::Again, Fix::Models] {
            shown(&broken(fix)).press("Try again", &mut own);
            assert!(matches!(own.wishes()[..], [Wish::Again]));
        }
    }

    #[test]
    fn who_gets_what_is_there_to_read_before_anything_is_sent() {
        let mut own = Own::default();
        let asks = View { asks: true, ..ready() };
        shown(&asks).press("Read what is sent", &mut own);
        assert!(matches!(own.todo[..], [Todo::Open(Window::Sharing)]));
    }

    #[test]
    fn it_says_when_the_talk_keys_do_not_work() {
        let mut own = Own::default();
        own.keyboard.taken = vec![Shortcut::talk()];
        let page = page(&ready(), &own);
        assert!(page.words()[1].contains("⌃Space"), "{:?}", page.words());
        page.press("Change it", &mut own);
        assert!(matches!(own.todo[..], [Todo::Open(Window::Settings(Pane::Shortcuts))]));
    }
}
