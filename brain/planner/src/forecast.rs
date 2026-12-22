//! Where the lines of a turn will land once the lines before them have run.
//!
//! Lines are checked while the model is still writing, before the earlier
//! ones ran. The safety gate needs to know what each will hit: the element
//! under the pointer, the element with keyboard focus, the keys held down and
//! the app that keys go to. The forecast follows the lines in order. The app
//! is asked about a place that is in no table; what nobody knows stays
//! unknown.

use std::collections::BTreeSet;
use std::future::ready;
use std::sync::Arc;

use freefall_gate::keys::{is_focus_key, makes_chords};
use freefall_gate::{Landing, is_text_input, leaves_field_at, takes_text};
use freefall_kernel::Platform;
use freefall_lines::keys::{Key, is_modifier};
use freefall_lines::{Command, Deed, Effect, Element, Elements, Hold, Point, Target, Verb};
use futures_util::future::{FutureExt, LocalBoxFuture, Shared, join_all};

use crate::hands::Report;

/// An element, as soon as somebody has said which.
type Found = Shared<LocalBoxFuture<'static, Option<Arc<Element>>>>;

fn known(element: Arc<Element>) -> Found {
    ready(Some(element)).boxed_local().shared()
}

#[derive(Debug, Clone, Default)]
pub struct Planned {
    targets: Vec<Found>,
    held: BTreeSet<Hold>,
    app: Option<String>,
    /// Where a `hold mouse` line presses the button.
    pub presses_at: Option<Point>,
}

impl Planned {
    /// Where it lands, once the app has said what is there.
    pub async fn landing(&self) -> Landing {
        let targets = join_all(self.targets.iter().cloned()).await;
        Landing {
            targets: targets.into_iter().flatten().collect(),
            held: self.held.clone(),
            app: self.app.clone(),
        }
    }
}

#[derive(Debug)]
pub struct Forecast {
    platform: Platform,
    pointer: Option<Point>,
    focus: Option<Found>,
    /// A line planned this turn moves focus: the client's report is old.
    report_is_old: bool,
    held: BTreeSet<Hold>,
    app: Option<String>,
}

impl Forecast {
    /// `platform`: whose shortcuts the lines press.
    pub fn new(platform: Platform) -> Forecast {
        Forecast {
            platform,
            pointer: None,
            focus: None,
            report_is_old: false,
            held: BTreeSet::new(),
            app: None,
        }
    }

    /// Other lines ran before, and the user may have done anything since. The
    /// field that they left has the keys until the app says more.
    pub fn new_run(&mut self, report: &Report) {
        self.pointer = None;
        if report.focus.is_some() {
            self.focus = None;
        }
    }

    /// The planned lines ran: start from what is held and in front now.
    pub fn new_turn(&mut self, held: BTreeSet<Hold>, app: Option<String>) {
        self.report_is_old = false;
        self.held = held;
        self.app = app;
    }

    /// The held button went back to where it was pressed.
    pub fn pointer_moved(&mut self, to: Point) {
        self.pointer = Some(to);
    }

    /// A line did not run after all: the focus it planned never happened, and
    /// the mouse button it was to hold is up.
    pub fn did_not_run(&mut self, cmd: &Command) {
        if moves_focus(cmd, self.platform) {
            self.focus = None;
        }
        if let Verb::Hold(button @ Hold::Mouse(_)) = &cmd.verb {
            self.held.remove(button);
        }
    }

    /// Where `cmd` lands. Call once per line, in order: it also moves the
    /// forecast past the line. `ask` asks the app what is at a place.
    pub fn plan(
        &mut self,
        cmd: &Command,
        elements: Option<&Elements>,
        report: &Report,
        ask: impl FnOnce(Point) -> LocalBoxFuture<'static, Option<Arc<Element>>>,
    ) -> Planned {
        let held = self.held.clone();
        let app = self.app.clone();
        let listed = |at| Some(elements?.at(at)?.element);
        let hit = cmd.point().and_then(listed);
        let targets = match self.presses(cmd) {
            Some(at) => vec![listed(at).map_or_else(|| ask(at).shared(), known)],
            None => self.with_keys(cmd, report),
        };
        let focus = self.focused(report).into_iter().next();
        let focus = focus.and_then(|found| found.now_or_never().flatten());
        let clicks_keep_app = report.clicks_keep_app;
        if !keeps_app(cmd, hit.as_deref(), focus.as_deref(), &held, clicks_keep_app) {
            self.app = None;
        }
        self.advance(cmd, &targets, report);
        let presses_at = cmd.holds_mouse().then_some(self.pointer).flatten();
        Planned {
            targets,
            held,
            app,
            presses_at,
        }
    }

