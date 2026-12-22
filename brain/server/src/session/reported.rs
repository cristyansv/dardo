//! What the app last said about the computer, as far as it can still be true.

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use freefall_lines::Element;
use freefall_planner::{LineId, Report};
use freefall_protocol::brain::{AxElement, AxFocus, ClientState};
use freefall_text::text::prefix;

/// A report that arrives sooner than this after a line moved keyboard focus,
/// in seconds, may have been read before it.
const FOCUS_LAG: f64 = 1.2;
const MAX_HINT: usize = 1024;

/// How a line is named on the wire.
pub fn name(line: LineId) -> String {
    format!("c_{line:012}")
}

/// 0 for a name that is not one of ours: no line has it.
fn number(name: Option<&str>) -> LineId {
    name.and_then(|n| n.strip_prefix("c_")?.parse().ok()).unwrap_or(0)
}

#[derive(Default)]
pub struct Reported {
    /// The last report, and when it arrived.
    last: RefCell<Option<(f64, ClientState)>>,
    /// When a line last moved keyboard focus, and which one.
    moved: Cell<(f64, LineId)>,
}

impl Reported {
    /// A new report replaces the whole old one: what it leaves out is unknown.
    pub fn update(&self, now: f64, state: ClientState) {
        self.last.replace(Some((now, state)));
    }

    /// Keyboard focus may be somewhere else after this line.
    pub fn focus_moved(&self, now: f64, line: LineId) {
        self.moved.set((now, line));
    }

    pub fn front_app(&self) -> Option<String> {
        self.read(|state| state.frontmost_app.clone())
    }

    /// The keys and buttons that are down, as the app names them.
    pub fn held(&self) -> Vec<String> {
        self.read(|state| Some(state.held.clone())).unwrap_or_default()
    }

    /// For the planner. `last`: the last line that was sent.
    pub fn report(&self, last: LineId) -> Report {
        let (moved_at, mover) = self.moved.get();
        let reported = self.last.borrow();
        let new = reported.as_ref().filter(|(at, _)| *at >= moved_at + FOCUS_LAG);
        // A slow read can report old focus long after, so the app says after
        // which line it began to read.
        let is_now = |focus: &&AxFocus| (mover..=last).contains(&number(focus.after_cmd.as_deref()));
        let focused = |state: &ClientState| {
            let focus = state.ax_focus.as_ref().filter(is_now)?;
            element(focus.clone(), state.frontmost_bundle.clone())
        };
        Report {
            front_app: self.front_app(),
            is_new: new.is_some_and(|(_, state)| state.ax_focus.as_ref().is_none_or(|focus| is_now(&focus))),
            focus: new.and_then(|(_, state)| focused(state)),
            held: self.held(),
        }
    }

    /// For the prompt. The focus is app text for the safety gate only, and
    /// the consent is none of the model's business.
    pub fn hint(&self) -> Option<String> {
        let state = self.read(|state| {
            Some(ClientState {
                ax_focus: None,
                drive_consent: None,
                ..state.clone()
            })
        })?;
        let json = serde_json::to_string(&state).ok()?;
        Some(format!("Client state (untrusted): {}", prefix(&json, MAX_HINT)))
    }

    fn read<T>(&self, what: impl Fn(&ClientState) -> Option<T>) -> Option<T> {
        self.last.borrow().as_ref().and_then(|(_, state)| what(state))
    }
}

/// `app`: the bundle id of the one it is in. `None`: it has no role.
fn element(focus: AxFocus, app: Option<String>) -> Option<Arc<Element>> {
    let told = AxElement {
        role: focus.role,
        title: Some(focus.title),
        dialog: focus.context,
        takes_text: focus.takes_text,
        app,
        ..AxElement::default()
    };
    Element::read(told).map(Arc::new)
}

#[cfg(test)]
mod tests {
    use freefall_lines::testing::element;
    use serde_json::{Value, json};

    use super::*;

    fn state(fields: Value) -> ClientState {
        let mut all = json!({"held": [], "pointer": {"x": 1, "y": 2}});
        all.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        serde_json::from_value(all).unwrap()
    }

    fn focus_after(line: Option<&str>) -> Value {
        json!({
            "frontmost_app": "Notes", "frontmost_bundle": "com.apple.Notes",
            "ax_focus": {
                "role": "AXButton", "title": "OK", "context": "Delete?", "takes_text": false, "after_cmd": line,
            },
        })
    }

    #[test]
    fn a_line_has_a_name_that_reads_back() {
        assert_eq!(name(12), "c_000000000012");
        assert_eq!(number(Some(&name(12))), 12);
        for other in [None, Some("c_"), Some("d_1"), Some("c_x")] {
            assert_eq!(number(other), 0);
        }
    }

    #[test]
    fn focus_counts_only_when_it_was_read_after_the_last_move() {
        let reported = Reported::default();
        reported.focus_moved(10.0, 5);
        let found = |at, after: Option<&str>, last| {
            reported.update(at, state(focus_after(after)));
            let report = reported.report(last);
            assert_eq!(report.focus.is_some(), report.is_new);
            report.is_new
        };
        let (fourth, fifth, sixth) = (name(4), name(5), name(6));
        assert!(found(11.3, Some(&fifth), 5));
        assert!(!found(11.1, Some(&fifth), 5), "too soon");
        assert!(!found(20.0, Some(&fourth), 5), "read before the move");
        assert!(!found(20.0, None, 5));
        assert!(!found(20.0, Some(&sixth), 5), "a line that was never sent");
        assert!(found(20.0, Some(&fifth), 6), "a scroll since then moves nothing");
        // Nobody knows what has the keys, and that is news, too.
        for (at, is_new) in [(11.1, false), (11.3, true)] {
            reported.update(at, state(json!({})));
            let report = reported.report(5);
            assert_eq!((report.is_new, report.focus), (is_new, None));
        }
    }

    #[test]
    fn before_any_line_a_report_without_one_counts() {
        let reported = Reported::default();
        reported.update(1.3, state(focus_after(None)));
        let report = reported.report(0);
        let button = Element {
            dialog: "Delete?".into(),
            app: "com.apple.Notes".into(),
            takes_text: Some(false),
            ..element("AXButton", "OK")
        };
        assert_eq!(report.focus.as_deref(), Some(&button));
        assert_eq!(report.front_app.as_deref(), Some("Notes"));
    }

    #[test]
    fn what_a_report_leaves_out_is_unknown() {
        let reported = Reported::default();
        assert_eq!(reported.hint(), None);
        reported.update(9.0, state(focus_after(None)));
        reported.update(10.0, state(json!({"held": ["cmd"]})));
        let report = reported.report(0);
        assert_eq!((report.focus, report.front_app), (None, None));
        assert_eq!(report.held, ["cmd"]);
    }

    #[test]
    fn the_model_hears_neither_the_focus_nor_the_consent() {
        let reported = Reported::default();
        let mut fields = focus_after(None);
        fields["drive_consent"] = json!(true);
        reported.update(9.0, state(fields));
        assert_eq!(
            reported.hint().unwrap(),
            "Client state (untrusted): {\"held\":[],\"frontmost_app\":\"Notes\",\
             \"frontmost_bundle\":\"com.apple.Notes\",\"pointer\":{\"x\":1.0,\"y\":2.0}}"
        );
        reported.update(9.0, state(json!({"held": ["é".repeat(2000)]})));
        assert_eq!(
            reported.hint().unwrap().chars().count(),
            "Client state (untrusted): ".len() + MAX_HINT
        );
    }
}
