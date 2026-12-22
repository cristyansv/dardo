//! A decider that plays a script, for offline tests and benchmarks.

use std::collections::BTreeMap;
use std::time::Duration;

use freefall_kernel::config::{ConfigError, Env};
use freefall_kernel::decider::{Answer, DecideError, Decider, Judgment, Kind, Observation, Question};
use futures_util::future::LocalBoxFuture;
use serde_json::{Map, Value};
use tokio::time::Instant;

use crate::answers::answers;

const NAME: &str = "fake";
const ANSWERS: &str = "FREEFALL_FAKE_ANSWERS";
const WAIT_MS: &str = "FREEFALL_FAKE_DECIDE_MS";

pub struct Fake {
    script: Map<String, Value>,
    wait: Duration,
}

impl Fake {
    /// `FREEFALL_FAKE_ANSWERS` holds a JSON object of answers by question
    /// name: a probability, an option or a score. `FREEFALL_FAKE_DECIDE_MS` is
    /// how long they take.
    pub fn new(env: &Env) -> Result<Fake, ConfigError> {
        let script = serde_json::from_str(env.get(ANSWERS).unwrap_or("{}"))
            .map_err(|_| ConfigError::new(format!("{ANSWERS} must be a JSON object of answers by question name")))?;
        let ms = env.get(WAIT_MS).unwrap_or("0");
        let wait = ms.trim().parse().ok();
        let wait = wait.and_then(|ms: f64| Duration::try_from_secs_f64(ms / 1000.0).ok());
        let wait =
            wait.ok_or_else(|| ConfigError::new(format!("{WAIT_MS} must be a number of milliseconds, got {ms:?}")))?;
        Ok(Fake { script, wait })
    }

    /// `None`: the script answers a question of another kind.
    fn judge(&self, question: &Question) -> Option<Judgment> {
        let scripted = self.script.get(&*question.name);
        let number = |unscripted| scripted.map_or(Some(unscripted), Value::as_f64);
        Some(match &question.kind {
            Kind::Predicate => Judgment::Probability(number(0.5)?),
            Kind::Score { .. } => Judgment::Score(number(0.0)?),
            Kind::Choice(options) => Judgment::Choice {
                choice: match scripted {
                    Some(choice) => choice.as_str()?.to_owned(),
                    None => options.first().cloned().unwrap_or_default(),
                },
                probabilities: BTreeMap::new(),
                confidence: None,
            },
        })
    }
}

impl Decider for Fake {
    fn name(&self) -> &str {
        NAME
    }

    fn decide<'a>(
        &'a self,
        questions: &'a [Question],
        _about: Observation<'a>,
    ) -> LocalBoxFuture<'a, Result<Vec<Answer>, DecideError>> {
        Box::pin(async move {
            let started = Instant::now();
            if !self.wait.is_zero() {
                tokio::time::sleep(self.wait).await;
            }
            let judgments: Option<_> = questions.iter().map(|q| self.judge(q)).collect();
            let judgments = judgments
                .ok_or_else(|| DecideError::Malformed(format!("{ANSWERS} answers a question of another kind")))?;
            Ok(answers(NAME, questions, judgments, started))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{choice, chosen, env, predicate, score};

    async fn judgments(script: &str) -> Result<Vec<Judgment>, DecideError> {
        let fake = Fake::new(&env(&[(ANSWERS, script)])).unwrap();
        let questions = [predicate("done"), choice("target", &["a", "b"]), score("risk", 5)];
        let answers = fake.decide(&questions, Observation::default()).await?;
        assert!(answers.iter().all(|a| a.backend == fake.name()));
        Ok(answers.into_iter().map(|a| a.judgment).collect())
    }

    #[tokio::test]
    async fn plays_the_answers_of_the_script() {
        assert_eq!(
            judgments("").await,
            Ok(vec![
                Judgment::Probability(0.5),
                chosen("a", &[], None),
                Judgment::Score(0.0)
            ])
        );
        // A test may play a broken decider: what it says is not checked here.
        assert_eq!(
            judgments(r#"{"done": 0.9, "target": "b", "risk": 40}"#).await,
            Ok(vec![
                Judgment::Probability(0.9),
                chosen("b", &[], None),
                Judgment::Score(40.0)
            ])
        );
        for script in [r#"{"risk": "high"}"#, r#"{"done": true}"#, r#"{"target": 2}"#] {
            assert!(judgments(script).await.is_err(), "{script}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn takes_as_long_as_the_script_says() {
        let fake = Fake::new(&env(&[(WAIT_MS, "250")])).unwrap();
        let answers = fake.decide(&[score("risk", 5)], Observation::default()).await.unwrap();
        assert_eq!(answers[0].latency_ms, 250.0);
    }

    #[test]
    fn a_script_that_cannot_be_read_is_an_error_of_the_settings() {
        for (name, value) in [
            (ANSWERS, "risk=1"),
            (ANSWERS, "[1]"),
            (WAIT_MS, "soon"),
            (WAIT_MS, "-5"),
        ] {
            let error = Fake::new(&env(&[(name, value)])).err().expect(value);
            assert!(error.to_string().starts_with(name), "{error}");
        }
    }
}
