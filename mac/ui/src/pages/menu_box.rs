//! The box that opens from the menu bar: how things are, what is wrong if
//! anything is, and a few rows as in a menu.

use freefall_app::{Fix, Status, View, Wish};
use freefall_protocol::Mode;
use freefall_stage::brand::NAME;

use super::first_steps::bring;
use super::how::how;
use super::talk_keys;
use super::version::in_short;
use crate::own::{Own, Todo, Window};
use crate::page::{Light, Mark, Page, Row, bare, line, primary, sentence, turns};

/// What each of the two switches is for, by something to say. It is the same
/// when they are on, and so one knows it before.
const LIVE: &str = "Say “open Notes” at any time.\nNo key to hold.";
const BACKGROUND: &str = "Say “play some jazz” and go on typing.\nIt leaves your mouse alone.";

pub fn page(view: &View, own: &Own) -> Page {
    let how = line(how(view)).marked(Mark::Dart(light(view.status())));
    // A tap of these keys does the same as the switch.
    let (keys, trouble) = match talk_keys(view, own) {
        Ok(keys) => (keys.to_string(), vec![]),
        Err(trouble) => (String::new(), trouble),
    };
    let live = turns("Live", view.settings.live, |on, own| own.wish(Wish::Live(on)));
    let live = live.noted(keys).explained(LIVE);
    let is_behind = view.settings.mode == Mode::Background;
    let background = turns("Background", is_behind, stay_behind).explained(BACKGROUND);
    let settings = line("Settings").noted(in_short(view.update.as_ref()));
    let settings = settings.opens(|own| own.open(Window::Settings));
    let quit = line("Quit").opens(|own| own.todo.push(Todo::Quit));
    let menu = [live.apart(), background.close(), settings.apart(), quit.close()];
    let above = [how].into_iter().chain(what_is_wrong(view)).chain(trouble);
    Page(above.chain(menu).collect())
}

fn light(status: Status) -> Light {
    match status {
        Status::Listening | Status::Thinking | Status::Working => Light::Bright,
        Status::NeedsYou | Status::Asking => Light::Waits,
        Status::Ready | Status::Starting | Status::Paused => Light::Off,
    }
}

/// Otherwise it uses their mouse and keyboard, and they have just said so.
fn stay_behind(on: bool, own: &mut Own) {
    own.change(move |settings| {
        settings.mode = if on { Mode::Background } else { Mode::Drive };
        settings.drive |= !on;
    });
}

