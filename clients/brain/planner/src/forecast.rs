//! Where the lines of a turn will land once the lines before them have run.
//!
//! Lines are checked while the model is still writing, before the earlier
//! ones ran. The safety gate needs to know what each will hit: the element
//! under the pointer, the element with keyboard focus, the keys held down and
//! the app that keys go to. The forecast follows the lines in order. The app
//! is asked about a place that is in no table; what nobody knows stays
//! unknown, and the gate then asks the user.

use std::collections::BTreeSet;
use std::future::ready;

use freefall_gate::rules::{CHORD_MODIFIERS, FOCUS_KEYS, MODIFIER_KEYS};
use freefall_gate::{Landing, is_text_input, leaves_field_at};
use freefall_kernel::Platform;
use freefall_lines::Command;
use freefall_lines::elements::ElementTable;
use futures_util::future::{FutureExt, LocalBoxFuture, Shared, join_all};
use serde_json::{Map, Value};

use crate::hands::Report;

pub type Point = (i64, i64);

/// An element, as soon as somebody has said which.
type Element = Shared<LocalBoxFuture<'static, Option<Value>>>;

fn known(el: Value) -> Element {
    ready(Some(el)).boxed_local().shared()
}

#[derive(Debug, Clone, Default)]
pub struct Planned {
    targets: Vec<Element>,
    held: BTreeSet<String>,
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
    focus: Option<Element>,
    /// A line planned this turn moves focus: the client's report is old.
    report_is_old: bool,
    held: BTreeSet<String>,
    app: Option<String>,
}

/// The number of the smallest element of the table under a point.
pub fn number_at(table: &ElementTable, (x, y): Point) -> Option<i64> {
    let inside = |el: &Map<String, Value>| {
        let n = |k: &str| el.get(k).and_then(Value::as_i64).unwrap_or(0);
        let (left, top, w, h) = (n("x"), n("y"), n("w"), n("h"));
        (left <= x && x < left + w && top <= y && y < top + h).then_some(w * h)
    };
    table
        .elements
        .iter()
        .filter_map(|(n, el)| Some((inside(el)?, *n)))
        .min()
        .map(|(_, n)| n)
}

