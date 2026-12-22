//! The offline word check: no network, no key, an answer at once.

use std::collections::BTreeSet;

use freefall_gate::words::{imperative, risk_level};
use freefall_kernel::decider::{Answer, DecideError, Decider, Judgment, Kind, Observation, Question};
use futures_util::future::{LocalBoxFuture, ready};
use tokio::time::Instant;

use crate::answers::answers;

const NAME: &str = "local";

pub struct Local;

impl Decider for Local {
    fn name(&self) -> &str {
        NAME
    }

    fn decide<'a>(
        &'a self,
        questions: &'a [Question],
        about: Observation<'a>,
    ) -> LocalBoxFuture<'a, Result<Vec<Answer>, DecideError>> {
        let started = Instant::now();
        let judgments = questions.iter().map(|q| judge(q, about.text)).collect();
        Box::pin(ready(Ok(answers(NAME, questions, judgments, started))))
    }
}

fn judge(question: &Question, text: &str) -> Judgment {
    match &question.kind {
        Kind::Predicate => Judgment::Probability(match &*question.name {
            "addressed_to_agent" if imperative(text) => 0.85,
            "addressed_to_agent" => 0.3,
            "needs_replan" => 0.1,
            _ => 0.5,
        }),
        Kind::Choice(options) => closest(options, text),
        Kind::Score { levels } => Judgment::Score(risk_level(text, *levels).into()),
    }
}

/// The option that shares the most words with the text, the first of them when
/// several do.
fn closest(options: &[String], text: &str) -> Judgment {
    let said = words(text);
    let shared = |option: &String| words(option).intersection(&said).count() as f64 + 0.01;
    let shared: Vec<f64> = options.iter().map(shared).collect();
    let total: f64 = shared.iter().sum();
    let best = (0..options.len()).reduce(|best, i| if shared[i] > shared[best] { i } else { best });
    Judgment::Choice {
        choice: best.map(|i| options[i].clone()).unwrap_or_default(),
        probabilities: options.iter().cloned().zip(shared.iter().map(|n| n / total)).collect(),
        confidence: None,
    }
}

fn words(text: &str) -> BTreeSet<String> {
    let text = text.to_lowercase();
    let words = text.split(|c: char| !c.is_alphanumeric() && c != '_');
    words.filter(|word| !word.is_empty()).map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use freefall_kernel::decider::{addressed_to_agent, needs_replan, step_done};

    use super::*;
    use crate::testing::{choice, score};

    async fn decide(questions: &[Question], text: &str) -> Vec<Answer> {
        let about = Observation {
            text,
            ..Observation::default()
        };
        Local.decide(questions, about).await.unwrap()
    }

    #[tokio::test]
    async fn scores_the_words_on_the_levels_of_the_question() {
        for (text, levels, risk) in [
            ("delete", 5, 4.0),
            ("Task: enter your password", 5, 4.0),
            ("send", 10, 9.0),
            ("send", 3, 2.0),
            ("save", 5, 2.0),
            ("save", 3, 1.0),
            ("save and send", 5, 4.0),
            ("click the search field", 5, 0.0),
            ("postcard", 5, 0.0),
            ("", 5, 0.0),
        ] {
            let answers = decide(&[score("risk", levels)], text).await;
            assert_eq!(answers[0].score(), Some(risk), "{text}, {levels} levels");
        }
    }

    #[tokio::test]
    async fn hears_who_a_request_is_for() {
        for (text, p) in [
            ("please open the browser", 0.85),
            ("freefall, what is this", 0.85),
            ("abre el correo, por favor", 0.85),
            ("nice weather today", 0.3),
        ] {
            assert_eq!(
                decide(&[addressed_to_agent()], text).await[0].probability(),
                Some(p),
                "{text}"
            );
        }
        let answers = decide(&[needs_replan(), step_done()], "open it").await;
        assert_eq!(
            (answers[0].probability(), answers[1].probability()),
            (Some(0.1), Some(0.5))
        );
    }

    #[tokio::test]
    async fn chooses_the_option_that_shares_the_most_words() {
        for (options, text, chosen) in [
            (
                &["Save As", "Open Recent", "Close Tab"][..],
                "open the RECENT file",
                "Open Recent",
            ),
            (&["alpha", "beta"], "nothing in common", "alpha"),
            (
                &["Datei öffnen", "Datei löschen"],
                "bitte die datei LÖSCHEN",
                "Datei löschen",
            ),
            // One word, with the underscore.
            (&["save_as", "as you like"], "as", "as you like"),
            (&["x"], "hello", "x"),
            // Nothing to choose from: no choice.
            (&[], "anything", ""),
        ] {
            let answers = decide(&[choice("target", options)], text).await;
            let Judgment::Choice {
                choice,
                probabilities,
                confidence: None,
            } = &answers[0].judgment
            else {
                panic!("{:?}", answers[0]);
            };
            assert_eq!(choice, chosen, "{text}");
            assert_eq!(probabilities.len(), options.len());
            let total: f64 = probabilities.values().sum();
            assert!(options.is_empty() || (total - 1.0).abs() < 1e-9, "{probabilities:?}");
            assert!(probabilities.values().all(|p| *p <= probabilities[chosen]));
        }
    }

    #[tokio::test]
    async fn answers_every_question_in_order() {
        let questions = [score("risk", 5), choice("target", &["x"]), step_done()];
        let answers = decide(&questions, "hello").await;
        let names: Vec<&str> = answers.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, ["risk", "target", "step_done"]);
        assert!(answers.iter().all(|a| a.backend == Local.name() && a.latency_ms >= 0.0));
        assert_eq!(decide(&[], "hello").await, []);
    }
}
