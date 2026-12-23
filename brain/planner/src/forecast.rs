//! Where the lines of a turn will land once the lines before them have run.
//!
//! Lines are checked while the model is still writing, before the earlier
//! ones ran. The safety gate needs to know what each will hit: the element
//! under the pointer, the element with keyboard focus and the keys held down.
//! The forecast follows the lines in order. The app is asked what is at a place
//! that is in no table, and what has the keys while no line on its way moves
//! them; what nobody knows stays unknown.

use std::collections::BTreeSet;
use std::future::ready;
use std::sync::Arc;

use freefall_gate::keys::{is_delete_key, is_focus_key};
use freefall_gate::{Landing, keeps_return, leaves_field_at, takes_text};
use freefall_kernel::Platform;
use freefall_lines::keys::{Key, has_line_break, is_modifier};
use freefall_lines::{Command, Deed, Element, Elements, Hold, Point, Target, Verb};
use futures_util::future::{FutureExt, LocalBoxFuture, Shared, join_all};

use crate::hands::Report;

/// A sheet gets one text after another. Whoever types another one there within so
/// many seconds has seen that it takes them.
const HAS_SEEN_IT_FOR: f64 = 30.0;

/// What the app says, when it is asked.
type Asked = LocalBoxFuture<'static, Option<Arc<Element>>>;

/// An element, as soon as somebody has said which.
type Found = Shared<Asked>;

fn known(element: Arc<Element>) -> Found {
    ready(Some(element)).boxed_local().shared()
}

/// The app is asked only when the first is nobody.
fn or_else(first: Option<Found>, second: Found) -> Found {
    let found = async {
        let first = match first {
            Some(first) => first.await,
            None => None,
        };
        match first {
            None => second.await,
            known => known,
        }
    };
    found.boxed_local().shared()
}

/// What the app is asked about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Where {
    /// What a click there would press.
    Under(Point),
    /// What has the keys.
    Keys,
}

#[derive(Debug, Clone, Default)]
pub struct Planned {
    targets: Vec<Found>,
    /// What has the keys when it types.
    typed_into: Vec<Found>,
    held: BTreeSet<Hold>,
    /// Where a `hold mouse` line presses the button.
    pub presses_at: Option<Point>,
    /// It uses the keys, and a line on its way moves them.
    is_early: bool,
}

impl Planned {
    /// In its turn the app has to say what has the keys: nobody could before, or
    /// it takes no text and one is typed.
    pub async fn waits_for_the_keys(&self) -> bool {
        let keys = join_all(self.typed_into.iter().cloned()).await;
        let misses_a_text = keys.iter().flatten().any(|element| takes_no_text(element));
        misses_a_text || (self.is_early && self.landing().await.targets.is_empty())
    }

    /// Where it lands, once the app has said what is there.
    pub async fn landing(&self) -> Landing {
        let mut targets = vec![];
        for found in join_all(self.targets.iter().cloned()).await.into_iter().flatten() {
            if !targets.contains(&found) {
                targets.push(found);
            }
        }
        Landing {
            targets,
            held: self.held.clone(),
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
    /// The last text that went into something whose app does not say that it takes
    /// one, and when.
    unsure: Option<Unsure>,
}

#[derive(Debug)]
struct Unsure {
    into: Arc<Element>,
    text: String,
    at: f64,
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
            unsure: None,
        }
    }

    /// This text went `into` something, and its app does not say that it takes
    /// one. Whether anybody has to look if it is there, before the next line runs.
    /// Whoever types the same once more did not find it.
    pub fn needs_a_look(&mut self, text: &str, into: Arc<Element>, now: f64) -> bool {
        let is_seen = |last: Unsure| {
            (&last.into.role, &last.into.app) == (&into.role, &into.app)
                && last.text != text
                && now - last.at < HAS_SEEN_IT_FOR
        };
        let is_seen = self.unsure.take().is_some_and(is_seen);
        self.unsure = Some(Unsure {
            into,
            text: text.to_owned(),
            at: now,
        });
        !is_seen
    }

    /// Other lines ran before, and the user may have done anything since. The
    /// field that they left has the keys until the app says more.
    pub fn new_run(&mut self, report: &Report) {
        self.pointer = None;
        if report.is_new {
            self.focus = None;
        }
    }

