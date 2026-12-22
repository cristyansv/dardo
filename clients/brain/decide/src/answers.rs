//! What may be asked, and what counts as an answer.
//!
//! A reply is untrusted input: one answer that is missing, extra, of another
//! kind or out of range makes all of it unusable. The reasons given here never
//! hold a word of the reply.

use std::collections::{BTreeMap, BTreeSet};

use freefall_kernel::decider::{Answer, DecideError, Judgment, Kind, Question};
use serde_json::Value;
use tokio::time::Instant;

/// How a reply holds its answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// A list, each with the name of its question: `{"name": "done", "type":
    /// "predicate", "probability": 0.9}`. The type may be missing.
    Listed,
    /// An object by question name, `{"done": {"type": "noul", "noul": 0.9}}`,
    /// that calls the options by their [`option_ids`].
    ByName,
}

/// Ask through `backend`: nothing goes out without a question, or with one that
/// no reply could answer.
pub async fn ask(
    backend: &str,
    questions: &[Question],
    judged: impl Future<Output = Result<Vec<Judgment>, DecideError>>,
) -> Result<Vec<Answer>, DecideError> {
    if questions.is_empty() {
        return Ok(vec![]);
    }
    check(questions).map_err(|why| DecideError::Malformed(why.into()))?;
    let started = Instant::now();
    let judgments = judged.await?;
    Ok(answers(backend, questions, judgments, started))
}

pub fn answers(backend: &str, questions: &[Question], judgments: Vec<Judgment>, started: Instant) -> Vec<Answer> {
    let latency_ms = started.elapsed().as_secs_f64() * 1000.0;
    let answer = |(question, judgment): (&Question, Judgment)| Answer {
        name: question.name.to_string(),
        judgment,
        latency_ms,
        backend: backend.to_owned(),
    };
    questions.iter().zip(judgments).map(answer).collect()
}

pub fn unusable(backend: &str, why: &str) -> DecideError {
    DecideError::Malformed(format!("{backend} sent no usable answers: {why}"))
}

fn check(questions: &[Question]) -> Result<(), &'static str> {
    let mut names = BTreeSet::new();
    for question in questions {
        match &question.kind {
            _ if question.name.is_empty() => return Err("Invalid question"),
            _ if !names.insert(&question.name) => return Err("Duplicate question name"),
            Kind::Choice(options) if options.len() < 2 || BTreeSet::from_iter(options).len() < options.len() => {
                return Err("Provide at least two distinct options");
            }
            Kind::Score { levels } if !(2..=10).contains(levels) => return Err("Provide 2 to 10 score levels"),
            _ => {}
        }
    }
    Ok(())
}

/// One judgment for each question, in order, out of exactly one answer for
/// each.
pub fn read(questions: &[Question], reply: &Value, shape: Shape) -> Result<Vec<Judgment>, &'static str> {
    let rows: Vec<(&str, &Value)> = match (shape, &reply["answers"]) {
        (Shape::Listed, Value::Array(rows)) => {
            let named = rows.iter().map(|row| Some((row["name"].as_str()?, row)));
            named.collect::<Option<_>>().ok_or("an answer has no name")?
        }
        (Shape::ByName, Value::Object(rows)) => rows.iter().map(|(name, row)| (name.as_str(), row)).collect(),
        _ => return Err("it holds no answers"),
    };
    if rows.len() != questions.len() {
        return Err("it does not hold one answer for each question");
    }
    let judged = questions.iter().map(|question| {
        let row = rows.iter().find(|(name, _)| *name == question.name);
        judge(question, row.ok_or("a question has no answer")?.1, shape)
    });
    judged.collect()
}

