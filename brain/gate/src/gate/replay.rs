//! Every call in `tests/fixtures/runs.json`, made again: the same verdict,
//! reason, question and keys. `tests/all/gate.rs` says in words what matters in
//! them.

use std::cell::{Cell, RefCell};

use freefall_kernel::decider::{DecideError, Judgment};
use freefall_kernel::{Answer, Observation, Question};
use freefall_lines::Button;
use freefall_lines::keys::{has_line_break, key};
use serde::Deserialize;
use serde_json::Value;

use super::*;
use crate::testing::{line, line_on};

/// The user, as a test says: the keys they hold and their answer.
#[derive(Default)]
struct User {
    reported: RefCell<Option<Vec<String>>>,
    yes: Cell<bool>,
    decided: RefCell<Vec<Verdict>>,
    asked: RefCell<Vec<Ask>>,
}

impl Confirm for User {
    fn reported_held(&self) -> Option<Vec<String>> {
        self.reported.borrow().clone()
    }

    fn decided(&self, _cmd: &Command, verdict: &Verdict) {
        self.decided.borrow_mut().push(verdict.clone());
    }

    fn ask(&self, ask: Ask) -> LocalBoxFuture<'_, Reply> {
        self.asked.borrow_mut().push(ask);
        Box::pin(async { self.yes.get().into() })
    }
}

/// One call. What the file leaves out is as in `Case::default`.
#[derive(Deserialize)]
#[serde(default)]
struct Case {
    platform: Platform,
    live: bool,
    confirmations: bool,
    off: bool,
    fast_path: bool,
    threshold: f64,
    held: Vec<String>,
    reported: Option<Vec<String>>,
    typed: String,
    overflow: bool,

    line: String,
    /// What the line calls `#1`.
    own: Option<Row>,

    targets: Vec<Row>,
    planned: Vec<String>,
    app: Option<String>,
    context: String,
    fast: bool,
    says: Value,
    text_only: bool,

    given: Option<Given>,
    want: Want,
}

/// An element, by what its app says about it.
#[derive(Deserialize, Default, Clone)]
#[serde(default)]
struct Row {
    role: String,
    title: String,
    label: String,
    placeholder: String,
    help: String,
    id: String,
    ancestor: String,
    dialog: String,
    layer: String,
}

impl From<&Row> for Element {
    fn from(row: &Row) -> Element {
        let row = row.clone();
        Element {
            role: row.role,
            title: row.title,
            label: row.label,
            placeholder: row.placeholder,
            help: row.help,
            id: row.id,
            ancestor: row.ancestor,
            dialog: row.dialog,
            layer: row.layer,
            ..Element::default()
        }
    }
}

