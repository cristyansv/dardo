//! OpenAI's Decisions API: all questions about one observation in one request.

use freefall_http::Http;
use freefall_http::image::DataUrl;
use freefall_kernel::decider::{Answer, DecideError, Decider, Judgment, Kind, Observation, Question};
use futures_util::future::LocalBoxFuture;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::answers::{Shape, ask, read};
use crate::questions::level_names;
use crate::service::{Key, Service, bearer};

/// The only model that answers there.
pub const MODEL: &str = "gpt-6-luna";
const NAME: &str = "openai:gpt-6-luna";

pub struct OpenAi {
    service: Service,
}

impl OpenAi {
    pub fn new(http: &Http, key: Option<&str>, base_url: &str) -> OpenAi {
        let key = Key {
            header: "authorization",
            value: key.map(bearer),
            missing: "no OpenAI API key (set OPENAI_API_KEY)",
        };
        OpenAi {
            service: Service::hosted(http, "OpenAI Decisions", format!("{base_url}/decisions"), key),
        }
    }

    async fn judged(&self, questions: &[Question], about: Observation<'_>) -> Result<Vec<Judgment>, DecideError> {
        let text = (!about.text.is_empty()).then_some(Part::Text { text: about.text });
        let state = about.state.map(|data| Part::Json { data });
        let images = about.images.iter().map(|frame| Part::Image {
            image_url: DataUrl(frame),
        });
        let body = Body {
            model: MODEL,
            input: [Input {
                role: "user",
                content: text.into_iter().chain(state).chain(images).collect(),
            }],
            questions: questions.iter().map(Asked::from).collect(),
        };
        let reply = self.service.ask(&[], &body).await?;
        read(questions, &reply, Shape::Listed).map_err(|why| self.service.unusable(why))
    }
}

impl Decider for OpenAi {
    fn name(&self) -> &str {
        NAME
    }

    fn decide<'a>(
        &'a self,
        questions: &'a [Question],
        about: Observation<'a>,
    ) -> LocalBoxFuture<'a, Result<Vec<Answer>, DecideError>> {
        Box::pin(ask(NAME, questions, self.judged(questions, about)))
    }
}

#[derive(Serialize)]
struct Body<'a> {
    model: &'static str,
    input: [Input<'a>; 1],
    questions: Vec<Asked<'a>>,
}

#[derive(Serialize)]
struct Input<'a> {
    role: &'static str,
    content: Vec<Part<'a>>,
}

