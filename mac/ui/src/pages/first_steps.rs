//! The one page before the first task: what it does, who gets what, and what
//! macOS has to allow for that.

use freefall_app::{Claude, Missing, View, Way, Wish};
use freefall_data::Lack;
use freefall_stage::brand::NAME;

use crate::own::Todo;
use crate::page::{Mark, Page, Row, bare, dart, line, primary, sentence, title};

/// In the order macOS asks for it.
const NEEDS: [(Lack, &str); 3] = [
    (Lack::Microphone, "Hear you"),
    (Lack::Accessibility, "Click and type for you"),
    (Lack::Screen, "See your screen"),
];

/// Nothing can be done before they have been here. Who gets what has to be
/// known: they agree to it here.
pub fn is_needed(view: &View) -> bool {
    view.sharing.is_some() && (missing(view).is_some() || view.asks || !view.lacks.is_empty())
}

fn missing(view: &View) -> Option<Missing> {
    view.claude.as_ref()?.missing
}

pub fn page(view: &View) -> Page {
    let head = [bare(dart()).loose(), title("Tell your Mac what to do")];
    let claude = view.claude.as_ref();
    let sharing = view.sharing.as_ref();
    let sent = || Some(sharing?.sentence(&view.settings));
    let text = claude.and_then(Claude::sentence).or_else(sent);
    let text = text.map(|text| sentence(text).loose().close());
    let needs = NEEDS.map(|(lack, what_for)| need(view, lack, what_for));
    let needs = claude.map(thinks).into_iter().chain(needs);
    Page(head.into_iter().chain(text).chain(needs).chain(way_on(view)).collect())
}

fn thinks(claude: &Claude) -> Row {
    let row = line("Think with Claude Code");
    match claude {
        Claude { missing: None, .. } => row.marked(Mark::Done),
        Claude { comes: true, .. } => row.marked(Mark::Runs),
        Claude { trouble: Some(_), .. } => row.marked(Mark::Failed),
        _ => row,
    }
}

/// On the button that brings it.
pub fn bring(missing: Missing) -> &'static str {
    match missing {
        Missing::Program => "Install Claude Code",
        Missing::SignIn => "Sign in",
    }
}

fn need(view: &View, lack: Lack, what_for: &str) -> Row {
    let row = line(what_for);
    if !view.lacks.contains(&lack) {
        return row.marked(Mark::Done);
    }
    match view.asked.filter(|(asked, _)| *asked == lack) {
        Some((_, Way::Asks)) => row.marked(Mark::Runs),
        Some((_, Way::Settings | Way::Restart)) => row.marked(Mark::Failed),
        None => row,
    }
}