fn judge(question: &Question, row: &Value, shape: Shape) -> Result<Judgment, &'static str> {
    let listed = shape == Shape::Listed;
    let (kind, value) = match question.kind {
        Kind::Predicate if listed => ("predicate", "probability"),
        Kind::Predicate => ("noul", "noul"),
        Kind::Choice(_) => ("choice", "choice"),
        Kind::Score { .. } => ("score", "score"),
    };
    if row.get("type").map_or(!listed, |given| given != kind) {
        return Err("an answer is of another kind");
    }
    // Checked for every kind: a reply that is wrong about one number is not
    // trusted with the others.
    let probabilities = probabilities(&row["probabilities"], shape)?;
    let confidence = match &row["confidence"] {
        Value::Null => None,
        given => Some(number(given, 1.0)?),
    };
    let value = &row[value];
    Ok(match &question.kind {
        Kind::Predicate => Judgment::Probability(number(value, 1.0)?),
        Kind::Score { levels } => Judgment::Score(number(value, f64::from(*levels) - 1.0)?),
        Kind::Choice(options) => {
            let ids = if listed { options.clone() } else { option_ids(options) };
            let option = |id: &str| Some(options[ids.iter().position(|known| known == id)?].clone());
            let choice = value.as_str().and_then(option).ok_or("it chose none of the options")?;
            let by_option = |given: BTreeMap<String, f64>| {
                let all = given.into_iter().map(|(id, p)| Some((option(&id)?, p)));
                let all: Option<BTreeMap<_, _>> = all.collect();
                all.filter(|all| all.len() == options.len())
                    .ok_or("its probabilities are not one for each option")
            };
            Judgment::Choice {
                choice,
                probabilities: probabilities.map(by_option).transpose()?.unwrap_or_default(),
                confidence,
            }
        }
    })
}

/// `None` when the answer has none. A list has pairs, `{"value": "a",
/// "probability": 0.8}`, where a value may be a level.
fn probabilities(given: &Value, shape: Shape) -> Result<Option<BTreeMap<String, f64>>, &'static str> {
    const WRONG: &str = "its probabilities make no sense";
    let name = |value: &Value| value.as_str().map_or_else(|| value.to_string(), str::to_owned);
    let pairs: Vec<(String, &Value)> = match given {
        Value::Null => return Ok(None),
        Value::Object(all) => all.iter().map(|(name, p)| (name.clone(), p)).collect(),
        Value::Array(all) if shape == Shape::Listed => {
            let pairs = all
                .iter()
                .map(|pair| Some((name(pair.get("value")?), pair.get("probability")?)));
            pairs.collect::<Option<_>>().ok_or(WRONG)?
        }
        _ => return Err(WRONG),
    };
    let checked = pairs.into_iter().map(|(name, p)| Ok((name, number(p, 1.0)?)));
    checked.collect::<Result<_, _>>().map(Some)
}

/// A number from 0 to `top`: not text, not a boolean.
fn number(value: &Value, top: f64) -> Result<f64, &'static str> {
    let number = value.as_f64().filter(|n| (0.0..=top).contains(n));
    number.ok_or("a number is missing or out of range")
}