/// What these names hold down.
fn holds(names: &[String]) -> BTreeSet<Hold> {
    let hold = |name: &String| match name.as_str() {
        "mouse" => Hold::Mouse(Button::Left),
        name => Hold::Key(key(name, false).unwrap()),
    };
    names.iter().map(hold).collect()
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Given {
    action: Option<String>,
    reason: String,
    risk: Option<f64>,
    backend: String,
    quick: bool,
}

/// Action, reason, risk, what judged it, whether it was fast.
type Told = (String, String, Option<f64>, String, bool);
/// Action, reason, what is held, typed line, whether that is cut.
type End = (String, String, BTreeSet<String>, String, bool);

#[derive(Deserialize, Default)]
#[serde(default)]
struct Want {
    /// `assess`.
    says: Option<Told>,
    /// `finalize`: before the user is asked, and after each answer.
    turn: Option<Told>,
    /// What the decider is asked, or for `finalize` the user.
    asked: Option<String>,
    yes: Option<End>,
    no: Option<End>,
}

impl Default for Case {
    fn default() -> Case {
        Case {
            platform: Platform::Macos,
            live: true,
            confirmations: true,
            off: false,
            fast_path: true,
            threshold: 0.6,
            held: vec![],
            reported: Some(vec![]),
            typed: String::new(),
            overflow: false,
            line: String::new(),
            own: None,
            targets: vec![],
            planned: vec![],
            app: None,
            context: String::new(),
            fast: true,
            says: 0.0.into(),
            text_only: false,
            given: None,
            want: Want::default(),
        }
    }
}

/// A decider that says what the case says.
#[derive(Default)]
struct Says {
    says: Value,
    text_only: bool,
    asked: RefCell<Option<String>>,
}

impl Decider for Says {
    fn name(&self) -> &str {
        "fake"
    }

    fn text_only(&self) -> bool {
        self.text_only
    }

    fn decide<'a>(
        &'a self,
        _questions: &'a [Question],
        about: Observation<'a>,
    ) -> LocalBoxFuture<'a, Result<Vec<Answer>, DecideError>> {
        self.asked.replace(Some(about.text.to_owned()));
        let answer = |name: &str, judgment| Answer {
            name: name.into(),
            judgment,
            latency_ms: 0.0,
            backend: "fake".into(),
        };
        let scored = move |score| {
            Ok(vec![
                answer("other", Judgment::Score(4.0)),
                answer("risk", Judgment::Score(score)),
            ])
        };
        Box::pin(async move {
            match self.says.as_str() {
                Some("timeout") => std::future::pending().await,
                Some("unreachable") => Err(DecideError::Unreachable("https://secret.example".into())),
                Some("malformed") => Err(DecideError::Malformed("no answers".into())),
                Some("nothing") => Ok(vec![answer("other", Judgment::Score(0.0))]),
                Some("other") => Ok(vec![answer("risk", Judgment::Probability(0.0))]),
                Some(number) => scored(number.parse().unwrap()),
                None => scored(self.says.as_f64().unwrap()),
            }
        })
    }
}

fn told(verdict: &Verdict) -> Told {
    let v = verdict.clone();
    (v.action.as_str().into(), v.reason, v.risk, v.backend, v.fast)
}

fn same(got: &Told, want: &Told) -> bool {
    let close = match (got.2, want.2) {
        (Some(a), Some(b)) => (a - b).abs() < 1e-12,
        (a, b) => a == b,
    };
    close && (&got.0, &got.1, &got.3, got.4) == (&want.0, &want.1, &want.3, want.4)
}

impl Case {
    fn element(&self, row: &Row) -> Element {
        Element {
            app: self.app.clone().unwrap_or_default(),
            ..row.into()
        }
    }

    fn command(&self) -> Command {
        match &self.own {
            Some(own) => line_on(&self.line, &self.element(own)),
            None => line(&self.line),
        }
    }

    fn gate(&self, yes: bool) -> (Gate, Rc<User>, Rc<Says>) {
        let user = Rc::new(User {
            reported: RefCell::new(self.reported.clone()),
            yes: Cell::new(yes),
            ..User::default()
        });
        let decider = Rc::new(Says {
            says: self.says.clone(),
            text_only: self.text_only,
            ..Says::default()
        });
        let settings = Settings {
            platform: self.platform,
            live: self.live,
            asks: if self.confirmations { Asks::First } else { Asks::Never },
            risk_check: if self.off { RiskCheck::Off } else { RiskCheck::Mutating },
            fast_path: self.fast_path,
            threshold: self.threshold,
            timeout: Duration::from_secs(2),
        };
        let keyboard = Rc::new(Keyboard::holding(holds(&self.held), &self.typed, self.overflow));
        let used = (!self.says.is_null()).then(|| decider.clone() as Rc<dyn Decider>);
        (Gate::new(used, user.clone(), settings, keyboard), user, decider)
    }

    /// What it says of `cmd`, and what it asks the decider.
    async fn assess(&self, cmd: &Command) -> (Verdict, Option<String>) {
        let landing = Landing {
            targets: self.targets.iter().map(|row| Arc::new(self.element(row))).collect(),
            held: holds(&self.planned),
        };
        let (gate, _, decider) = self.gate(false);
        let verdict = gate.assess(cmd, None, &self.context, &landing, self.fast).await;
        (verdict, decider.asked.take())
    }