    /// Where a line presses or lets go of something: a click, a drop, or the
    /// pointer when the button goes down or up (it fires where it is
    /// released).
    fn presses(&self, cmd: &Command) -> Option<Point> {
        let is_button = |hold: &Hold| matches!(hold, Hold::Mouse(_));
        match &cmd.verb {
            Verb::Click { .. } | Verb::Double(_) | Verb::Drag { .. } => cmd.end_point(),
            Verb::Hold(what) | Verb::Release(Some(what)) if is_button(what) => self.pointer,
            Verb::Release(None) if self.held.iter().any(is_button) => self.pointer,
            _ => None,
        }
    }

    /// The focused element, for Space, Return and typed text. Letters alone
    /// press nothing: they only count in a text field.
    fn with_keys(&self, cmd: &Command, report: &Report) -> Vec<Found> {
        match &cmd.verb {
            Verb::Type(text) if text.contains([' ', '\n', '\r']) => self.focused(report),
            Verb::Type(_) => self.focused(report).iter().map(if_field).collect(),
            _ if is_focus_key(cmd) => self.focused(report),
            _ => vec![],
        }
    }

    /// What Space or Return would press: the planned focus and, unless a line
    /// planned since may have moved it, the client's report. Both are checked:
    /// a fresh report of button "Delete selected" asks even when an earlier
    /// turn planned focus on a text field.
    fn focused(&self, report: &Report) -> Vec<Found> {
        let reported = report.focus.clone().filter(|_| !self.report_is_old);
        self.focus.clone().into_iter().chain(reported.map(known)).collect()
    }

    fn advance(&mut self, cmd: &Command, targets: &[Found], report: &Report) {
        match &cmd.verb {
            Verb::Move(_) | Verb::Click { .. } | Verb::Double(_) | Verb::Drag { .. } | Verb::Scroll { .. } => {
                self.pointer = cmd.end_point();
            }
            Verb::Hold(what) => drop(self.held.insert(*what)),
            Verb::Release(Some(what)) => drop(self.held.remove(what)),
            Verb::Release(None) => self.held.clear(),
            _ => {}
        }
        if moves_focus(cmd, self.platform) {
            self.focus = self.focus_after(cmd, targets, report);
            self.report_is_old = true;
        }
    }

    fn focus_after(&self, cmd: &Command, targets: &[Found], report: &Report) -> Option<Found> {
        let own = |target: &Target| known(target.element.clone());
        match &cmd.verb {
            // A typed Tab or Escape can move focus to a control nobody can name.
            Verb::Type(text) | Verb::Use(_, Deed::Type(text)) if leaves_field_at(text).is_some() => None,
            Verb::Use(target, Deed::Focus | Deed::Type(_)) => Some(own(target)),
            Verb::Type(_) => self.focused(report).first().cloned(),
            // A text field keeps focus once clicked; a button may open a
            // dialog whose default button takes it.
            Verb::Use(target, Deed::Press) => Some(if_field(&own(target))),
            Verb::Click { .. } | Verb::Double(_) => targets.first().map(if_field),
            _ if is_focus_key(cmd) => targets.first().map(if_field),
            Verb::Press(keys) if edits(keys, self.platform) => self.focused(report).first().map(if_field),
            _ => None,
        }
    }
}

/// It keeps the keys, and text goes into it.
fn if_field(found: &Found) -> Found {
    let found = found.clone().map(|element| element.filter(|e| takes_text(e)));
    found.boxed_local().shared()
}

