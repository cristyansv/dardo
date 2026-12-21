//! What the app last said about the computer, as far as it can still be true.

use std::cell::{Cell, RefCell};

use freefall_lines::elements::clean_text;
use freefall_planner::{LineId, Report};
use freefall_protocol::brain::{AxFocus, ClientState};
use freefall_pycompat::text::prefix;
use serde_json::{Map, Value};

/// A report that arrives sooner than this after a line moved keyboard focus,
/// in seconds, may have been read before it.
const FOCUS_LAG: f64 = 1.2;
const MAX_ROLE: usize = 64;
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
    pub fn report(&self, last: LineId, clicks_keep_app: bool) -> Report {
        let focus = self.focus(last);
        let bundle = |focus: &AxFocus| {
            // Any line since then may have sent the keys to another app.
            let current = number(focus.after_cmd.as_deref()) == last;
            self.read(|state| state.frontmost_bundle.clone().filter(|_| current))
        };
        Report {
            front_app: self.front_app(),
            front_bundle: focus.as_ref().and_then(bundle),
            focus: focus.and_then(element),
            clicks_keep_app,
            held: self.held(),
        }
    }

    /// The focused element, unless the report may be from before the last
    /// line that moved focus. A slow read can report old focus long after, so
    /// the app says after which line it began to read.
    fn focus(&self, last: LineId) -> Option<AxFocus> {
        let (moved_at, mover) = self.moved.get();
        let reported = self.last.borrow();
        let (at, state) = reported.as_ref()?;
        let focus = state.ax_focus.clone()?;
        let after = number(focus.after_cmd.as_deref());
        (*at >= moved_at + FOCUS_LAG && (mover..=last).contains(&after)).then_some(focus)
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

/// The way the safety gate reads an element. `None`: it has no role.
fn element(focus: AxFocus) -> Option<Value> {
    let clean = |text: String| clean_text(Some(&Value::from(text)));
    let mut element = Map::new();
    element.insert("role".into(), prefix(&clean(focus.role)?, MAX_ROLE).into());
    if let Some(title) = clean(focus.title) {
        element.insert("title".into(), title.into());
    }
    if let Some(dialog) = focus.context.and_then(clean) {
        element.insert("dialog".into(), dialog.into());
    }
    Some(element.into())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn state(fields: Value) -> ClientState {
        let mut all = json!({"held": [], "pointer": {"x": 1, "y": 2}});
        all.as_object_mut().unwrap().extend(fields.as_object().unwrap().clone());
        serde_json::from_value(all).unwrap()
    }

    fn focus_after(line: Option<&str>) -> Value {
        json!({
            "frontmost_app": "Notes", "frontmost_bundle": "com.apple.Notes",
            "ax_focus": {"role": "AXButton", "title": "OK", "context": "Delete?", "after_cmd": line},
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
            let report = reported.report(last, false);
            (report.focus.is_some(), report.front_bundle.is_some())
        };
        let (fourth, fifth, sixth) = (name(4), name(5), name(6));
        assert_eq!(found(11.3, Some(&fifth), 5), (true, true));
        assert_eq!(found(11.1, Some(&fifth), 5), (false, false), "too soon");
        assert_eq!(found(20.0, Some(&fourth), 5), (false, false), "read before the move");
        assert_eq!(found(20.0, None, 5), (false, false));
        assert_eq!(
            found(20.0, Some(&sixth), 5),
            (false, false),
            "a line that was never sent"
        );
        // A scroll since then does not move focus, but keys may go elsewhere.
        assert_eq!(found(20.0, Some(&fifth), 6), (true, false));
    }

    #[test]
    fn before_any_line_a_report_without_one_counts() {
        let reported = Reported::default();
        reported.update(1.3, state(focus_after(None)));
        let report = reported.report(0, true);
        assert_eq!(
            report.focus,
            Some(json!({"role": "AXButton", "title": "OK", "dialog": "Delete?"}))
        );
        assert_eq!(report.front_app.as_deref(), Some("Notes"));
        assert!(report.clicks_keep_app);
    }

    #[test]
    fn what_a_report_leaves_out_is_unknown() {
        let reported = Reported::default();
        assert_eq!(reported.hint(), None);
        reported.update(9.0, state(focus_after(None)));
        reported.update(10.0, state(json!({"held": ["cmd"]})));
        let report = reported.report(0, false);
        assert_eq!(
            (report.focus, report.front_app, report.front_bundle),
            (None, None, None)
        );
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