    async fn check(&self) -> Result<(), String> {
        let cmd = self.command();
        let Some(given) = &self.given else {
            let (verdict, asked) = self.assess(&cmd).await;
            let got = told(&verdict);
            let want = self.want.says.as_ref().unwrap();
            if same(&got, want) && asked == self.want.asked {
                return Ok(());
            }
            return Err(format!("{got:?} {asked:?}\nrecorded: {want:?} {:?}", self.want.asked));
        };
        let verdict = Verdict {
            action: match given.action.as_deref().unwrap_or("allow") {
                "allow" => Action::Allow,
                "confirm" => Action::Confirm,
                _ => Action::Deny,
            },
            reason: given.reason.clone(),
            risk: given.risk,
            backend: given.backend.clone(),
            decision_ms: None,
            fast: given.quick,
            ..Verdict::allow("")
        };
        for (yes, want) in [(true, &self.want.yes), (false, &self.want.no)] {
            let Some(want) = want else { continue };
            let (gate, user, _) = self.gate(yes);
            let end = gate.finalize(&cmd, verdict.clone()).await;
            let turn = told(&user.decided.take()[0]);
            let asked = user.asked.take().pop().map(|ask| ask.summary);
            let (typed, overflow) = gate.keyboard.typed();
            let held = gate.held().into_iter().map(|hold| hold.name().to_owned()).collect();
            let end: End = (end.action.as_str().into(), end.reason, held, typed, overflow);
            let want_turn = self.want.turn.as_ref().unwrap();
            if !same(&turn, want_turn) || asked != self.want.asked || end != *want {
                let recorded = (want_turn, &self.want.asked, want);
                return Err(format!("yes={yes}: {:?}\nrecorded: {recorded:?}", (turn, asked, end)));
            }
        }
        Ok(())
    }
}

/// A character that repeats many times stands once in the file, with how often,
/// between two U+F8FF.
fn unsqueeze(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(unsqueeze),
        Value::Object(fields) => fields.values_mut().for_each(unsqueeze),
        Value::String(text) if text.contains('\u{f8ff}') => {
            let parts = text
                .split('\u{f8ff}')
                .enumerate()
                .map(|(i, part)| match part.chars().next() {
                    Some(c) if i % 2 == 1 => c.to_string().repeat(part[c.len_utf8()..].parse().unwrap()),
                    _ => part.to_owned(),
                });
            *text = parts.collect();
        }
        _ => {}
    }
}

/// Each as it stands in the file, and as it is read.
fn cases() -> Vec<(Value, Case)> {
    let mut cases: Vec<Value> = serde_json::from_str(include_str!("../../tests/fixtures/runs.json")).unwrap();
    assert!(!cases.is_empty());
    cases.iter_mut().for_each(unsqueeze);
    let read = |json: Value| (json.clone(), serde_json::from_value(json).unwrap());
    cases.into_iter().map(read).collect()
}

/// A line break in what is typed is a Return, in the same place.
#[tokio::test(start_paused = true)]
async fn several_lines_ask_wherever_a_return_does() {
    let mut wrong = vec![];
    for (json, mut case) in cases() {
        let cmd = case.command();
        if case.given.is_some() || !cmd.typed().is_some_and(has_line_break) {
            continue;
        }
        let (typed, _) = case.assess(&cmd).await;
        case.targets = case.own.take().map_or(case.targets, |own| vec![own]);
        let (pressed, _) = case.assess(&line("press return")).await;
        if typed.action < pressed.action {
            wrong.push(format!("{json}\ntyped: {typed:?}\npressed: {pressed:?}"));
        }
    }
    assert!(wrong.is_empty(), "{} are looser:\n{}", wrong.len(), wrong.join("\n\n"));
}

#[tokio::test(start_paused = true)]
async fn every_call_is_answered_as_recorded() {
    let cases = cases();
    let mut wrong = vec![];
    for (json, case) in &cases {
        if let Err(difference) = case.check().await {
            let case = format!("{json}\nnow: {difference}");
            wrong.push(case.chars().take(2000).collect::<String>());
        }
    }
    let shown = wrong[..wrong.len().min(20)].join("\n\n");
    assert!(
        wrong.is_empty(),
        "{} of {} cases differ:\n{shown}",
        wrong.len(),
        cases.len()
    );
}
