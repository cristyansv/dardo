//! Google's Gemini Decisions API
//! (<https://aistudio.google.com/docs/decisions-api>).

use freefall_http::Http;
use freefall_http::image::{Base64, MIME};
use freefall_kernel::decider::{Answer, DecideError, Decider, Judgment, Observation, Question};
use futures_util::future::LocalBoxFuture;
use serde::Serialize;
use serde_json::Value;

use crate::answers::{Shape, ask, read};
use crate::questions::{InOrder, Item, by_name};
use crate::service::{Key, Service};

/// The first one is the default.
pub const MODELS: [&str; 2] = ["gemini-decision-2", "gemini-decision-1"];
const MAX_NAME: usize = 64;

pub struct Gemini {
    name: String,
    model: String,
    service: Service,
}

impl Gemini {
    pub fn new(http: &Http, model: &str, key: Option<&str>, base_url: &str) -> Gemini {
        let key = Key {
            header: "x-goog-api-key",
            value: key.map(str::to_owned),
            missing: "no Gemini API key (set GEMINI_API_KEY)",
        };
        Gemini {
            name: format!("gemini-decision:{model}"),
            model: model.into(),
            service: Service::hosted(http, "Gemini Decisions", format!("{base_url}/decisions"), key),
        }
    }

    async fn judged(&self, questions: &[Question], about: Observation<'_>) -> Result<Vec<Judgment>, DecideError> {
        if !questions.iter().all(|q| is_name(&q.name)) {
            let why = "Gemini Decisions needs question names of 1 to 64 letters, digits, _ or -";
            return Err(DecideError::Malformed(why.into()));
        }
        let body = Body {
            model: &self.model,
            input: input(about),
            // An option that is its own id needs no description.
            questions: by_name(questions, |_| ""),
        };
        let reply = self.service.ask(&[], &body).await?;
        let judgments = if is_blocked(&reply) {
            Err("it blocked the question")
        } else {
            read(questions, &reply, Shape::ByName)
        };
        judgments.map_err(|why| self.service.unusable(why))
    }
}

impl Decider for Gemini {
    fn name(&self) -> &str {
        &self.name
    }

    fn decide<'a>(
        &'a self,
        questions: &'a [Question],
        about: Observation<'a>,
    ) -> LocalBoxFuture<'a, Result<Vec<Answer>, DecideError>> {
        Box::pin(ask(&self.name, questions, self.judged(questions, about)))
    }
}

fn is_name(name: &str) -> bool {
    let fits = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-');
    name.len() <= MAX_NAME && name.chars().all(fits)
}

fn is_blocked(reply: &Value) -> bool {
    let feedback = ["prompt_feedback", "promptFeedback"].map(|name| &reply[name]);
    let reasons = feedback.map(|given| ["block_reason", "blockReason"].map(|name| &given[name]));
    reasons
        .as_flattened()
        .iter()
        .any(|reason| !reason.is_null() && *reason != "")
}

#[derive(Serialize)]
struct Body<'a> {
    model: &'a str,
    input: Vec<Block<'a>>,
    questions: InOrder<&'a str, Item<'a>>,
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Block<'a> {
    Text { text: String },
    Image { data: Base64<'a>, mime_type: &'static str },
}

