//! Every call of the Python gate in `tests/fixtures/runs.json`, made again
//! here: the same verdict, reason, question and keys. `tests/gate.rs` says in
//! words what matters in them.

use std::cell::{Cell, RefCell};

use freefall_kernel::decider::{DecideError, Judgment};
use freefall_kernel::{Answer, Observation, Question};
use serde::Deserialize;

use super::*;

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

    fn ask(&self, ask: Ask) -> LocalBoxFuture<'_, bool> {
        self.asked.borrow_mut().push(ask);
        Box::pin(async { self.yes.get() })
    }
}

/// One call of the Python gate (`tests/fixtures/runs.py`). What is left out is
/// as in `Case::usual`.
#[derive(Deserialize)]
#[serde(default)]
struct Case {
    platform: Platform,
    live: bool,
    confirmations: bool,
    off: bool,
    fast_path: bool,
    threshold: f64,
    held: BTreeSet<String>,
    reported: Option<Vec<String>>,
    typed: String,
    overflow: bool,

    verb: String,
    args: serde_json::Map<String, Value>,
    raw: String,

    targets: Vec<Value>,
    planned: BTreeSet<String>,
    app: Option<String>,
    context: String,
    fast: bool,
    says: Value,
    text_only: bool,

    given: Option<Given>,
    want: Want,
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

type Told = (String, String, Option<f64>, String, bool);
/// Action, reason, held keys, typed line, whether that is cut.
type End = (String, String, BTreeSet<String>, String, bool);

#[derive(Deserialize, Default)]
#[serde(default)]
struct Want {
    /// `assess`.
    says: Option<Told>,
    /// `finalize`: before the user is asked, and after each answer.
    turn: Option<Told>,
    /// What the decider was asked, in these words, or the user, in others.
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
            held: BTreeSet::new(),
            reported: Some(vec![]),
            typed: String::new(),
            overflow: false,
            verb: String::new(),
            args: Default::default(),
            raw: String::new(),
            targets: vec![],
            planned: BTreeSet::new(),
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
    fn command(&self) -> Command {
        Command::new(&self.verb, self.args.clone(), &self.raw, 0)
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
            confirmations: self.confirmations,
            risk_check: if self.off { RiskCheck::Off } else { RiskCheck::Mutating },
            fast_path: self.fast_path,
            threshold: self.threshold,
            timeout: Duration::from_secs(2),
        };
        let keyboard = Rc::new(Keyboard::holding(self.held.clone(), &self.typed, self.overflow));
        let used = (!self.says.is_null()).then(|| decider.clone() as Rc<dyn Decider>);
        (Gate::new(used, user.clone(), settings, keyboard), user, decider)
    }

    async fn check(&self) -> Result<(), String> {
        let cmd = self.command();
        let Some(given) = &self.given else {
            let landing = Landing {
                targets: self.targets.clone(),
                held: self.planned.clone(),
                app: self.app.clone(),
            };
            let (gate, _, decider) = self.gate(false);
            let got = told(&gate.assess(&cmd, None, &self.context, &landing, self.fast).await);
            let want = self.want.says.as_ref().unwrap();
            let asked = decider.asked.take();
            if same(&got, want) && asked == self.want.asked {
                return Ok(());
            }
            return Err(format!("{got:?} {asked:?}\npython {want:?} {:?}", self.want.asked));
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
            target: None,
        };
        for (yes, want) in [(true, &self.want.yes), (false, &self.want.no)] {
            let Some(want) = want else { continue };
            let (gate, user, _) = self.gate(yes);
            let end = gate.finalize(&cmd, verdict.clone()).await;
            let turn = told(&user.decided.take()[0]);
            let asked = user.asked.take().pop().is_some();
            let (typed, overflow) = gate.keyboard.typed();
            let end: End = (end.action.as_str().into(), end.reason, gate.held(), typed, overflow);
            let want_turn = self.want.turn.as_ref().unwrap();
            if !same(&turn, want_turn) || asked != self.want.asked.is_some() || end != *want {
                let python = (want_turn, &self.want.asked, want);
                return Err(format!("yes={yes}: {:?}\npython {python:?}", (turn, asked, end)));
            }
        }
        Ok(())
    }
}

/// `runs.py` writes a character repeated many times once, with how often.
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

#[tokio::test(start_paused = true)]
async fn every_call_says_the_same_as_in_python() {
    let mut cases: Vec<Value> = serde_json::from_str(include_str!("../../tests/fixtures/runs.json")).unwrap();
    assert!(cases.len() > 8_000);
    let mut wrong = vec![];
    for json in &mut cases {
        unsqueeze(json);
        let case: Case = serde_json::from_value(json.clone()).unwrap();
        if let Err(difference) = case.check().await {
            let case = format!("{json}\nrust   {difference}");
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