/// Keys that move the caret of a text field or change its text. Elsewhere they
/// walk through a list or a menu.
fn edits(keys: &[Key], platform: Platform) -> bool {
    const KEYS: &[Key] = &[
        "left",
        "right",
        "up",
        "down",
        "home",
        "end",
        "pageup",
        "pagedown",
        "delete",
        "forwarddelete",
    ];
    // The others switch desktops, snap windows or go back a page.
    let modifiers: &[Key] = match platform {
        Platform::Macos => &["shift", "option", "cmd"],
        _ => &["shift", "control"],
    };
    keys.iter().all(|key| KEYS.contains(key) || modifiers.contains(key))
}

/// Select all, cut, copy, paste or undo. They act where the focus is.
fn is_edit_menu(keys: &[Key], platform: Platform) -> bool {
    let modifier = match platform {
        Platform::Macos => "cmd",
        _ => "control",
    };
    matches!(keys, [held, "a" | "x" | "c" | "v" | "z"] if *held == modifier)
}

/// A line after which keyboard focus may be somewhere else: the client's last
/// focus report does not count until a newer one arrives.
pub fn moves_focus(cmd: &Command, platform: Platform) -> bool {
    match &cmd.verb {
        Verb::Click { .. } | Verb::Double(_) | Verb::Drag { .. } | Verb::Use(..) => true,
        Verb::Open(_) | Verb::Type(_) | Verb::Release(None) => true,
        // Any key but a lone modifier: arrows move through a dialog's buttons,
        // Escape closes a sheet, a letter with Cmd held may open a window.
        Verb::Hold(Hold::Key(key)) | Verb::Release(Some(Hold::Key(key))) => !is_modifier(key),
        Verb::Hold(Hold::Mouse(_)) | Verb::Release(Some(Hold::Mouse(_))) => true,
        Verb::Press(keys) => !keys.iter().all(|key| is_modifier(key)) && !is_edit_menu(keys, platform),
        _ => false,
    }
}

/// A line after which keys surely still go to the same app. In Background
/// mode keys go to the app last pointed at, so even a scroll over another
/// window moves them; in Drive a click on a covered part of a window brings
/// the other window forward.
fn keeps_app(
    cmd: &Command,
    hit: Option<&Element>,
    focus: Option<&Element>,
    held: &BTreeSet<Hold>,
    clicks_keep_app: bool,
) -> bool {
    if held.iter().any(|held| makes_chords(held.name())) {
        return false;
    }
    match &cmd.verb {
        Verb::Move(_) | Verb::Scroll { .. } => hit.is_some(),
        Verb::Type(_) => true,
        Verb::Click { .. } | Verb::Double(_) => clicks_keep_app && hit.is_some_and(is_text_input),
        Verb::Use(target, _) => clicks_keep_app && is_text_input(&target.element),
        Verb::Press(keys) => !keys.iter().any(|key| makes_chords(key)) && focus.is_some_and(is_text_input),
        _ => matches!(cmd.effect(), Effect::Shows | Effect::None),
    }
}

#[cfg(test)]
mod tests {
    use freefall_lines::Area;

    use super::*;
    use crate::testing::{element, line, line_in, listed};

    /// A field and a button inside a group: the smaller one wins.
    fn form() -> Elements {
        let at = |role, title, y, w, h| Element {
            area: Area { x: 0, y, w, h },
            ..element(role, title)
        };
        listed([
            at("AXTextField", "To", 0, 100, 20),
            at("AXButton", "Send", 50, 40, 20),
            at("AXGroup", "Form", 0, 500, 500),
        ])
    }

    /// The app says that this has the focus.
    fn focus_on(role: &str, title: &str) -> Report {
        Report {
            focus: Some(element(role, title).into()),
            ..Report::default()
        }
    }

    fn forecast() -> Forecast {
        Forecast::new(Platform::Macos)
    }

    /// Nobody asked waits for anything here.
    fn landing(planned: &Planned) -> Landing {
        planned.landing().now_or_never().unwrap()
    }

    fn names(planned: &Planned) -> Vec<String> {
        let targets = landing(planned).targets;
        targets.iter().map(|element| element.title.clone()).collect()
    }

