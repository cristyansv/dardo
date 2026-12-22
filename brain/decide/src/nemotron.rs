//! NVIDIA's Nemotron Decision on a vLLM or SGLang server of the user's own.
//!
//! It takes the same request as Jev, without a key, and reads text only: no
//! screenshot is sent, and a question about the screen is judged from the
//! words that come with it.

use freefall_http::Http;
use freefall_kernel::decider::{Answer, DecideError, Decider, Judgment, Observation, Question};
use futures_util::future::LocalBoxFuture;
use serde_json::Map;

use crate::answers::{Shape, ask, read};
use crate::jev::SystemOne;
use crate::service::Service;

pub const MODEL: &str = "nvidia/NVIDIA-Nemotron-3.5-Decision-8B-NVFP4";

pub struct Nemotron {
    name: String,
    model: String,
    service: Service,
}

impl Nemotron {
    pub fn new(http: &Http, model: &str, base_url: &str) -> Nemotron {
        Nemotron {
            name: format!("nemotron:{model}"),
            model: model.into(),
            service: Service::own(http, "Nemotron server", format!("{base_url}/systemone")),
        }
    }

    async fn judged(&self, questions: &[Question], about: Observation<'_>) -> Result<Vec<Judgment>, DecideError> {
        let unread = about.text.is_empty() && about.state.is_none_or(Map::is_empty);
        if unread && !about.images.is_empty() {
            let why = "Nemotron Decision reads text only and got only a screenshot";
            return Err(DecideError::Malformed(why.into()));
        }
        let request = SystemOne::new(&self.model, questions, about);
        let reply = self.service.ask(&[], &request).await?;
        read(questions, &reply, Shape::ByName).map_err(|why| self.service.unusable(why))
    }
}

impl Decider for Nemotron {
    fn name(&self) -> &str {
        &self.name
    }

    fn text_only(&self) -> bool {
        true
    }

    fn decide<'a>(
        &'a self,
        questions: &'a [Question],
        about: Observation<'a>,
    ) -> LocalBoxFuture<'a, Result<Vec<Answer>, DecideError>> {
        Box::pin(ask(&self.name, questions, self.judged(questions, about)))
    }
}

#[cfg(test)]
mod tests {
    use freefall_http::testing::{Answer as Reply, StubServer};
    use serde_json::json;

    use super::*;
    use crate::testing::{choice, chosen, frame, judgments, predicate, score};

    #[tokio::test]
    async fn sends_the_words_and_neither_a_key_nor_a_screenshot() {
        // As vLLM answers: a noul with its yes and no, a score with its legend.
        let reply = json!({"answers": {
            "done": {"type": "noul", "noul": 0.9, "probabilities": {"yes": 0.9, "no": 0.1}},
            "target": {"type": "choice", "choice": "b", "probabilities": {"a": 0.2, "b": 0.8}},
            "risk": {"type": "score", "score": 0.4, "legend": {"0": "x"}, "confidence": 0.7},
        }});
        let server = StubServer::start([Reply::ok(reply.to_string())]);
        let nemotron = Nemotron::new(&Http::new(), MODEL, &server.url("/v1"));
        let questions = [predicate("done"), choice("target", &["a", "b"]), score("risk", 3)];
        let about = Observation {
            text: "hi",
            images: &[frame()],
            state: None,
        };
        assert_eq!(
            judgments(&nemotron, &questions, about).await,
            Ok(vec![
                Judgment::Probability(0.9),
                chosen("b", &[("a", 0.2), ("b", 0.8)], None),
                Judgment::Score(0.4),
            ])
        );
        assert_eq!(nemotron.name(), "nemotron:nvidia/NVIDIA-Nemotron-3.5-Decision-8B-NVFP4");
        assert!(nemotron.text_only());
        let sent = server.requests().pop().unwrap();
        assert_eq!(sent.path, "/v1/systemone");
        assert!(sent.header("authorization").is_none() && sent.header("x-api-key").is_none());
        let levels = [0, 1, 2].map(|n| format!("Level {n} on a scale from 0 to 2"));
        assert_eq!(
            sent.json(),
            json!({
                "model": MODEL,
                "state": {"text": "hi", "context": {}},
                "questions": {
                    "done": {"type": "noul", "instructions": "Which one?"},
                    "target": {"type": "choice", "instructions": "Which one?", "criteria": {"a": "a", "b": "b"}},
                    "risk": {"type": "score", "instructions": "Which one?", "criteria": levels},
                },
            })
        );
    }

    #[tokio::test]
    async fn a_screenshot_alone_is_nothing_to_judge() {
        let server = StubServer::start([Reply::ok("{}"), Reply::ok("{}")]);
        let nemotron = Nemotron::new(&Http::new(), MODEL, &server.url("/v1"));
        let ask = async |state: serde_json::Value| {
            let about = Observation {
                text: "",
                images: &[frame()],
                state: state.as_object(),
            };
            judgments(&nemotron, &[predicate("done")], about)
                .await
                .unwrap_err()
                .to_string()
        };
        for state in [json!(null), json!({})] {
            assert_eq!(
                ask(state).await,
                "Nemotron Decision reads text only and got only a screenshot"
            );
        }
        assert!(server.requests().is_empty());
        ask(json!({"app": "Mail"})).await;
        assert_eq!(server.requests().len(), 1);
    }
}