/// In a sentence, and under it what puts it right if they have to.
fn what_is_wrong(view: &View) -> Vec<Row> {
    if let Some(problem) = &view.problem {
        let fix = match problem.fix {
            Fix::Allow(lack) => primary(format!("Allow {}", lack.name()), |own| own.open(Window::FirstSteps)),
            Fix::Claude(missing) => primary(bring(missing), |own| {
                own.wish(Wish::Claude);
                own.open(Window::FirstSteps);
            }),
            Fix::Models | Fix::Again => primary("Try again", |own| own.wish(Wish::Again)),
        };
        vec![sentence(&problem.notice.full), bare(fix)]
    } else if view.asks {
        let read = primary("Read what is sent", |own| own.open(Window::FirstSteps));
        vec![sentence(format!("{NAME} sends nothing before you agree.")), bare(read)]
    } else {
        let waits = view.live_waits.iter();
        waits.map(|why| sentence(&why.full)).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_app::{Missing, Notice, Problem, Settings, Shortcut, Talk, Update};
    use freefall_data::Lack;
    use freefall_protocol::Label;

    use super::*;
    use crate::pages::version::VERSION;
    use crate::testing::samples::release;

    /// Live hears them.
    fn ready() -> View {
        View {
            doing: Some(Label::Listening),
            talk: Talk::Live {
                with: "Claude".into(),
                fps: None,
            },
            ..View::default()
        }
    }

    fn doing(label: Label) -> View {
        View {
            doing: Some(label),
            talk: Talk::LiveStarts,
            ..View::default()
        }
    }

    fn with(settings: Settings) -> View {
        View {
            settings: Arc::new(settings),
            ..ready()
        }
    }

    fn muted() -> View {
        View {
            talk: Talk::Off,
            ..with(Settings {
                live: false,
                ..Settings::default()
            })
        }
    }

    fn broken(fix: Fix) -> View {
        View {
            problem: Some(Problem {
                notice: Notice::new("It does not work", "It does not work, and this is why."),
                fix,
            }),
            ..doing(Label::Listening)
        }
    }

    fn shown(view: &View) -> Page {
        page(view, &Own::default())
    }

    #[test]
    fn there_is_only_this() {
        let words = |version| {
            let switches = ["Live", "⌃Space", LIVE, "Background", BACKGROUND];
            [&["Listening"][..], &switches, &["Settings", version, "Quit"]].concat()
        };
        assert_eq!(shown(&ready()).words(), words(VERSION));
        let update = Some(Update::Coming(release()));
        assert_eq!(shown(&View { update, ..ready() }).words(), words("Updating to 9.0.1"));
    }

    #[test]
    fn it_begins_with_how_things_are() {
        for (view, light, words) in [
            (ready(), Light::Bright, "Listening"),
            (muted(), Light::Off, "Muted"),
            (doing(Label::Thinking), Light::Bright, "Thinking"),
            (doing(Label::Working), Light::Bright, "Working"),
            (doing(Label::Asking), Light::Waits, "Waiting for you"),
            (broken(Fix::Again), Light::Waits, "Needs you"),
            (doing(Label::Listening), Light::Off, "Starting"),
            (View::default(), Light::Off, "Starting"),
        ] {
            let first = &shown(&view).0[0];
            assert_eq!((&*first.words, first.mark), (words, Some(Mark::Dart(light))));
        }
    }

    #[test]
    fn live_is_as_they_left_it_whatever_goes_on() {
        assert!(shown(&ready()).is_on("Live") && !shown(&muted()).is_on("Live"));
        let holds_the_keys = |view: View| View {
            talk: Talk::Held,
            ..view
        };
        assert!(shown(&holds_the_keys(ready())).is_on("Live"));
        assert!(!shown(&holds_the_keys(muted())).is_on("Live"));
        let mut own = Own::default();
        shown(&ready()).turn("Live", true, &mut own);
        shown(&ready()).turn("Live", false, &mut own);
        assert!(matches!(own.wishes()[..], [Wish::Live(true), Wish::Live(false)]));
    }

    #[test]
    fn it_works_behind_their_windows_or_with_their_mouse() {
        let mut own = Own::default();
        let drives = Settings::default();
        assert!(!shown(&with(drives.clone())).is_on("Background"));
        shown(&with(drives.clone())).turn("Background", true, &mut own);
        let behind = Settings {
            drive: false,
            ..own.changed(&drives)
        };
        assert_eq!(behind.mode, Mode::Background);
        assert!(shown(&with(behind.clone())).is_on("Background"));
        shown(&with(behind.clone())).turn("Background", false, &mut own);
        let drives = own.changed(&behind);
        assert_eq!((drives.mode, drives.drive), (Mode::Drive, true), "nothing is asked");
    }

    #[test]
    fn it_leads_to_the_settings_and_to_the_end() {
        let mut own = Own::default();
        shown(&ready()).open("Settings", &mut own);
        shown(&ready()).open("Quit", &mut own);
        assert!(matches!(own.todo[..], [Todo::Open(Window::Settings), Todo::Quit]));
    }

    #[test]
    fn a_problem_comes_with_what_puts_it_right() {
        let mut own = Own::default();
        let page = shown(&broken(Fix::Allow(Lack::Screen)));
        assert_eq!(page.words()[1], "It does not work, and this is why.");
        page.press("Allow Screen Recording", &mut own);
        assert!(matches!(own.todo.pop(), Some(Todo::Open(Window::FirstSteps))));
        let signed_out = broken(Fix::Claude(Missing::SignIn));
        shown(&signed_out).press("Sign in", &mut own);
        assert!(matches!(
            std::mem::take(&mut own.todo)[..],
            [Todo::Wish(Wish::Claude), Todo::Open(Window::FirstSteps)]
        ));
        for fix in [Fix::Again, Fix::Models] {
            shown(&broken(fix)).press("Try again", &mut own);
            assert!(matches!(own.wishes()[..], [Wish::Again]));
        }
    }

    #[test]
    fn it_says_why_live_does_not_go_on_yet_and_that_is_all() {
        let waits = View {
            live_waits: Some(Notice::new("Live waits", "The microphone is gone.")),
            ..doing(Label::Listening)
        };
        assert_eq!(shown(&waits).words()[..2], ["Waiting", "The microphone is gone."]);
        assert_eq!(
            shown(&waits).0.len(),
            shown(&ready()).0.len() + 1,
            "it goes on by itself"
        );
        let problem = broken(Fix::Again).problem;
        let words = shown(&View { problem, ..waits });
        assert!(
            !words.words().contains(&"The microphone is gone."),
            "one thing at a time"
        );
    }

    #[test]
    fn who_gets_what_is_there_to_read_before_anything_is_sent() {
        let mut own = Own::default();
        let asks = View { asks: true, ..ready() };
        shown(&asks).press("Read what is sent", &mut own);
        assert!(matches!(own.todo[..], [Todo::Open(Window::FirstSteps)]));
    }

    #[test]
    fn it_says_when_the_talk_keys_do_not_work() {
        let mut own = Own::default();
        own.keyboard.taken = vec![Shortcut::talk()];
        let page = page(&ready(), &own);
        assert!(page.words()[1].contains("⌃Space"), "{:?}", page.words());
        assert!(!page.words().contains(&"⌃Space"), "they mute nothing");
        page.press("Change it", &mut own);
        assert!(matches!(own.todo[..], [Todo::Open(Window::Settings)]));
    }
}