/// The one thing to do. `None`: all of it is done.
fn way_on(view: &View) -> Option<Row> {
    let comes = view.claude.as_ref().is_some_and(|claude| claude.comes);
    let row = match (missing(view), view.asked) {
        // It takes a while and goes on by itself, or they have macOS in front
        // of them. The window stays as high as it is.
        (Some(Missing::Program), _) if comes => line(""),
        (None, Some((_, Way::Asks))) => line(""),
        // Also while they sign in: they may have closed that page.
        (Some(missing), _) => bare(primary(bring(missing), |own| own.wish(Wish::Claude))),
        (None, Some((_, Way::Settings))) => bare(primary("Open System Settings", |own| {
            own.wish(Wish::OpenSystemSettings);
        })),
        (None, Some((_, Way::Restart))) => bare(primary(format!("Restart {NAME}"), |own| {
            own.todo.push(Todo::Restart);
        })),
        (None, None) if is_needed(view) => bare(primary("Allow", |own| {
            own.wish(Wish::Agree(true));
            own.wish(Wish::Allow);
        })),
        (None, None) => return None,
    };
    Some(row.loose())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::own::Own;
    use crate::testing::samples::{installed, offline, ready, without_claude};

    fn asked(lack: Lack, way: Way) -> View {
        View {
            asked: Some((lack, way)),
            asks: false,
            ..installed()
        }
    }

    fn marks(view: &View) -> [Option<Mark>; 3] {
        let rows = page(view).0;
        NEEDS.map(|(_, words)| rows.iter().find(|row| row.words == words).unwrap().mark)
    }

    /// The dart is one of them.
    fn controls(view: &View) -> usize {
        page(view).0.iter().map(|row| row.controls.len()).sum()
    }

    #[test]
    fn one_page_says_it_all_and_one_yes_is_for_all_of_it() {
        let mut own = Own::default();
        let page = page(&installed());
        assert_eq!(
            page.words(),
            [
                "Tell your Mac what to do",
                "Freefall listens until you mute it. It sends the words it hears and pictures of your screen to \
                 Claude, on your plan. Your voice stays on this Mac.",
                "Hear you",
                "Click and type for you",
                "See your screen",
            ]
        );
        assert_eq!((marks(&installed()), controls(&installed())), ([None; 3], 2));
        page.press("Allow", &mut own);
        assert!(matches!(own.wishes()[..], [Wish::Agree(true), Wish::Allow]));
    }

    #[test]
    fn while_macos_asks_there_is_nothing_to_press_here() {
        let mut view = asked(Lack::Accessibility, Way::Asks);
        view.lacks.remove(&Lack::Microphone);
        assert_eq!(marks(&view), [Some(Mark::Done), Some(Mark::Runs), None]);
        assert_eq!(controls(&view), 1);
    }

    #[test]
    fn a_no_can_be_changed_in_the_settings_of_macos() {
        let mut own = Own::default();
        let view = asked(Lack::Microphone, Way::Settings);
        assert_eq!((marks(&view), controls(&view)), ([Some(Mark::Failed), None, None], 2));
        page(&view).press("Open System Settings", &mut own);
        assert!(matches!(own.wishes()[..], [Wish::OpenSystemSettings]));
    }

    #[test]
    fn a_yes_that_only_a_new_start_sees_needs_one() {
        let mut own = Own::default();
        let mut view = asked(Lack::Screen, Way::Restart);
        view.lacks = [Lack::Screen].into();
        assert_eq!(marks(&view), [Some(Mark::Done), Some(Mark::Done), Some(Mark::Failed)]);
        page(&view).press("Restart Dardo", &mut own);
        assert!(matches!(own.todo[..], [Todo::Restart]));
    }

    #[test]
    fn whoever_has_no_claude_code_gets_it_first() {
        let (program, sign_in) = (Some(Missing::Program), Some(Missing::SignIn));
        let failed = Some(Mark::Failed);
        for (view, mark, button) in [
            (without_claude(program, false), None, "Install Claude Code"),
            (without_claude(program, true), Some(Mark::Runs), ""),
            (offline(), failed, "Install Claude Code"),
            (without_claude(sign_in, false), None, "Sign in"),
            (without_claude(sign_in, true), Some(Mark::Runs), "Sign in"),
        ] {
            let page = page(&view);
            let text = view.claude.as_ref().unwrap().sentence().unwrap();
            assert_eq!(page.words()[1..3], [&*text, "Think with Claude Code"]);
            assert_eq!((page.0[3].mark, marks(&view)), (mark, [None; 3]), "{text}");
            assert_eq!(controls(&view), if button.is_empty() { 1 } else { 2 }, "{text}");
            if !button.is_empty() {
                let mut own = Own::default();
                page.press(button, &mut own);
                assert!(matches!(own.wishes()[..], [Wish::Claude]));
            }
        }
    }

    #[test]
    fn then_it_goes_on_with_what_goes_where() {
        let view = without_claude(None, false);
        let rows = page(&view).0;
        assert_eq!(
            (&*rows[3].words, rows[3].mark),
            ("Think with Claude Code", Some(Mark::Done))
        );
        assert_eq!(rows[2].words, page(&installed()).0[2].words);
        assert!(page(&view).has("Allow"));
    }

    #[test]
    fn whoever_is_signed_out_later_finds_it_here() {
        let claude = without_claude(Some(Missing::SignIn), false).claude;
        let view = View { claude, ..ready() };
        assert!(is_needed(&view) && page(&view).has("Sign in"));
        assert_eq!(marks(&view), [Some(Mark::Done); 3]);
    }

    #[test]
    fn they_agree_only_to_what_they_can_read() {
        let view = View {
            sharing: None,
            ..installed()
        };
        assert!(!is_needed(&view) && controls(&view) == 1);
    }

    #[test]
    fn afterwards_it_is_only_there_to_read() {
        assert!(!is_needed(&ready()) && controls(&ready()) == 1);
        assert_eq!(marks(&ready()), [Some(Mark::Done); 3]);
        // Somebody new would get it.
        let asks = View { asks: true, ..ready() };
        assert!(is_needed(&asks) && page(&asks).has("Allow"));
    }
}