    /// The app sees nothing there either.
    fn nothing(_: Point) -> LocalBoxFuture<'static, Option<Arc<Element>>> {
        ready(None).boxed_local()
    }

    /// Plan the lines in order; the targets of the last one.
    fn last_targets(lines: &[&str], report: &Report) -> Vec<String> {
        let (form, mut forecast) = (form(), forecast());
        let mut planned = Planned::default();
        for text in lines {
            planned = forecast.plan(&line_in(text, &form), Some(&form), report, nothing);
        }
        names(&planned)
    }

    #[test]
    fn names_what_each_line_lands_on() {
        let nothing = Report::default();
        for (lines, target) in [
            (&["click 10 55"][..], "Send"),
            (&["drag 300 300 10 55"], "Send"),
            (&["click 300 300"], "Form"),
            (&["move 10 55", "hold mouse"], "Send"),
            (&["move 10 55", "hold mouse", "move 300 300", "release mouse"], "Form"),
            (&["move 10 55", "hold mouse", "release all"], "Send"),
            (&["click 10 10", "press return"], "To"),
            (&["type #1 \"hi\"", "press return"], "To"),
            (&["focus #2", "press space"], "Send"),
            (&["click 10 10", "type \"a b\""], "To"),
            (&["click 10 10", "type \"ab\""], "To"),
        ] {
            assert_eq!(last_targets(lines, &nothing), [target], "{lines:?}");
        }
    }

    /// Plan the lines while the app says `there` is everywhere: the places it
    /// was asked about, and the targets of the last line.
    fn asking(lines: &[&str], elements: Option<&Elements>, there: &Element) -> (Vec<Point>, Vec<String>) {
        let mut asked = vec![];
        let mut forecast = forecast();
        let mut planned = Planned::default();
        for text in lines {
            planned = forecast.plan(&line(text), elements, &Report::default(), |at| {
                asked.push(at);
                ready(Some(there.clone().into())).boxed_local()
            });
        }
        (asked, names(&planned))
    }

    #[test]
    fn the_app_is_asked_what_a_line_presses_that_is_in_no_table() {
        let form = form();
        let button = element("AXButton", "Reply");
        for (lines, elements, at, targets) in [
            (&["click 900 700"][..], Some(&form), Some((900, 700)), &["Reply"][..]),
            (&["drag 10 55 900 700"], Some(&form), Some((900, 700)), &["Reply"]),
            (
                &["move 900 700", "hold mouse"],
                Some(&form),
                Some((900, 700)),
                &["Reply"],
            ),
            (&["click 10 55"], None, Some((10, 55)), &["Reply"]),
            (&["click 10 55"], Some(&form), None, &["Send"]),
            (&["move 900 700"], Some(&form), None, &[]),
            (&["press return"], Some(&form), None, &[]),
        ] {
            let (asked, names) = asking(lines, elements, &button);
            assert_eq!(asked, Vec::from_iter(at), "{lines:?}");
            assert_eq!(names, targets, "{lines:?}");
        }
    }

    #[test]
    fn a_text_field_that_only_the_app_knows_keeps_the_focus_of_a_click() {
        let field = element("AXTextArea", "Write a reply");
        for after in [
            &["type \"a b\""][..],
            &["type \"ab\""],
            &["type \"a b\"", "press return"],
            &["press return", "press space"],
        ] {
            let lines = [&["click 900 700"], after].concat();
            assert_eq!(asking(&lines, None, &field).1, ["Write a reply"], "{lines:?}");
            // What a button opens may take it.
            let button = element("AXButton", "Reply");
            assert!(asking(&lines, None, &button).1.is_empty(), "{lines:?}");
        }
        assert!(
            asking(&["click 900 700", "press tab", "press return"], None, &field)
                .1
                .is_empty()
        );
    }

    #[test]
    fn editing_leaves_the_focus_in_its_field() {
        let after = |keys: &str, role: &str, platform| {
            let mut forecast = Forecast::new(platform);
            let reported = focus_on(role, "To");
            forecast.plan(&line(&format!("press {keys}")), None, &reported, nothing);
            names(&forecast.plan(&line("type \"a b\""), None, &reported, nothing))
        };
        let (field, list) = ("AXTextField", "AXTable");
        let (mac, windows) = (Platform::Macos, Platform::Windows);
        for (keys, role, platform, knows) in [
            ("left", field, mac, true),
            ("shift+option+left", field, mac, true),
            ("cmd+right", field, mac, true),
            ("delete", field, mac, true),
            ("cmd+a", field, mac, true),
            ("ctrl+a", field, windows, true),
            ("ctrl+shift+left", field, windows, true),
            // The caret of a list is its focus.
            ("down", list, mac, false),
            ("cmd+a", list, mac, true),
            ("cmd+shift+a", field, mac, false),
            ("cmd+c+v", field, mac, false),
            ("ctrl+left", field, mac, false),
            ("cmd+left", field, windows, false),
            ("cmd+a", field, windows, false),
            ("tab", field, mac, false),
            ("escape", field, mac, false),
            ("cmd+f", field, mac, false),
        ] {
            assert_eq!(
                !after(keys, role, platform).is_empty(),
                knows,
                "{keys} in {role} on {platform:?}"
            );
        }
    }

    #[test]
    fn letters_press_no_button() {
        for (line, role, targets) in [
            ("type \"ab\"", "AXButton", &[][..]),
            ("type \"ab\"", "AXTextField", &["Delete"]),
            ("type \"ab\"", "AXSecureTextField", &["Delete"]),
            ("type \"a b\"", "AXButton", &["Delete"]),
        ] {
            assert_eq!(
                last_targets(&[line], &focus_on(role, "Delete")),
                targets,
                "{line} on {role}"
            );
        }
    }

    #[test]
    fn focus_is_unknown_after_a_line_that_may_move_it() {
        let nothing = Report::default();
        for between in [
            "press #2",
            "click 10 55",
            "press tab",
            "press cmd+n",
            "press cmd+space",
            "type \"a\\tb\"",
            "open \"Notes\"",
            "hold a",
        ] {
            let got = last_targets(&["click 10 10", between, "press return"], &nothing);
            assert!(got.is_empty(), "after {between}: {got:?}");
        }
        assert_eq!(
            last_targets(&["click 10 10", "press shift", "press return"], &nothing),
            ["To"]
        );
    }

    #[test]
    fn the_clients_report_counts_until_a_line_moves_focus() {
        let reported = focus_on("AXButton", "Delete");
        assert_eq!(last_targets(&["press return"], &reported), ["Delete"]);
        assert_eq!(
            last_targets(&["press tab", "press return"], &reported),
            Vec::<String>::new()
        );
        let (form, mut forecast) = (form(), forecast());
        forecast.plan(&line_in("click 10 10", &form), Some(&form), &reported, nothing);
        forecast.new_turn(BTreeSet::new(), None);
        assert_eq!(
            names(&forecast.plan(&line("press return"), Some(&form), &reported, nothing)),
            ["To", "Delete"]
        );
    }

    #[test]
    fn a_click_leaves_the_keys_in_a_password_field() {
        let form = listed([element("AXSecureTextField", "Code")]);
        let silent = Report::default();
        let mut forecast = forecast();
        let mut next = |text: &str| names(&forecast.plan(&line_in(text, &form), Some(&form), &silent, nothing));
        assert_eq!(next("press #1"), Vec::<String>::new());
        assert_eq!(next("type \"ab\""), ["Code"]);
        assert_eq!(next("press return"), ["Code"]);
    }

    #[test]
    fn typing_leaves_the_keys_where_the_app_says_they_are() {
        for role in ["AXTextArea", "AXButton"] {
            for typed in ["type \"ab\"", "type \"a b\""] {
                let targets = last_targets(&[typed, "press return"], &focus_on(role, "Message"));
                assert_eq!(targets, ["Message"], "{typed} on {role}");
            }
        }
    }

    #[test]
    fn the_field_that_the_last_run_left_counts_until_the_app_says_more() {
        let (form, mut forecast) = (form(), forecast());
        let mut next = |text: &str, report: &Report| {
            forecast.new_run(report);
            forecast.new_turn(BTreeSet::new(), None);
            forecast.plan(&line(text), Some(&form), report, nothing)
        };
        let silent = Report::default();
        next("click 10 10", &silent);
        assert_eq!(names(&next("press return", &silent)), ["To"]);
        // The user may have moved the pointer since.
        assert_eq!(next("hold mouse", &silent).presses_at, None);
        next("click 10 10", &silent);
        let reported = focus_on("AXSearchField", "Search");
        assert_eq!(names(&next("press return", &reported)), ["Search"]);
    }

    #[test]
    fn a_line_that_did_not_run_leaves_focus_unknown() {
        let (form, mut forecast) = (form(), forecast());
        let click = line("click 10 10");
        forecast.plan(&click, Some(&form), &Report::default(), nothing);
        forecast.did_not_run(&click);
        let after = forecast.plan(&line("press return"), Some(&form), &Report::default(), nothing);
        assert!(names(&after).is_empty());
    }

    #[test]
    fn follows_the_held_keys() {
        let mut forecast = forecast();
        let mut held = |text: &str| {
            let planned = forecast.plan(&line(text), None, &Report::default(), nothing);
            let held = landing(&planned).held;
            held.into_iter().map(Hold::name).collect::<Vec<_>>().join("+")
        };
        assert_eq!(held("hold cmd"), "");
        assert_eq!(held("hold shift"), "cmd");
        assert_eq!(held("press return"), "cmd+shift");
        assert_eq!(held("release cmd"), "cmd+shift");
        assert_eq!(held("release all"), "shift");
        assert_eq!(held("wait 1"), "");
    }

    #[test]
    fn knows_where_the_button_goes_down() {
        let mut forecast = forecast();
        let mut presses = |text: &str| forecast.plan(&line(text), None, &Report::default(), nothing).presses_at;
        assert_eq!(presses("hold mouse"), None);
        assert_eq!(presses("move 5 6"), None);
        assert_eq!(presses("hold mouse"), Some((5, 6)));
    }

    #[test]
    fn the_app_in_front_is_unknown_after_a_line_that_may_change_it() {
        let form = form();
        let app_after = |lines: &[&str], clicks_keep_app| {
            let mut forecast = forecast();
            forecast.new_turn(BTreeSet::new(), Some("com.apple.Notes".into()));
            let reported = Report {
                clicks_keep_app,
                ..Report::default()
            };
            for text in lines {
                forecast.plan(&line_in(text, &form), Some(&form), &reported, nothing);
            }
            landing(&forecast.plan(&line("wait 1"), Some(&form), &reported, nothing)).app
        };
        for (lines, clicks_keep_app, same) in [
            (&["type \"x\""][..], false, true),
            (&["scroll 10 10 0 5"], false, true),
            (&["scroll 900 700 0 5"], false, false),
            (&["click 10 10"], true, true),
            (&["click 10 10"], false, false),
            (&["click 10 55"], true, false),
            (&["click 10 10", "press return"], true, true),
            (&["press return"], true, false),
            (&["point 900 700", "circle 9 9 5", "say \"Here.\""], true, true),
            (&["click 10 10", "press cmd+w"], true, false),
            (&["click 10 10", "press rightcmd+tab"], true, false),
            (&["hold cmd", "type \"w\""], true, false),
            (&["open \"Mail\""], true, false),
        ] {
            assert_eq!(app_after(lines, clicks_keep_app).is_some(), same, "{lines:?}");
        }
    }

    #[test]
    fn keys_in_a_field_that_the_app_named_stay_in_that_app() {
        for (role, lines, same) in [
            ("AXTextArea", ["press return", "press down"], true),
            ("AXTextArea", ["press return", "press cmd+n"], false),
            ("AXButton", ["press space", "press down"], false),
        ] {
            let mut forecast = forecast();
            forecast.new_turn(BTreeSet::new(), Some("com.apple.Notes".into()));
            let reported = focus_on(role, "Note");
            for text in lines {
                forecast.plan(&line(text), None, &reported, nothing);
            }
            let returns = landing(&forecast.plan(&line("press return"), None, &reported, nothing));
            assert_eq!(returns.app.is_some(), same, "{lines:?} in {role}");
        }
    }
}