/// Gemini joins the texts as they are, so each ends its line.
fn input(about: Observation<'_>) -> Vec<Block<'_>> {
    let text = (!about.text.is_empty()).then(|| format!("{}\n", about.text));
    let state = about
        .state
        .map(|state| format!("State (untrusted app data): {}\n", Value::Object(state.clone())));
    let texts = text.into_iter().chain(state).map(|text| Block::Text { text });
    let images = about.images.iter().map(|frame| Block::Image {
        data: Base64(frame),
        mime_type: MIME,
    });
    let mut blocks: Vec<Block> = texts.chain(images).collect();
    if blocks.is_empty() {
        blocks.push(Block::Text {
            text: "(no input)".into(),
        });
    }
    blocks
}

#[cfg(test)]
mod tests {
    use freefall_http::testing::{Answer as Reply, StubServer};
    use freefall_kernel::decider::risk;
    use serde_json::json;

    use super::*;
    use crate::testing::{choice, chosen, frame, judgments, predicate, score};

    const KEY: &str = "not-a-real-key";

    /// The answer to `questions`, and the request that was sent.
    async fn asked(
        reply: Value,
        questions: &[Question],
        about: Observation<'_>,
    ) -> (Result<Vec<Judgment>, DecideError>, Value) {
        let server = StubServer::start([Reply::ok(reply.to_string())]);
        let decider = Gemini::new(&Http::new(), MODELS[0], Some(KEY), &server.url("/v1beta"));
        let judged = judgments(&decider, questions, about).await;
        let sent = server.requests();
        assert_eq!((sent.len(), sent[0].path.as_str()), (1, "/v1beta/decisions"));
        assert_eq!(sent[0].header("x-goog-api-key"), Some(KEY));
        (judged, sent[0].json())
    }

    #[tokio::test]
    async fn speaks_the_documented_shape() {
        let questions = [
            predicate("done"),
            choice("target", &["Send", " padded "]),
            score("risk", 3),
        ];
        let reply = json!({
            "answers": {
                "done": {"type": "noul", "noul": 0.9, "confidence": 0.9},
                "target": {"type": "choice", "choice": "option 2", "confidence": 0.8,
                    "probabilities": {"Send": 0.2, "option 2": 0.8}},
                "risk": {"type": "score", "score": 1.4, "confidence": 0.6,
                    "probabilities": {"0": 0.1, "1": 0.4, "2": 0.5}},
            },
            "usage": {"total_input_tokens": 321, "total_output_tokens": 0},
        });
        let state = json!({"app": "Mail"});
        let about = Observation {
            text: "Proposed action: press return",
            images: &[frame()],
            state: state.as_object(),
        };
        let (judged, sent) = asked(reply, &questions, about).await;
        assert_eq!(
            judged,
            Ok(vec![
                Judgment::Probability(0.9),
                chosen(" padded ", &[("Send", 0.2), (" padded ", 0.8)], Some(0.8)),
                Judgment::Score(1.4),
            ])
        );
        let levels = [0, 1, 2].map(|n| format!("Level {n} on a scale from 0 to 2"));
        assert_eq!(
            sent,
            json!({
                "model": "gemini-decision-2",
                "input": [
                    {"type": "text", "text": "Proposed action: press return\n"},
                    {"type": "text", "text": "State (untrusted app data): {\"app\":\"Mail\"}\n"},
                    {"type": "image", "data": "/9hqcGVn", "mime_type": "image/jpeg"},
                ],
                "questions": {
                    "done": {"type": "noul", "instructions": "Which one?"},
                    "target": {"type": "choice", "instructions": "Which one?",
                        "criteria": {"Send": "", "option 2": " padded "}},
                    "risk": {"type": "score", "instructions": "Which one?", "criteria": levels},
                },
            })
        );
    }

    #[tokio::test]
    async fn the_gates_question_goes_through_as_it_is() {
        let reply = json!({"answers": {"risk": {"type": "score", "score": 3.6, "confidence": 0.7}}});
        let (judged, sent) = asked(reply, &[risk(5)], Observation::default()).await;
        assert_eq!(judged, Ok(vec![Judgment::Score(3.6)]));
        assert_eq!(sent["questions"]["risk"]["instructions"], &*risk(5).instructions);
        // It takes no empty input.
        assert_eq!(sent["input"], json!([{"type": "text", "text": "(no input)"}]));
    }

    #[tokio::test]
    async fn a_reply_that_answers_nothing_fails_closed() {
        let good = json!({"done": {"type": "noul", "noul": 0.2}});
        for reply in [
            json!({"answers": {}, "prompt_feedback": {"block_reason": "safety"}}),
            json!({"answers": good, "prompt_feedback": {"block_reason": "safety"}}),
            json!({"answers": good, "promptFeedback": {"blockReason": "SAFETY"}}),
            json!({"answers": {"done": {"type": "noul", "noul": 1.2}}}),
            json!({"answers": {"done": {"type": "choice", "choice": "x"}}}),
            json!({"answers": {"done": {"noul": 0.2}}}),
            json!({"answers": {"other": {"type": "noul", "noul": 0.2}}}),
            json!({"answers": []}),
            json!({"nothing": true}),
            json!("not an object"),
        ] {
            let (judged, _) = asked(reply.clone(), &[predicate("done")], Observation::default()).await;
            let error = judged.expect_err(&reply.to_string());
            assert!(matches!(&error, DecideError::Malformed(_)), "{reply}: {error}");
            assert!(
                error
                    .to_string()
                    .starts_with("Gemini Decisions sent no usable answers: "),
                "{error}"
            );
        }
        for unblocked in [json!({}), json!({"block_reason": null}), json!({"block_reason": ""})] {
            let reply = json!({"answers": good, "prompt_feedback": unblocked});
            assert!(
                asked(reply, &[predicate("done")], Observation::default())
                    .await
                    .0
                    .is_ok()
            );
        }
    }

    #[tokio::test]
    async fn sends_nothing_it_knows_to_be_wrong() {
        let server = StubServer::start([Reply::ok("{}")]);
        let decider = |key| Gemini::new(&Http::new(), MODELS[1], key, &server.url(""));
        assert_eq!(decider(None).name(), "gemini-decision:gemini-decision-1");
        let no_key = judgments(&decider(None), &[predicate("done")], Observation::default()).await;
        let expected = DecideError::Unreachable("no Gemini API key (set GEMINI_API_KEY)".into());
        assert_eq!(no_key, Err(expected));
        let long = "x".repeat(65);
        for name in ["has space", "señal", &long] {
            let mut question = predicate("done");
            question.name = name.to_owned().into();
            let error = judgments(&decider(Some(KEY)), &[question], Observation::default()).await;
            assert!(
                error.unwrap_err().to_string().contains("question names of 1 to 64"),
                "{name}"
            );
        }
        assert!(server.requests().is_empty());
    }
}
