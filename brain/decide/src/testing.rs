//! What the tests of the adapters share.

use std::rc::Rc;

use freefall_kernel::Frame;
use freefall_kernel::config::Env;
use freefall_kernel::decider::{DecideError, Decider, Judgment, Kind, Observation, Question};

pub fn predicate(name: &'static str) -> Question {
    question(name, Kind::Predicate)
}

pub fn choice(name: &'static str, options: &[&str]) -> Question {
    let options = options.iter().map(|o| o.to_string()).collect();
    question(name, Kind::Choice(options))
}

pub fn score(name: &'static str, levels: u32) -> Question {
    question(name, Kind::Score { levels })
}

fn question(name: &'static str, kind: Kind) -> Question {
    Question {
        name: name.into(),
        kind,
        instructions: "Which one?".into(),
    }
}

pub fn chosen(choice: &str, probabilities: &[(&str, f64)], confidence: Option<f64>) -> Judgment {
    Judgment::Choice {
        choice: choice.into(),
        probabilities: probabilities.iter().map(|(o, p)| (o.to_string(), *p)).collect(),
        confidence,
    }
}

/// A screenshot whose bytes are not a picture: no adapter looks inside.
pub fn frame() -> Rc<Frame> {
    Rc::new(Frame::new(b"\xff\xd8jpeg".to_vec(), 10, 10, 0.0))
}

pub fn env(vars: &[(&str, &str)]) -> Env {
    vars.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

pub async fn judgments(
    decider: &dyn Decider,
    questions: &[Question],
    about: Observation<'_>,
) -> Result<Vec<Judgment>, DecideError> {
    let answers = decider.decide(questions, about).await?;
    assert!(answers.iter().all(|answer| answer.backend == decider.name()));
    assert!(
        answers
            .iter()
            .zip(questions)
            .all(|(answer, question)| answer.name == question.name)
    );
    Ok(answers.into_iter().map(|answer| answer.judgment).collect())
}