    /// The planned lines ran: start from what is held now.
    pub fn new_turn(&mut self, held: BTreeSet<Hold>) {
        self.report_is_old = false;
        self.held = held;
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
    /// forecast past the line. `ask` asks the app.
    pub fn plan(
        &mut self,
        cmd: &Command,
        elements: Option<&Elements>,
        report: &Report,
        ask: impl FnOnce(Where) -> Asked,
    ) -> Planned {
        let held = self.held.clone();
        let listed = |at| Some(elements?.at(at)?.element);
        let mut keys = self.focused(report);
        let is_early = uses_keys(cmd) && self.report_is_old;
        let targets = match self.presses(cmd) {
            Some(at) => vec![listed(at).map_or_else(|| ask(Where::Under(at)).shared(), known)],
            None if uses_keys(cmd) => {
                // Once a line is on its way that moves them, the app would say
                // where they were.
                if report.focus.is_none() && !self.report_is_old {
                    let told = ask(Where::Keys).shared();
                    keys = vec![or_else(self.focus.clone(), told.clone())];
                    // Text only needs a field. What a key presses is checked
                    // against both: they may have left the field since.
                    keys.extend(cmd.typed().is_none_or(has_line_break).then_some(told));
                }
                match cmd.typed() {
                    // Letters alone press nothing: they only count in a text
                    // field.
                    Some(text) if !text.contains(' ') && !has_line_break(text) => keys.iter().map(if_field).collect(),
                    _ => keys.clone(),
                }
            }
            None => vec![],
        };
        self.advance(cmd, &targets, &keys);
        let presses_at = cmd.holds_mouse().then_some(self.pointer).flatten();
        Planned {
            targets,
            typed_into: if types_a_text(cmd) { keys } else { vec![] },
            held,
            presses_at,
            is_early,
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

    /// What Space or Return would press: the planned focus and, unless a line
    /// planned since may have moved it, the client's report. Both are checked:
    /// a fresh report of button "Delete selected" asks even when an earlier
    /// turn planned focus on a text field.
    fn focused(&self, report: &Report) -> Vec<Found> {
        let reported = report.focus.clone().filter(|_| !self.report_is_old);
        self.focus.clone().into_iter().chain(reported.map(known)).collect()
    }

    fn advance(&mut self, cmd: &Command, targets: &[Found], keys: &[Found]) {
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
            self.focus = self.focus_after(cmd, targets, keys);
            self.report_is_old = true;
        }
    }

    /// `keys`: what has them before the line.
    fn focus_after(&self, cmd: &Command, targets: &[Found], keys: &[Found]) -> Option<Found> {
        let own = |target: &Target| known(target.element.clone());
        match &cmd.verb {
            // A typed Tab or Escape can move focus to a control nobody can name.
            Verb::Type(text) | Verb::Use(_, Deed::Type(text)) if leaves_field_at(text).is_some() => None,
            Verb::Use(target, Deed::Focus | Deed::Type(_)) => Some(own(target)),
            Verb::Type(text) if has_line_break(text) => keys.first().map(if_keeps_return),
            Verb::Type(_) => keys.first().cloned(),
            // A text field keeps focus once clicked; a button may open a
            // dialog whose default button takes it.
            Verb::Use(target, Deed::Press) => Some(if_field(&own(target))),
            Verb::Click { .. } | Verb::Double(_) => targets.first().map(if_field),
            _ if cmd.presses_return() => targets.first().map(if_keeps_return),
            _ if is_focus_key(cmd) => targets.first().map(if_field),
            Verb::Press(pressed) if edits(pressed, self.platform) => keys.first().map(if_field),
            _ => None,
        }
    }
}

/// What it types into whatever has the keys, when that is more than a Tab or a
/// Return.
pub fn text_of(cmd: &Command) -> Option<&str> {
    match &cmd.verb {
        Verb::Type(text) if !text.trim().is_empty() => Some(text),
        _ => None,
    }
}

pub fn types_a_text(cmd: &Command) -> bool {
    text_of(cmd).is_some()
}

/// Its app says so, as of a page to read or a button.
pub fn takes_no_text(element: &Element) -> bool {
    element.takes_text == Some(false)
}

/// It is no field, and its app does not say whether it takes a text, as of a
/// list or a game.
pub fn may_take_none(element: &Element) -> bool {
    element.takes_text.is_none() && !takes_text(element)
}

/// It types, or presses whatever has the keys.
fn uses_keys(cmd: &Command) -> bool {
    matches!(cmd.verb, Verb::Type(_)) || is_focus_key(cmd) || is_delete_key(cmd)
}

/// It keeps the keys, and text goes into it.
fn if_field(found: &Found) -> Found {
    only(found, takes_text)
}

fn if_keeps_return(found: &Found) -> Found {
    only(found, keeps_return)
}

fn only(found: &Found, is_such: fn(&Element) -> bool) -> Found {
    let found = found.clone().map(move |element| element.filter(|e| is_such(e)));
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
        Verb::Open(_) | Verb::Tab(_) | Verb::Cancel { .. } | Verb::Type(_) | Verb::Release(None) => true,
        // Any key but a lone modifier: arrows move through a dialog's buttons,
        // Escape closes a sheet, a letter with Cmd held may open a window.
        Verb::Hold(Hold::Key(key)) | Verb::Release(Some(Hold::Key(key))) => !is_modifier(key),
        Verb::Hold(Hold::Mouse(_)) | Verb::Release(Some(Hold::Mouse(_))) => true,
        Verb::Press(keys) => !keys.iter().all(|key| is_modifier(key)) && !is_edit_menu(keys, platform),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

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
            is_new: true,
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

    /// The app cannot say either.
    fn nothing(_: Where) -> Asked {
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

    /// The app says that `there` is everywhere.
    struct World {
        forecast: Forecast,
        elements: Option<Elements>,
        there: Arc<Element>,
        asked: Rc<RefCell<Vec<Where>>>,
    }

    impl World {
        fn new(elements: Option<Elements>, there: &Element) -> World {
            World {
                forecast: forecast(),
                elements,
                there: Arc::new(there.clone()),
                asked: Rc::default(),
            }
        }

        /// The targets of a line of the same turn.
        fn plan(&mut self, text: &str) -> Vec<String> {
            let (asked, there) = (self.asked.clone(), self.there.clone());
            let ask = |place| {
                let answer = async move {
                    asked.borrow_mut().push(place);
                    Some(there)
                };
                answer.boxed_local()
            };
            let elements = self.elements.as_ref();
            names(&self.forecast.plan(&line(text), elements, &Report::default(), ask))
        }

        /// The same once the lines before it have run, as in a conversation.
        fn run(&mut self, text: &str) -> Vec<String> {
            self.forecast.new_run(&Report::default());
            self.forecast.new_turn(BTreeSet::new());
            self.plan(text)
        }

        /// What it was asked since the last time.
        fn asked(&self) -> Vec<Where> {
            self.asked.take()
        }
    }

    /// Plan the lines in one turn: what the app was asked, and the targets of
    /// the last line.
    fn asking(lines: &[&str], elements: Option<Elements>, there: &Element) -> (Vec<Where>, Vec<String>) {
        let mut world = World::new(elements, there);
        let targets = lines.iter().map(|line| world.plan(line)).last();
        (world.asked(), targets.unwrap_or_default())
    }

    #[test]
    fn the_app_is_asked_what_a_line_presses_that_nobody_knows() {
        let button = element("AXButton", "Reply");
        let there = Where::Under((900, 700));
        for (lines, is_listed, asked, targets) in [
            (&["click 900 700"][..], true, Some(there), &["Reply"][..]),
            (&["drag 10 55 900 700"], true, Some(there), &["Reply"]),
            (&["move 900 700", "hold mouse"], true, Some(there), &["Reply"]),
            (&["click 10 55"], false, Some(Where::Under((10, 55))), &["Reply"]),
            (&["click 10 55"], true, None, &["Send"]),
            (&["move 900 700"], true, None, &[]),
            (&["press return"], true, Some(Where::Keys), &["Reply"]),
            (&["press shift", "press delete"], false, Some(Where::Keys), &["Reply"]),
            (&["type \"a b\""], false, Some(Where::Keys), &["Reply"]),
            (&["type \"a\\nb\""], false, Some(Where::Keys), &["Reply"]),
            // It would press nothing.
            (&["type \"ab\""], false, Some(Where::Keys), &[]),
            (&["press left"], false, None, &[]),
            // Where they were before the Tab is no answer.
            (&["press tab", "press return"], false, None, &[]),
        ] {
            let (was, names) = asking(lines, is_listed.then(form), &button);
            assert_eq!(was, Vec::from_iter(asked), "{lines:?}");
            assert_eq!(names, targets, "{lines:?}");
        }
    }

    #[test]
    fn the_app_is_asked_again_before_a_key_presses_something() {
        let mut world = World::new(None, &element("AXTextArea", "Note"));
        for (text, asks) in [
            ("type \"milk\"", true),
            ("press return", true),
            // It is in the field where that Return started a line.
            ("type \"two eggs\"", false),
            ("press delete", true),
            ("press cmd+n", false),
            ("type \"bread\"", true),
        ] {
            let targets = world.run(text);
            assert_eq!(world.asked(), Vec::from_iter(asks.then_some(Where::Keys)), "{text}");
            assert_eq!(targets.is_empty(), text == "press cmd+n", "{text}");
        }
    }

    #[test]
    fn a_key_is_checked_against_the_field_that_was_clicked_and_the_one_it_is_in() {
        let mut world = World::new(Some(form()), &element("AXTextArea", "Message"));
        world.run("click 10 10");
        assert_eq!(world.run("type \"Bob\""), ["To"]);
        assert!(world.asked().is_empty());
        assert_eq!(world.run("press return"), ["To", "Message"]);
        // Return has done its job in "To", and may have left it.
        assert_eq!(world.run("type \"hi\""), ["Message"]);
        assert_eq!(world.run("press return"), ["Message"]);
    }

    #[test]
    fn the_app_is_asked_what_a_button_gave_the_keys_to() {
        let mut world = World::new(Some(form()), &element("AXTextArea", "Message"));
        world.run("click 10 55");
        assert_eq!(world.run("type \"on my way\""), ["Message"]);
        assert_eq!(world.asked(), [Where::Keys]);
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
    fn the_app_says_again_what_has_the_keys_before_a_text_that_nothing_takes() {
        for (lines, takes_text, again) in [
            (&["type \"ab\""][..], Some(false), true),
            (&["type \"a b\""], Some(false), true),
            (&["type \"ab\""], Some(true), false),
            // A game takes keys without a field, and its app cannot tell.
            (&["type \"ab\""], None, false),
            // The field that was clicked has them.
            (&["click 10 10", "type \"ab\""], Some(false), false),
            // These are keys.
            (&["type \" \\t\\n\""], Some(false), false),
            (&["press a"], Some(false), false),
            (&["press return"], Some(false), false),
        ] {
            let page = Element {
                takes_text,
                ..element("AXWebArea", "News")
            };
            let reported = Report {
                focus: Some(page.clone().into()),
                ..focus_on("", "")
            };
            for report in [reported, Report::default()] {
                let (form, mut forecast) = (form(), forecast());
                let mut planned = Planned::default();
                for text in lines {
                    let page = Arc::new(page.clone());
                    let ask = |_| ready(Some(page)).boxed_local();
                    planned = forecast.plan(&line(text), Some(&form), &report, ask);
                }
                let waits = planned.waits_for_the_keys().now_or_never().unwrap();
                assert_eq!(waits, again, "{lines:?} into {page:?}");
            }
        }
    }

    /// The page took them back since that turn.
    #[test]
    fn what_the_app_reports_is_newer_than_the_field_of_a_turn_before() {
        let page = Element {
            takes_text: Some(false),
            ..element("AXWebArea", "News")
        };
        let report = Report {
            focus: Some(page.into()),
            ..focus_on("", "")
        };
        let (form, mut forecast) = (form(), forecast());
        forecast.plan(&line("click 10 10"), Some(&form), &report, nothing);
        forecast.new_turn(BTreeSet::new());
        let planned = forecast.plan(&line("type \"ab\""), Some(&form), &report, nothing);
        assert!(planned.waits_for_the_keys().now_or_never().unwrap());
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
            "tab \"Notes\"",
            "cancel",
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
        forecast.new_turn(BTreeSet::new());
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
            forecast.new_turn(BTreeSet::new());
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
        // The user went on by hand, and nothing there says that it has them.
        next("click 10 10", &silent);
        let nowhere = Report {
            is_new: true,
            ..Report::default()
        };
        assert!(names(&next("press return", &nowhere)).is_empty());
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
    fn a_sheet_that_took_a_text_a_moment_ago_needs_no_look() {
        let mut forecast = forecast();
        let mut needs_a_look = |text: &str, role: &str, app: &str, now| {
            let element = Element {
                role: role.into(),
                app: app.into(),
                ..Element::default()
            };
            forecast.needs_a_look(text, Arc::new(element), now)
        };
        assert!(needs_a_look("milk", "AXCell", "sheets", 100.0));
        assert!(!needs_a_look("bread", "AXCell", "sheets", 102.0));
        assert!(!needs_a_look("eggs", "AXCell", "sheets", 130.0));
        // It did not find it there.
        assert!(needs_a_look("eggs", "AXCell", "sheets", 131.0));
        assert!(!needs_a_look("salt", "AXCell", "sheets", 132.0));
        assert!(needs_a_look("rice", "AXTable", "sheets", 133.0));
        assert!(needs_a_look("oil", "AXTable", "mail", 134.0));
        assert!(needs_a_look("tea", "AXTable", "mail", 170.0));
    }

    #[test]
    fn knows_where_the_button_goes_down() {
        let mut forecast = forecast();
        let mut presses = |text: &str| forecast.plan(&line(text), None, &Report::default(), nothing).presses_at;
        assert_eq!(presses("hold mouse"), None);
        assert_eq!(presses("move 5 6"), None);
        assert_eq!(presses("hold mouse"), Some((5, 6)));
    }
}
