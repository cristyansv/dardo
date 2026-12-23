//! The box that opens from the menu bar: how things are, what is wrong if
//! anything is, and a few rows as in a menu.

use freefall_app::{Fix, Status, View, Wish};
use freefall_protocol::Mode;

use super::first_steps;
use super::how::how;
use super::talk_keys;
use super::tokens::used_today;
use super::version::in_short;
use crate::own::{Own, Todo, Window};
use crate::page::{Light, Mark, Page, Row, bare, label, line, primary, sentence, turns};

/// What each of the two switches is for: whether it hears, and how it works.
/// One can have both.
const LIVE: &str = "It listens all the time, so just talk.\nOff, it hears nothing.";
const BACKGROUND: &str = "It works behind your windows, and you\nkeep your mouse and your keyboard.";

pub fn page(view: &View, own: &Own) -> Page {
    let how = line(how(view)).marked(Mark::Dart(light(view.status())));
    let (how, wrong) = if first_steps::is_needed(view) {
        // That page says what they have to do, and has the button for it.
        (how.opens(|own| own.open(Window::FirstSteps)), vec![])
    } else {
        (how, what_is_wrong(view))
    };
    // A tap of these keys does the same as the switch.
    let (keys, trouble) = match talk_keys(view, own) {
        Ok(keys) => (keys.to_string(), vec![]),
        Err(trouble) => (String::new(), trouble),
    };
    let live = turns("Live", view.settings.live, |on, own| own.wish(Wish::Live(on)));
    let live = live.noted(keys).explained(LIVE);
    let is_behind = view.settings.mode == Mode::Background;
    let background = turns("Background", is_behind, stay_behind).explained(BACKGROUND);
    let settings = line("Settings").noted(in_short(view));
    let settings = settings.opens(|own| own.open(Window::Settings));
    let quit = line("Quit").opens(|own| own.todo.push(Todo::Quit));
    let last = records(view).into_iter().chain(used_today(view, own));
    let last = last.chain([settings, quit]);
    let last = last.enumerate().map(|(place, row)| match place {
        0 => row.apart(),
        _ => row.close(),
    });
    let above = [how].into_iter().chain(wrong).chain(trouble);
    Page(above.chain([live.apart(), background.close()]).chain(last).collect())
}

/// Nobody has to look for it in the settings: it is their voice, and that of
/// whoever is near them.
fn records(view: &View) -> Option<Row> {
    let records = || label("Records your voice").opens(|own| own.open(Window::Settings));
    view.settings.records_voice.then(records)
}