pub fn element_at(table: Option<&ElementTable>, at: Point) -> Option<Value> {
    let table = table?;
    table.get(number_at(table, at)?).map(|el| Value::Object(el.clone()))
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

    /// The planned lines ran: start from what is held and in front now.
    pub fn new_turn(&mut self, held: BTreeSet<String>, app: Option<String>) {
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
        if cmd.holds_mouse() {
            self.held.remove("mouse");
        }
    }

    /// Where `cmd` lands. Call once per line, in order: it also moves the
    /// forecast past the line. `ask` asks the app what is at a place.
    pub fn plan(
        &mut self,
        cmd: &Command,
        table: Option<&ElementTable>,
        report: &Report,
        ask: impl FnOnce(Point) -> LocalBoxFuture<'static, Option<Value>>,
    ) -> Planned {
        let held = self.held.clone();
        let app = self.app.clone();
        let hit = match cmd.verb.as_str() {
            "click" | "double" | "move" | "scroll" => cmd.point().and_then(|p| element_at(table, p)),
            _ => None,
        };
        let targets = match self.presses(cmd) {
            Some(at) => vec![element_at(table, at).map_or_else(|| ask(at).shared(), known)],
            None => self.with_keys(cmd, report),
        };
        let focus = self.focus.clone().and_then(|el| el.now_or_never().flatten());
        if !keeps_app(cmd, hit.as_ref(), focus.as_ref(), &held, report.clicks_keep_app) {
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
        let buttons = cmd.key() == "mouse" || (cmd.key() == "all" && self.held.contains("mouse"));
        match cmd.verb.as_str() {
            "click" | "double" => cmd.point(),
            "drag" => cmd.end_point(),
            "hold" | "release" if buttons => self.pointer,
            _ => None,
        }
    }

    /// The focused element, for Space, Return and typed text. Letters alone
    /// press nothing: they only count in a text field.
    fn with_keys(&self, cmd: &Command, report: &Report) -> Vec<Element> {
        match cmd.verb.as_str() {
            "type" if cmd.text().contains([' ', '\n', '\r']) => self.focused(report),
            "type" => self.focused(report).iter().map(if_text_input).collect(),
            _ if presses_focused(cmd) => self.focused(report),
            _ => vec![],
        }
    }

    /// What Space or Return would press: the planned focus and, unless a line
    /// planned since may have moved it, the client's report. Both are checked:
    /// a fresh report of button "Delete selected" asks even when an earlier
    /// turn planned focus on a text field.
    fn focused(&self, report: &Report) -> Vec<Element> {
        let reported = report.focus.clone().filter(|_| !self.report_is_old);
        self.focus.clone().into_iter().chain(reported.map(known)).collect()
    }

    fn advance(&mut self, cmd: &Command, targets: &[Element], report: &Report) {
        if matches!(cmd.verb.as_str(), "move" | "click" | "double" | "scroll" | "drag")
            && let Some(at) = cmd.end_point()
        {
            self.pointer = Some(at);
        }
        match (cmd.verb.as_str(), cmd.key()) {
            ("hold", key) => {
                self.held.insert(key.to_owned());
            }
            ("release", "all") => self.held.clear(),
            ("release", key) => {
                self.held.remove(key);
            }
            _ => {}
        }
        if moves_focus(cmd, self.platform) {
            self.focus = self.focus_after(cmd, targets, report);
            self.report_is_old = true;
        }
    }

    fn focus_after(&self, cmd: &Command, targets: &[Element], report: &Report) -> Option<Element> {
        let own = || cmd.element().cloned().map(known);
        match cmd.verb.as_str() {
            // A typed Tab or Escape can move focus to a control nobody can name.
            "type" | "el_type" if leaves_field_at(cmd.text()).is_some() => None,
            "el_focus" | "el_type" => own(),
            "type" => self.focus.clone(),
            // A text field keeps focus once clicked; a button may open a
            // dialog whose default button takes it.
            "el_press" => own().as_ref().map(if_text_input),
            "click" | "double" => targets.first().map(if_text_input),
            _ if presses_focused(cmd) => targets.first().map(if_text_input),
            "press" if edits(cmd, self.platform) => self.focused(report).first().map(if_text_input),
            _ => None,
        }
    }
}

fn if_text_input(el: &Element) -> Element {
    let el = el.clone().map(|el| el.filter(is_text_input));
    el.boxed_local().shared()
}

/// `press` or `hold` of a key that acts on whatever has focus.
fn presses_focused(cmd: &Command) -> bool {
    match cmd.verb.as_str() {
        "press" => cmd.keys().any(|k| FOCUS_KEYS.contains(&k)),
        "hold" => FOCUS_KEYS.contains(&cmd.key()),
        _ => false,
    }
}

/// `press` of keys that move the caret of a text field or change its text.
/// Elsewhere they walk through a list or a menu.
fn edits(cmd: &Command, platform: Platform) -> bool {
    const KEYS: &[&str] = &[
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
    let modifiers: &[&str] = match platform {
        Platform::Macos => &["shift", "option", "cmd"],
        _ => &["shift", "control"],
    };
    cmd.keys().all(|key| KEYS.contains(&key) || modifiers.contains(&key))
}

/// Select all, cut, copy, paste or undo. They act where the focus is.
fn is_edit_menu(cmd: &Command, platform: Platform) -> bool {
    let modifier = match platform {
        Platform::Macos => "cmd",
        _ => "control",
    };
    let mut others = cmd.keys().filter(|&key| key != modifier);
    let key = others.next().filter(|key| ["a", "x", "c", "v", "z"].contains(key));
    key.is_some() && others.next().is_none() && cmd.keys().count() == 2
}

/// A line after which keyboard focus may be somewhere else: the client's last
/// focus report does not count until a newer one arrives.
pub fn moves_focus(cmd: &Command, platform: Platform) -> bool {
    match cmd.verb.as_str() {
        "el_focus" | "el_type" | "el_press" | "click" | "double" | "drag" | "open" | "type" => true,
        // Any key but a lone modifier: arrows move through a dialog's buttons,
        // Escape closes a sheet, a letter with Cmd held may open a window.
        "hold" | "release" => !MODIFIER_KEYS.contains(&cmd.key()),
        "press" => cmd.keys().any(|k| !MODIFIER_KEYS.contains(&k)) && !is_edit_menu(cmd, platform),
        _ => false,
    }
}

/// A line after which keys surely still go to the same app. In Background
/// mode keys go to the app last pointed at, so even a scroll over another
/// window moves them; in Drive a click on a covered part of a window brings
/// the other window forward.
fn keeps_app(
    cmd: &Command,
    hit: Option<&Value>,
    focus: Option<&Value>,
    held: &BTreeSet<String>,
    clicks_keep_app: bool,
) -> bool {
    if held.iter().any(|k| CHORD_MODIFIERS.contains(&k.as_str())) {
        return false;
    }
    match cmd.verb.as_str() {
        "move" | "scroll" => cmd.point().is_none() || hit.is_some(),
        "wait" | "say" | "note" | "point" | "inspect" | "type" => true,
        "click" | "double" => clicks_keep_app && hit.is_some_and(is_text_input),
        "el_focus" | "el_type" | "el_press" => clicks_keep_app && cmd.element().is_some_and(is_text_input),
        "press" => !cmd.keys().any(|k| CHORD_MODIFIERS.contains(&k)) && focus.is_some_and(is_text_input),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{line, line_in, table};
    use serde_json::json;

    /// A field and a button inside a group: the smaller one wins.
    fn form() -> ElementTable {
        table(json!([
            {"n": 1, "role": "AXTextField", "title": "To", "x": 0, "y": 0, "w": 100, "h": 20},
            {"n": 2, "role": "AXButton", "title": "Send", "x": 0, "y": 50, "w": 40, "h": 20},
            {"n": 3, "role": "AXGroup", "title": "Form", "x": 0, "y": 0, "w": 500, "h": 500},
        ]))
    }

    fn forecast() -> Forecast {
        Forecast::new(Platform::Macos)
    }

    /// Nobody asked waits for anything here.
    fn landing(planned: &Planned) -> Landing {
        planned.landing().now_or_never().unwrap()
    }

    fn names(planned: &Planned) -> Vec<String> {
        let name = |el: &Value| el["title"].as_str().unwrap_or("?").to_owned();
        landing(planned).targets.iter().map(name).collect()
    }

    /// The app sees nothing there either.
    fn nothing(_: Point) -> LocalBoxFuture<'static, Option<Value>> {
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
    fn asking(lines: &[&str], table: Option<&ElementTable>, there: &Value) -> (Vec<Point>, Vec<String>) {
        let mut asked = vec![];
        let mut forecast = forecast();
        let mut planned = Planned::default();
        for text in lines {
            planned = forecast.plan(&line(text), table, &Report::default(), |at| {
                asked.push(at);
                ready(Some(there.clone())).boxed_local()
            });
        }
        (asked, names(&planned))
    }

    #[test]
    fn the_app_is_asked_what_a_line_presses_that_is_in_no_table() {
        let form = form();
        let button = json!({"role": "AXButton", "title": "Reply"});
        for (lines, table, at, targets) in [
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
            let (asked, names) = asking(lines, table, &button);
            assert_eq!(asked, Vec::from_iter(at), "{lines:?}");
            assert_eq!(names, targets, "{lines:?}");
        }
    }

    #[test]
    fn a_text_field_that_only_the_app_knows_keeps_the_focus_of_a_click() {
        let field = json!({"role": "AXTextArea", "title": "Write a reply"});
        for after in [
            &["type \"a b\""][..],
            &["type \"ab\""],
            &["type \"a b\"", "press return"],
            &["press return", "press space"],
        ] {
            let lines = [&["click 900 700"], after].concat();
            assert_eq!(asking(&lines, None, &field).1, ["Write a reply"], "{lines:?}");
            // What a button opens may take it.
            let button = json!({"role": "AXButton", "title": "Reply"});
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
            let reported = Report {
                focus: Some(json!({"role": role, "title": "To"})),
                ..Report::default()
            };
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
        let reported = |role: &str| Report {
            focus: Some(json!({"role": role, "title": "Delete"})),
            ..Report::default()
        };
        for (line, role, targets) in [
            ("type \"ab\"", "AXButton", &[][..]),
            ("type \"ab\"", "AXTextField", &["Delete"]),
            ("type \"a b\"", "AXButton", &["Delete"]),
        ] {
            assert_eq!(last_targets(&[line], &reported(role)), targets, "{line} on {role}");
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
        let reported = Report {
            focus: Some(json!({"role": "AXButton", "title": "Delete"})),
            ..Report::default()
        };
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
            landing(&planned).held.into_iter().collect::<Vec<_>>().join("+")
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
            (&["click 10 10", "press cmd+w"], true, false),
            (&["hold cmd", "type \"w\""], true, false),
            (&["open \"Mail\""], true, false),
        ] {
            assert_eq!(app_after(lines, clicks_keep_app).is_some(), same, "{lines:?}");
        }
    }
}