/// What a service calls each option: the option itself where it may be an id,
/// otherwise `option 2`. An id is not empty, has no space around it and holds
/// no control character.
pub fn option_ids(options: &[String]) -> Vec<String> {
    let mut ids: Vec<String> = vec![];
    for (i, option) in options.iter().enumerate() {
        let fits = !option.is_empty() && option.trim() == option && !option.contains(char::is_control);
        let mut id = if fits && !ids.contains(option) {
            option.clone()
        } else {
            format!("option {}", i + 1)
        };
        // An option may itself be called "option 2".
        while ids.contains(&id) {
            id.push('*');
        }
        ids.push(id);
    }
    ids
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::Shape::{ByName, Listed};
    use super::*;
    use crate::testing::{choice, chosen, predicate, score};

    /// One question of each kind.
    fn questions() -> [Question; 3] {
        [
            predicate("done"),
            choice("target", &["Send", " padded "]),
            score("risk", 3),
        ]
    }

    /// The same answers in both shapes: rows by question name.
    fn reply(shape: Shape, rows: [Value; 3]) -> Value {
        let names = ["done", "target", "risk"];
        if shape == ByName {
            return json!({"answers": names.into_iter().zip(rows).collect::<BTreeMap<_, _>>()});
        }
        let named = names.into_iter().zip(rows).map(|(name, mut row)| {
            row["name"] = json!(name);
            row
        });
        json!({"answers": named.rev().collect::<Vec<_>>()})
    }

    #[test]
    fn reads_each_kind_in_the_order_of_the_questions() {
        let read = |shape, rows| read(&questions(), &reply(shape, rows), shape);
        let send = chosen("Send", &[("Send", 0.75), (" padded ", 0.25)], Some(0.5));
        let expected = vec![Judgment::Probability(0.25), send, Judgment::Score(1.5)];
        let listed = [
            json!({"type": "predicate", "probability": 0.25}),
            json!({"type": "choice", "choice": "Send", "confidence": 0.5, "probabilities": [
                {"value": "Send", "probability": 0.75}, {"value": " padded ", "probability": 0.25}]}),
            json!({"type": "score", "score": 1.5, "probabilities": [{"value": 0, "probability": 1}]}),
        ];
        assert_eq!(read(Listed, listed), Ok(expected.clone()));
        // The type may be missing in a list, and the probabilities an object.
        let untyped = [
            json!({"probability": 0.25}),
            json!({"choice": "Send", "confidence": 0.5, "probabilities": {"Send": 0.75, " padded ": 0.25}}),
            json!({"score": 1.5, "confidence": null, "probabilities": null}),
        ];
        assert_eq!(read(Listed, untyped), Ok(expected.clone()));
        let by_name = [
            json!({"type": "noul", "noul": 0.25, "probabilities": {"yes": 0.25, "no": 0.75}}),
            json!({"type": "choice", "choice": "Send", "confidence": 0.5,
                "probabilities": {"Send": 0.75, "option 2": 0.25}}),
            json!({"type": "score", "score": 1.5, "legend": {"0": "x"}, "confidence": 0.7}),
        ];
        assert_eq!(read(ByName, by_name), Ok(expected));
    }

    #[test]
    fn the_ends_of_a_range_count() {
        for (question, row, judgment) in [
            (
                predicate("q"),
                json!({"type": "noul", "noul": 0}),
                Judgment::Probability(0.0),
            ),
            (
                predicate("q"),
                json!({"type": "noul", "noul": 1.0}),
                Judgment::Probability(1.0),
            ),
            (
                score("q", 5),
                json!({"type": "score", "score": 4}),
                Judgment::Score(4.0),
            ),
            (
                score("q", 10),
                json!({"type": "score", "score": 9}),
                Judgment::Score(9.0),
            ),
        ] {
            assert_eq!(
                read(&[question], &json!({"answers": {"q": row}}), ByName),
                Ok(vec![judgment])
            );
        }
    }

    #[test]
    fn a_choice_goes_by_its_id_and_comes_back_as_its_option() {
        let read = |row: Value| read(&questions()[1..2], &json!({"answers": {"target": row}}), ByName);
        assert_eq!(
            read(json!({"type": "choice", "choice": "option 2"})),
            Ok(vec![chosen(" padded ", &[], None)])
        );
        // The option is not its id.
        assert!(read(json!({"type": "choice", "choice": " padded "})).is_err());
        for (options, ids) in [
            (
                vec!["ok", " x ", "", "a\nb"],
                vec!["ok", "option 2", "option 3", "option 4"],
            ),
            (vec!["option 2", " x ", "ok"], vec!["option 2", "option 2*", "ok"]),
            (vec![" x ", "option 1"], vec!["option 1", "option 2"]),
        ] {
            let options: Vec<String> = options.into_iter().map(str::to_owned).collect();
            assert_eq!(option_ids(&options), ids);
        }
    }

    /// Rows that answer nothing, whatever the shape. `kind` and `value` are
    /// what a right answer to the question holds.
    #[test]
    fn a_reply_that_is_wrong_in_one_place_is_not_used() {
        for shape in [Listed, ByName] {
            let (kind, value) = if shape == ByName {
                ("noul", "noul")
            } else {
                ("predicate", "probability")
            };
            let good = || {
                [
                    json!({"type": kind, value: 0.5}),
                    json!({"type": "choice", "choice": "Send"}),
                    json!({"type": "score", "score": 1}),
                ]
            };
            let used = |rows| read(&questions(), &reply(shape, rows), shape).is_ok();
            assert!(used(good()), "{shape:?}");
            for (i, field, wrong) in [
                (0, value, json!(null)),
                (0, value, json!(1.2)),
                (0, value, json!(-0.1)),
                (0, value, json!(false)),
                (0, value, json!("0.5")),
                (0, "type", json!("refusal")),
                (0, "type", json!("score")),
                (0, "type", json!(null)),
                (0, "confidence", json!(1.1)),
                (0, "confidence", json!("high")),
                (0, "probabilities", json!("x")),
                (0, "probabilities", json!([{"value": "a"}])),
                (0, "probabilities", json!([{"probability": 0.5}])),
                (0, "probabilities", json!([0.5])),
                (0, "probabilities", json!({"yes": 7})),
                (1, "choice", json!("Delete")),
                (1, "choice", json!(null)),
                (1, "choice", json!(["Send"])),
                (1, "confidence", json!(-1)),
                (1, "probabilities", json!({"Send": 1.0})),
                (1, "probabilities", json!({})),
                (1, "probabilities", json!({"Send": 0.5, "Delete": 0.5})),
                (2, "score", json!(null)),
                (2, "score", json!(2.01)),
                (2, "score", json!(-1)),
                (2, "score", json!("0")),
                (2, "score", json!(false)),
                (2, "type", json!("predicate")),
                (2, "probabilities", json!({"0": -0.5})),
            ] {
                let mut rows = good();
                rows[i][field] = wrong.clone();
                assert!(!used(rows), "{shape:?}: {field} of answer {i} is {wrong}");
            }
        }
    }

    #[test]
    fn a_reply_holds_one_answer_for_each_question_and_no_other() {
        let row = |name: &str| json!({"name": name, "type": "score", "score": 0});
        for reply in [
            json!(null),
            json!([]),
            json!("0"),
            json!({}),
            json!({"answers": null}),
            json!({"answers": []}),
            json!({"answers": {"risk": {"type": "score", "score": 0}}}),
            json!({"answers": [42]}),
            json!({"answers": ["risk"]}),
            json!({"answers": [{"type": "score", "score": 0}]}),
            json!({"answers": [{"name": 1, "type": "score", "score": 0}]}),
            json!({"answers": [row("other")]}),
            json!({"answers": [row("risk"), row("risk")]}),
            json!({"answers": [row("risk"), row("other")]}),
        ] {
            assert!(read(&[score("risk", 3)], &reply, Listed).is_err(), "{reply}");
        }
        let twice = json!({"answers": [row("a"), row("a")]});
        assert!(read(&[score("a", 3), score("b", 3)], &twice, Listed).is_err());
        let row = json!({"type": "score", "score": 0});
        for reply in [
            json!({"answers": {}}),
            json!({"answers": [{"name": "risk", "type": "score", "score": 0}]}),
            json!({"answers": {"risk": "low"}}),
            json!({"answers": {"risk": null}}),
            json!({"answers": {"risk": {"score": 0}}}),
            json!({"answers": {"other": row}}),
            json!({"answers": {"risk": row, "other": row}}),
            json!({"answers": {"risk": {"type": "score", "score": 0, "probabilities": [{"value": 0, "probability": 1}]}}}),
        ] {
            assert!(read(&[score("risk", 3)], &reply, ByName).is_err(), "{reply}");
        }
    }

    #[tokio::test]
    async fn only_questions_with_an_answer_go_out() {
        let went_out = std::cell::Cell::new(false);
        let judged = || async {
            went_out.set(true);
            Ok(vec![])
        };
        assert_eq!(ask("b", &[], judged()).await, Ok(vec![]));
        for (questions, why) in [
            (vec![predicate("")], "Invalid question"),
            (vec![predicate("a"), score("a", 5)], "Duplicate question name"),
            (vec![choice("a", &["x"])], "Provide at least two distinct options"),
            (
                vec![choice("a", &["x", "y", "x"])],
                "Provide at least two distinct options",
            ),
            (vec![score("a", 1)], "Provide 2 to 10 score levels"),
            (vec![score("a", 11)], "Provide 2 to 10 score levels"),
        ] {
            let error = ask("b", &questions, judged()).await.unwrap_err();
            assert_eq!(error, DecideError::Malformed(why.into()));
        }
        assert!(!went_out.get());
        for questions in [vec![score("a", 2), score("b", 10)], vec![choice("a", &["x", "y"])]] {
            assert!(ask("b", &questions, judged()).await.is_ok());
            assert!(went_out.take());
        }
    }

    #[tokio::test(start_paused = true)]
    async fn an_answer_says_who_gave_it_and_how_long_it_took() {
        let judged = async {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            Ok(vec![Judgment::Score(1.0)])
        };
        let answer = Answer {
            name: "risk".into(),
            judgment: Judgment::Score(1.0),
            latency_ms: 20.0,
            backend: "vendor:model".into(),
        };
        assert_eq!(ask("vendor:model", &[score("risk", 3)], judged).await, Ok(vec![answer]));
    }
}