fn light(status: Status) -> Light {
    match status {
        Status::Listening | Status::Thinking | Status::Working => Light::Bright,
        Status::NeedsYou | Status::Asking => Light::Waits,
        Status::Offline => Light::Offline,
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

/// In a sentence, and under it a button if it does not go on by itself.
fn what_is_wrong(view: &View) -> Vec<Row> {
    let Some(problem) = &view.problem else {
        let waits = view.live_waits.iter();
        return waits.map(|why| sentence(&why.full)).collect();
    };
    let button = match problem.fix {
        Fix::OpenSettings => primary("Open System Settings", |own| own.wish(Wish::OpenSystemSettings)),
        _ => primary("Try again", |own| own.wish(Wish::Again)),
    };
    vec![sentence(&problem.notice.full), bare(button)]
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_app::{Missing, Notice, Problem, Settings, Talk, Update};
    use freefall_protocol::Label;
    use freefall_protocol::brain::Tokens;

    use super::*;
    use crate::testing::samples::{
        NOW, blind, installed, on_a_call, ready, release, without_claude, without_internet,
    };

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
            let switches = ["Live", "Control twice", LIVE, "Background", BACKGROUND];
            [&["Listening"][..], &switches, &["Settings", version, "Quit"]].concat()
        };
        assert_eq!(shown(&ready()).words(), words("1.2.3"));
        let update = Some(Update::Coming(release()));
        assert_eq!(shown(&View { update, ..ready() }).words(), words("Updating to 9.0.1"));
        let used = Tokens {
            input: 1_234_000,
            cached: 1_100_000,
            output: 34_000,
            microdollars: 986_000,
            unpriced: 0,
        };
        let tokens = Some((used, NOW));
        let mut all = words("1.2.3");
        all.splice(6..6, ["Tokens today", "1.2M in, 34k out, about $0.99"]);
        assert_eq!(shown(&View { tokens, ..ready() }).words(), all);
        let settings = Settings {
            records_voice: true,
            ..Settings::default()
        };
        all.splice(6..6, ["Records your voice"]);
        let page = shown(&View {
            tokens,
            ..with(settings)
        });
        assert_eq!(page.words(), all);
        let mut own = Own::default();
        page.open("Records your voice", &mut own);
        assert!(matches!(own.todo[..], [Todo::Open(Window::Settings)]));
    }

    #[test]
    fn it_begins_with_how_things_are() {
        for (view, light, words) in [
            (ready(), Light::Bright, "Listening"),
            (muted(), Light::Off, "Muted"),
            (on_a_call(), Light::Off, "Zoom uses the microphone"),
            (doing(Label::Thinking), Light::Bright, "Thinking"),
            (doing(Label::Working), Light::Bright, "Working"),
            (doing(Label::Asking), Light::Waits, "Waiting for you"),
            (broken(Fix::Again), Light::Waits, "Needs you"),
            (doing(Label::Listening), Light::Off, "Starting"),
            (View::default(), Light::Off, "Starting"),
            (without_internet(), Light::Offline, "No internet"),
        ] {
            let first = &shown(&view).0[0];
            assert_eq!((&*first.words, first.mark), (words, Some(Mark::Dart(light))));
        }
    }

    #[test]
    fn live_is_as_they_left_it_whatever_goes_on() {
        assert!(shown(&ready()).is_on("Live") && !shown(&muted()).is_on("Live"));
        assert!(shown(&on_a_call()).is_on("Live"), "nobody muted it");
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
    fn what_the_first_page_is_for_stands_there_and_its_first_row_opens_it() {
        for view in [installed(), without_claude(Some(Missing::SignIn), false), blind()] {
            let mut own = Own::default();
            let page = shown(&view);
            assert_eq!(page.0.len(), shown(&ready()).0.len(), "{:?}", page.words());
            page.open("Needs you", &mut own);
            assert!(matches!(own.todo[..], [Todo::Open(Window::FirstSteps)]));
        }
        assert!(shown(&ready()).0[0].press.is_none(), "they are done with it");
    }

    #[test]
    fn a_problem_comes_with_what_puts_it_right() {
        let mut own = Own::default();
        for fix in [Fix::Again, Fix::Models] {
            let page = shown(&broken(fix));
            assert_eq!(page.words()[1], "It does not work, and this is why.");
            page.press("Try again", &mut own);
            assert!(matches!(own.wishes()[..], [Wish::Again]));
        }
        shown(&broken(Fix::OpenSettings)).press("Open System Settings", &mut own);
        assert!(matches!(own.wishes()[..], [Wish::OpenSystemSettings]));
    }

    #[test]
    fn it_says_why_live_does_not_go_on_yet_and_that_is_all() {
        let waits = View {
            live_waits: Some(Notice::new("Live waits", "The microphone is gone.")),
            ..doing(Label::Listening)
        };
        assert_eq!(
            shown(&waits).words()[..2],
            ["Can't hear you", "The microphone is gone."]
        );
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
    fn it_says_when_the_talk_keys_do_not_work() {
        let mut own = Own::default();
        own.keyboard.dictates = true;
        let page = page(&ready(), &own);
        assert!(page.words()[1].contains("Control twice"), "{:?}", page.words());
        assert!(!page.words().contains(&"Control twice"), "it does something else too");
        page.press("Change it", &mut own);
        assert!(matches!(own.todo[..], [Todo::Open(Window::Settings)]));
    }
}
