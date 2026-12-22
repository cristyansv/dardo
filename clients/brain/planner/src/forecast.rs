//! Where the lines of a turn will land once the lines before them have run.
//!
//! Lines are checked while the model is still writing, before the earlier
//! ones ran. The safety gate needs to know what each will hit: the element
//! under the pointer, the element with keyboard focus, the keys held down and
//! the app that keys go to. The forecast follows the lines in order; what it
//! cannot know becomes unknown, and the gate then asks.

use std::collections::BTreeSet;

use freefall_gate::rules::{CHORD_MODIFIERS, FOCUS_KEYS, MODIFIER_KEYS};
use freefall_gate::{Landing, TEXT_INPUT_ROLES, leaves_field_at};
use freefall_lines::Command;
use freefall_lines::elements::ElementTable;
use serde_json::{Map, Value};

use crate::hands::Report;

pub type Point = (i64, i64);

#[derive(Debug, Clone, Default)]
pub struct Planned {
    pub landing: Landing,
    /// Where it acts on something that the table does not know.
    pub unknown_at: Option<Point>,
    /// Where a `hold mouse` line presses the button.
    pub presses_at: Option<Point>,
}

#[derive(Debug, Default)]
pub struct Forecast {
    pointer: Option<Point>,
    focus: Option<Value>,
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
        if moves_focus(cmd) {
            self.focus = None;
        }
        if cmd.holds_mouse() {
            self.held.remove("mouse");
        }
    }

    /// Where `cmd` lands. Call once per line, in order: it also moves the
    /// forecast past the line.
    pub fn plan(&mut self, cmd: &Command, table: Option<&ElementTable>, report: &Report) -> Planned {
        let held = self.held.clone();
        let app = self.app.clone();
        let hit = match cmd.verb.as_str() {
            "click" | "double" | "move" | "scroll" => cmd.point().and_then(|p| element_at(table, p)),
            _ => None,
        };
        let presses = self.presses(cmd);
        let targets = match presses {
            Some(at) => element_at(table, at).into_iter().collect(),
            None => self.with_keys(cmd, report),
        };
        let unknown_at = presses.filter(|_| targets.is_empty());
        if !keeps_app(cmd, hit.as_ref(), self.focus.as_ref(), &held, report.clicks_keep_app) {
            self.app = None;
        }
        self.advance(cmd, &targets);
        let presses_at = cmd.holds_mouse().then_some(self.pointer).flatten();
        Planned {
            landing: Landing { targets, held, app },
            unknown_at,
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

    /// The focused element, for Space, Return and typed text that could press
    /// it.
    fn with_keys(&self, cmd: &Command, report: &Report) -> Vec<Value> {
        match cmd.verb.as_str() {
            "type" if cmd.text().contains([' ', '\n', '\r']) => self.focused(report),
            _ if presses_focused(cmd) => self.focused(report),
            _ => vec![],
        }
    }

    /// What Space or Return would press: the planned focus and, unless a line
    /// planned since may have moved it, the client's report. Both are checked:
    /// a fresh report of button "Delete selected" asks even when an earlier
    /// turn planned focus on a text field.
    fn focused(&self, report: &Report) -> Vec<Value> {
        let reported = report.focus.clone().filter(|_| !self.report_is_old);
        self.focus.clone().into_iter().chain(reported).collect()
    }

    fn advance(&mut self, cmd: &Command, targets: &[Value]) {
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
        if moves_focus(cmd) {
            self.report_is_old = true;
            self.focus = self.focus_after(cmd, targets);
        }
    }

    fn focus_after(&self, cmd: &Command, targets: &[Value]) -> Option<Value> {
        match cmd.verb.as_str() {
            // A typed Tab or Escape can move focus to a control nobody can name.
            "type" | "el_type" if leaves_field_at(cmd.text()).is_some() => None,
            "el_focus" | "el_type" => cmd.element().cloned(),
            "type" => self.focus.clone(),
            // A text field keeps focus once clicked; a button may open a
            // dialog whose default button takes it.
            "el_press" => cmd.element().filter(|el| is_text_input(el)).cloned(),
            "click" | "double" => targets.first().filter(|el| is_text_input(el)).cloned(),
            _ if presses_focused(cmd) => targets.first().filter(|el| is_text_input(el)).cloned(),
            _ => None,
        }
    }
}

fn is_text_input(el: &Value) -> bool {
    el.get("role")
        .and_then(Value::as_str)
        .is_some_and(|role| TEXT_INPUT_ROLES.contains(&role))
}

/// `press` or `hold` of a key that acts on whatever has focus.
fn presses_focused(cmd: &Command) -> bool {
    match cmd.verb.as_str() {
        "press" => cmd.keys().any(|k| FOCUS_KEYS.contains(&k)),
        "hold" => FOCUS_KEYS.contains(&cmd.key()),
        _ => false,
    }
}

/// A line after which keyboard focus may be somewhere else: the client's last
/// focus report does not count until a newer one arrives.
pub fn moves_focus(cmd: &Command) -> bool {
    match cmd.verb.as_str() {
        "el_focus" | "el_type" | "el_press" | "click" | "double" | "drag" | "open" | "type" => true,
        // Any key but a lone modifier: arrows move through a dialog's buttons,
        // Escape closes a sheet, a letter with Cmd held may open a window.
        "hold" | "release" => !MODIFIER_KEYS.contains(&cmd.key()),
        "press" => cmd.keys().any(|k| !MODIFIER_KEYS.contains(&k)),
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

    fn names(planned: &Planned) -> Vec<String> {
        let name = |el: &Value| el["title"].as_str().unwrap_or("?").to_owned();
        planned.landing.targets.iter().map(name).collect()
    }

    /// Plan the lines in order; the targets of the last one.
    fn last_targets(lines: &[&str], report: &Report) -> Vec<String> {
        let (form, mut forecast) = (form(), Forecast::default());
        let mut planned = Planned::default();
        for text in lines {
            planned = forecast.plan(&line_in(text, &form), Some(&form), report);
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
        ] {
            assert_eq!(last_targets(lines, &nothing), [target], "{lines:?}");
        }
    }

    #[test]
    fn says_where_a_line_presses_something_that_is_in_no_table() {
        let form = form();
        let unknown_at = |lines: &[&str], table| {
            let mut forecast = Forecast::default();
            let planned = lines
                .iter()
                .map(|text| forecast.plan(&line(text), table, &Report::default()));
            planned.last().unwrap().unknown_at
        };
        for (lines, at) in [
            (&["click 900 700"][..], Some((900, 700))),
            (&["drag 10 55 900 700"], Some((900, 700))),
            (&["move 900 700", "hold mouse"], Some((900, 700))),
            (&["click 10 55"], None),
            (&["move 900 700"], None),
            (&["press return"], None),
        ] {
            assert_eq!(unknown_at(lines, Some(&form)), at, "{lines:?}");
        }
        assert_eq!(unknown_at(&["click 10 55"], None), Some((10, 55)));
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
        let (form, mut forecast) = (form(), Forecast::default());
        forecast.plan(&line_in("click 10 10", &form), Some(&form), &reported);
        forecast.new_turn(BTreeSet::new(), None);
        assert_eq!(
            names(&forecast.plan(&line("press return"), Some(&form), &reported)),
            ["To", "Delete"]
        );
    }

    #[test]
    fn a_line_that_did_not_run_leaves_focus_unknown() {
        let (form, mut forecast) = (form(), Forecast::default());
        let click = line("click 10 10");
        forecast.plan(&click, Some(&form), &Report::default());
        forecast.did_not_run(&click);
        assert!(names(&forecast.plan(&line("press return"), Some(&form), &Report::default())).is_empty());
    }

    #[test]
    fn follows_the_held_keys() {
        let mut forecast = Forecast::default();
        let mut held = |text: &str| {
            let planned = forecast.plan(&line(text), None, &Report::default());
            planned.landing.held.into_iter().collect::<Vec<_>>().join("+")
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
        let mut forecast = Forecast::default();
        let mut presses = |text: &str| forecast.plan(&line(text), None, &Report::default()).presses_at;
        assert_eq!(presses("hold mouse"), None);
        assert_eq!(presses("move 5 6"), None);
        assert_eq!(presses("hold mouse"), Some((5, 6)));
    }

    #[test]
    fn the_app_in_front_is_unknown_after_a_line_that_may_change_it() {
        let form = form();
        let app_after = |lines: &[&str], clicks_keep_app| {
            let mut forecast = Forecast::default();
            forecast.new_turn(BTreeSet::new(), Some("com.apple.Notes".into()));
            let reported = Report {
                clicks_keep_app,
                ..Report::default()
            };
            for text in lines {
                forecast.plan(&line_in(text, &form), Some(&form), &reported);
            }
            forecast.plan(&line("wait 1"), Some(&form), &reported).landing.app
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
