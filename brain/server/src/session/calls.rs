//! What another program asks of a session (`freefall mcp`), and the answers.

use std::rc::Rc;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use freefall_gate::AskedFor;
use freefall_kernel::decider::{Answer, Judgment, Kind};
use freefall_kernel::{Observation, Question, egress};
use freefall_planner::Ended;
use freefall_protocol::{Label, Mode, Origin};
use serde::Deserialize;
use serde_json::{Value, json};

use super::Session;
use super::asked::{Asked, Cause};
use super::planning::{How, Wanted};
use super::refusal::BUSY;
use super::workplace::{By, Workplace, needs_an_app};

/// The model behind a judgment sees this many of the last frames.
const JUDGED_FRAMES: usize = 1;
const NO_JUDGE: &str = "nobody can answer questions about the screen: set a decider that asks a model in your config";

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Call {
    /// The screen, the mode and the tasks.
    Observe,
    Tasks,
    TaskStatus {
        id: u64,
    },
    SetMode {
        mode: Mode,
    },
    Stop,
    RunTask {
        text: String,
        mode: Option<Mode>,
        provider: Option<String>,
        decider: Option<String>,
    },
    Act {
        lines: Vec<String>,
    },
    /// Questions about the screen.
    Decide {
        questions: Vec<Ask>,
    },
}

#[derive(Debug, Deserialize)]
pub struct Ask {
    name: String,
    kind: AskKind,
    instructions: String,
    options: Option<Vec<String>>,
    levels: Option<u32>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum AskKind {
    Predicate,
    Choice,
    Score,
}

impl Session {
    pub async fn call(&self, call: Call) -> Result<Value, String> {
        let place = &self.place;
        Ok(match call {
            Call::Observe => {
                place.screen.fresh().await?;
                let frame = place.screen.ring.newest().ok_or("no screen frame")?;
                json!({
                    "jpeg": BASE64_STANDARD.encode(&frame.jpeg),
                    "seq": frame.seq,
                    "label": place.client.wire.label().as_str(),
                    "mode": place.terms.mode(),
                    "tasks": tasks(place),
                })
            }
            Call::Tasks => tasks(place),
            Call::TaskStatus { id } => {
                // Another session or another run of the brain may have had it.
                let report = place.board.report(id);
                report.ok_or("unknown task: not started in this app session")?
            }
            Call::SetMode { mode } => {
                if place.floor.is_busy() {
                    return Err(BUSY.into());
                }
                place.terms.switch(mode)?;
                json!({ "mode": mode })
            }
            Call::Stop => {
                self.stop().await;
                json!({"stopped": true})
            }
            Call::RunTask {
                text,
                mode,
                provider,
                decider,
            } => {
                // The caller says where the screen goes only within what the
                // user allowed.
                let allowed = |job, spec: Option<String>| {
                    spec.map(|spec| egress::check(job, &spec, &place.config).map(str::to_owned))
                        .transpose()
                };
                let how = How {
                    mode,
                    model: allowed(egress::Job::Planner, provider)?,
                    decider: allowed(egress::Job::Decider, decider)?,
                    ..How::default()
                };
                let wanted = Wanted {
                    how,
                    asked: Some(AskedFor::by_a_program()),
                    ..Wanted::new(text, Origin::Model)
                };
                let started = self.planning.start(wanted);
                let task = started.map_err(|refusal| refusal.to_string())?.task;
                json!(place.board.report(task))
            }
            Call::Act { lines } => {
                let turn = place.floor.take().ok_or(BUSY)?;
                if lines.iter().any(|line| needs_an_app(line)) {
                    place.next_by(By::Program);
                }
                let cause = Cause {
                    asked: AskedFor::by_a_program(),
                    ..Cause::default()
                };
                let ended = place.act(Rc::new(turn), Asked::once(cause), lines).await;
                let ended = ended.map_err(|refusal| refusal.to_string())?;
                json!(ended.iter().map(Ended::to_string).collect::<Vec<_>>())
            }
            Call::Decide { questions } => {
                let questions = questions.into_iter().map(Ask::read).collect::<Result<Vec<_>, _>>()?;
                let answers = judge(place, &questions).await?;
                json!(answers.iter().map(describe).collect::<Vec<_>>())
            }
        })
    }
}

fn tasks(place: &Workplace) -> Value {
    json!(place.board.reports(usize::MAX))
}

async fn judge(place: &Workplace, questions: &[Question]) -> Result<Vec<Answer>, String> {
    let judge = place.decider()?.ok_or(NO_JUDGE)?;
    place.screen.fresh().await?;
    let images = place.screen.ring.latest(JUDGED_FRAMES);
    let about = Observation {
        images: &images,
        ..Observation::default()
    };
    let _thinking = Thinking::about(place);
    judge.decide(questions, about).await.map_err(|e| e.to_string())
}

/// The screen goes to a model now, and the user sees that something works.
struct Thinking<'a>(&'a Workplace);

impl<'a> Thinking<'a> {
    fn about(place: &'a Workplace) -> Thinking<'a> {
        let thinking = Thinking(place);
        thinking.show(Label::Thinking);
        thinking
    }

    /// What acts shows its own label.
    fn show(&self, label: Label) {
        if !self.0.floor.is_busy() {
            self.0.show(label);
        }
    }
}

impl Drop for Thinking<'_> {
    fn drop(&mut self) {
        self.show(Label::Listening);
    }
}

impl Ask {
    fn read(self) -> Result<Question, String> {
        let kind = match (self.kind, self.options, self.levels) {
            (AskKind::Predicate, ..) => Kind::Predicate,
            (AskKind::Choice, Some(options), _) if !options.is_empty() => Kind::Choice(options),
            (AskKind::Score, _, Some(levels @ 2..=10)) => Kind::Score { levels },
            (AskKind::Choice, ..) => return Err(format!("{}: a choice needs options", self.name)),
            (AskKind::Score, ..) => return Err(format!("{}: a score needs 2 to 10 levels", self.name)),
        };
        Ok(Question {
            name: self.name.into(),
            kind,
            instructions: self.instructions.into(),
        })
    }
}

fn describe(answer: &Answer) -> Value {
    let mut report = match &answer.judgment {
        Judgment::Probability(p) => json!({"kind": "predicate", "probability": p}),
        Judgment::Score(score) => json!({"kind": "score", "score": score}),
        Judgment::Choice {
            choice,
            probabilities,
            confidence,
        } => {
            json!({"kind": "choice", "choice": choice, "probabilities": probabilities, "confidence": confidence})
        }
    };
    report["name"] = json!(answer.name);
    report["latency_ms"] = json!(answer.latency_ms);
    report["backend"] = json!(answer.backend);
    report
}