#[derive(Serialize)]
#[serde(tag = "type")]
enum Part<'a> {
    #[serde(rename = "input_text")]
    Text { text: &'a str },
    #[serde(rename = "input_json")]
    Json { data: &'a Map<String, Value> },
    #[serde(rename = "input_image")]
    Image { image_url: DataUrl<'a> },
}

#[derive(Serialize)]
struct Asked<'a> {
    name: &'a str,
    instructions: &'a str,
    #[serde(flatten)]
    kind: AskedKind<'a>,
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum AskedKind<'a> {
    Predicate,
    Choice { choices: Vec<Choice<'a>> },
    Score { levels: Vec<Level> },
}

#[derive(Serialize)]
struct Choice<'a> {
    value: &'a str,
}

#[derive(Serialize)]
struct Level {
    label: String,
    description: String,
}

impl<'a> From<&'a Question> for Asked<'a> {
    fn from(question: &'a Question) -> Asked<'a> {
        let kind = match &question.kind {
            Kind::Predicate => AskedKind::Predicate,
            Kind::Choice(options) => AskedKind::Choice {
                choices: options.iter().map(|value| Choice { value }).collect(),
            },
            Kind::Score { levels } => {
                let levels = level_names(*levels).enumerate().map(|(i, description)| Level {
                    label: i.to_string(),
                    description,
                });
                AskedKind::Score {
                    levels: levels.collect(),
                }
            }
        };
        Asked {
            name: &question.name,
            instructions: &question.instructions,
            kind,
        }
    }
}

#[cfg(test)]
mod tests {
    use freefall_http::testing::{Answer as Reply, StubServer};
    use serde_json::json;

    use super::*;
    use crate::testing::{choice, chosen, frame, judgments, predicate, score};

    fn decider(server: &StubServer, key: Option<&str>) -> OpenAi {
        OpenAi::new(&Http::new(), key, &server.url("/v1"))
    }

    #[tokio::test]
    async fn asks_everything_in_one_request() {
        let reply = json!({"answers": [
            {"name": "risk", "type": "score", "score": 1.25},
            {"name": "target", "type": "choice", "choice": "a", "probabilities": [
                {"value": "a", "probability": 0.8}, {"value": "b", "probability": 0.2}]},
            {"name": "done", "type": "predicate", "probability": 0.3},
        ]});
        let server = StubServer::start([Reply::ok(reply.to_string())]);
        let questions = [predicate("done"), choice("target", &["a", "b"]), score("risk", 3)];
        let state = json!({"a": 1});
        let about = Observation {
            text: "test",
            images: &[frame()],
            state: state.as_object(),
        };
        assert_eq!(
            judgments(&decider(&server, Some("k")), &questions, about).await,
            Ok(vec![
                Judgment::Probability(0.3),
                chosen("a", &[("a", 0.8), ("b", 0.2)], None),
                Judgment::Score(1.25),
            ])
        );
        let sent = server.requests();
        assert_eq!((sent.len(), sent[0].path.as_str()), (1, "/v1/decisions"));
        assert_eq!(sent[0].header("authorization"), Some("Bearer k"));
        let level =
            |n: u32| json!({"label": n.to_string(), "description": format!("Level {n} on a scale from 0 to 2")});
        assert_eq!(
            sent[0].json(),
            json!({
                "model": "gpt-6-luna",
                "input": [{"role": "user", "content": [
                    {"type": "input_text", "text": "test"},
                    {"type": "input_json", "data": {"a": 1}},
                    {"type": "input_image", "image_url": "data:image/jpeg;base64,/9hqcGVn"},
                ]}],
                "questions": [
                    {"name": "done", "type": "predicate", "instructions": "Which one?"},
                    {"name": "target", "type": "choice", "instructions": "Which one?",
                     "choices": [{"value": "a"}, {"value": "b"}]},
                    {"name": "risk", "type": "score", "instructions": "Which one?",
                     "levels": [level(0), level(1), level(2)]},
                ],
            })
        );
    }

    #[tokio::test]
    async fn a_refusal_or_a_wrong_answer_fails_closed() {
        for row in [
            json!({"name": "done", "type": "refusal"}),
            json!({"name": "done", "probability": 2}),
            json!({"name": "done", "probability": false}),
            json!({"name": "wrong", "probability": 0.5}),
        ] {
            let server = StubServer::start([Reply::ok(json!({"answers": [row]}).to_string())]);
            let decider = decider(&server, Some("k"));
            let error = judgments(&decider, &[predicate("done")], Observation::default())
                .await
                .unwrap_err();
            assert!(matches!(&error, DecideError::Malformed(_)), "{row}: {error}");
            assert!(
                error
                    .to_string()
                    .starts_with("OpenAI Decisions sent no usable answers: "),
                "{error}"
            );
        }
    }

    /// The default decider: whoever has no OpenAI key gets the offline check.
    #[tokio::test]
    async fn without_a_key_it_is_not_there() {
        let server = StubServer::start([Reply::ok("{}")]);
        let error = judgments(&decider(&server, None), &[predicate("done")], Observation::default()).await;
        let expected = DecideError::Unreachable("no OpenAI API key (set OPENAI_API_KEY)".into());
        assert_eq!(error, Err(expected));
        assert!(server.requests().is_empty());
    }
}
