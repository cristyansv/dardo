//! TypeSafe's Jev, asked directly (System One) or through OpenRouter, whose
//! key then covers the planner and the decider.

use std::iter;

use freefall_http::Http;
use freefall_http::image::{Base64, DataUrl};
use freefall_kernel::decider::{Answer, DecideError, Decider, Judgment, Observation, Question};
use futures_util::future::LocalBoxFuture;
use serde::Serialize;
use serde_json::{Value, json};

use crate::answers::{Shape, ask, read};
use crate::questions::{InOrder, Item, by_name};
use crate::service::{Key, Service, bearer};

/// What a spec without a model asks, and where.
pub const MODEL: &str = "jev-latest";
pub const URL: &str = "https://api.typesafe.ai/v1";

pub struct Jev {
    name: String,
    model: String,
    route: Route,
    service: Service,
}

enum Route {
    Direct,
    OpenRouter,
}

impl Jev {
    pub fn direct(http: &Http, model: &str, key: Option<&str>, base_url: &str) -> Jev {
        let key = Key {
            header: "authorization",
            value: key.map(bearer),
            missing: "no TypeSafe API key (set TYPESAFE_API_KEY)",
        };
        Jev {
            name: format!("typesafe:{model}"),
            model: model.into(),
            route: Route::Direct,
            service: Service::hosted(http, "Jev", format!("{base_url}/systemone"), key),
        }
    }

    pub fn through_openrouter(http: &Http, model: &str, key: Option<&str>, base_url: &str) -> Jev {
        let key = Key {
            header: "authorization",
            value: key.map(bearer),
            missing: "no OpenRouter API key (set OPENROUTER_API_KEY)",
        };
        Jev {
            name: format!("openrouter:{model}"),
            model: model.into(),
            route: Route::OpenRouter,
            service: Service::hosted(http, "Jev on OpenRouter", format!("{base_url}/decisions"), key),
        }
    }

    async fn judged(&self, questions: &[Question], about: Observation<'_>) -> Result<Vec<Judgment>, DecideError> {
        let mut request = SystemOne::new(&self.model, questions, about);
        let mut headers = vec![];
        match self.route {
            Route::Direct if about.images.is_empty() => {}
            Route::Direct => {
                let mut assets = vec![];
                for frame in about.images {
                    let asset = json!({"type": "image", "format": "jpg", "data_base64": Base64(frame)});
                    assets.push((uuid()?, asset));
                }
                request.state["frames"] = assets.iter().map(|(id, _)| id.as_str()).collect();
                request.assets = Some(InOrder(assets));
                headers.push(("TypeSafe-Danger-Zone-Images", "true".into()));
            }
            // A list: the evidence as text, then the images.
            Route::OpenRouter => {
                let image = |frame| json!({"type": "image_url", "image_url": {"url": DataUrl(frame)}});
                let images = about.images.iter().map(|frame| image(frame));
                request.state = iter::once(json!(request.state.to_string())).chain(images).collect();
            }
        }
        let reply = self.service.ask(&headers, &request).await?;
        read(questions, &reply, Shape::ByName).map_err(|why| self.service.unusable(why))
    }
}

impl Decider for Jev {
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

/// A System One request about the words, without images.
#[derive(Serialize)]
pub struct SystemOne<'a> {
    model: &'a str,
    state: Value,
    questions: InOrder<&'a str, Item<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    assets: Option<InOrder<String, Value>>,
}

impl<'a> SystemOne<'a> {
    pub fn new(model: &'a str, questions: &'a [Question], about: Observation<'_>) -> SystemOne<'a> {
        SystemOne {
            model,
            state: json!({"text": about.text, "context": about.state.cloned().unwrap_or_default()}),
            questions: by_name(questions, |option| option),
            assets: None,
        }
    }
}

/// Never the same twice: a service may keep a picture by its id.
fn uuid() -> Result<String, DecideError> {
    let mut bytes = [0; 16];
    let random = getrandom::fill(&mut bytes);
    random.map_err(|_| DecideError::Unreachable("no random bytes for the id of a picture".into()))?;
    bytes[6] = bytes[6] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok([&hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]].join("-"))
}

#[cfg(test)]
mod tests {
    use freefall_http::testing::{Answer as Reply, Received, StubServer};

    use super::*;
    use crate::testing::{choice, frame, judgments, predicate, score};

    const YES: &str = r#"{"answers": {"done": {"type": "noul", "noul": 0.75}}}"#;

    async fn asked(make: fn(&Http, &str, Option<&str>, &str) -> Jev, about: Observation<'_>) -> Received {
        let server = StubServer::start([Reply::ok(YES)]);
        let jev = make(&Http::new(), "typesafe/jev-1.14", Some("k"), &server.url("/v1"));
        let judged = judgments(&jev, &[predicate("done")], about).await;
        assert_eq!(judged, Ok(vec![Judgment::Probability(0.75)]));
        let sent = server.requests().pop().unwrap();
        assert_eq!(sent.header("authorization"), Some("Bearer k"));
        assert_eq!(sent.json()["model"], "typesafe/jev-1.14");
        assert_eq!(
            sent.json()["questions"],
            json!({"done": {"type": "noul", "instructions": "Which one?"}})
        );
        sent
    }

    #[tokio::test]
    async fn images_travel_as_assets_in_the_order_of_the_frames() {
        let other = std::rc::Rc::new(freefall_kernel::Frame::new(*b"other", 1, 1, 0.0));
        let state = json!({"app": "Mail"});
        let about = Observation {
            text: "hi",
            images: &[frame(), other],
            state: state.as_object(),
        };
        let sent = asked(Jev::direct, about).await;
        assert_eq!(sent.path, "/v1/systemone");
        assert_eq!(sent.header("typesafe-danger-zone-images"), Some("true"));
        let body = sent.json();
        assert_eq!(
            (&body["state"]["text"], &body["state"]["context"]),
            (&json!("hi"), &state)
        );
        let ids: Vec<&str> = body["state"]["frames"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(body["assets"].as_object().unwrap().len(), 2);
        let assets: Vec<&Value> = ids.iter().map(|id| &body["assets"][id]).collect();
        let asset = |data| json!({"type": "image", "format": "jpg", "data_base64": data});
        assert_eq!(assets, [&asset("/9hqcGVn"), &asset("b3RoZXI=")]);
    }

    #[tokio::test]
    async fn text_alone_needs_no_leave_to_send_images() {
        let about = Observation {
            text: "hi",
            ..Observation::default()
        };
        let sent = asked(Jev::direct, about).await;
        assert_eq!(sent.header("typesafe-danger-zone-images"), None);
        assert_eq!(sent.json()["state"], json!({"text": "hi", "context": {}}));
        assert_eq!(sent.json().get("assets"), None);
    }

    #[tokio::test]
    async fn openrouter_takes_a_list() {
        let about = Observation {
            text: "hi",
            images: &[frame()],
            state: None,
        };
        let sent = asked(Jev::through_openrouter, about).await;
        assert_eq!(
            (sent.path.as_str(), sent.header("typesafe-danger-zone-images")),
            ("/v1/decisions", None)
        );
        let state = &sent.json()["state"];
        let evidence: Value = serde_json::from_str(state[0].as_str().unwrap()).unwrap();
        assert_eq!(evidence, json!({"text": "hi", "context": {}}));
        let url = json!({"url": "data:image/jpeg;base64,/9hqcGVn"});
        assert_eq!(
            state.as_array().unwrap()[1..],
            [json!({"type": "image_url", "image_url": url})]
        );
        assert_eq!(sent.json().get("assets"), None);
    }

    #[tokio::test]
    async fn reads_every_kind_and_nothing_else() {
        let questions = [predicate("done"), choice("target", &["a", "b"]), score("risk", 3)];
        let good = json!({
            "done": {"type": "noul", "noul": 0.9, "probabilities": {"yes": 0.9, "no": 0.1}},
            "target": {"type": "choice", "choice": "b", "probabilities": {"a": 0.2, "b": 0.8}},
            "risk": {"type": "score", "score": 0.4, "legend": {"0": "x"}, "confidence": 0.7},
        });
        let mut bad = good.clone();
        bad["risk"]["score"] = json!(3);
        let server = StubServer::start([good, bad].map(|all| Reply::ok(json!({"answers": all}).to_string())));
        for (jev, name) in [
            (
                Jev::direct(&Http::new(), MODEL, Some("k"), &server.url("")),
                "typesafe:jev-latest",
            ),
            (
                Jev::through_openrouter(&Http::new(), "x/jev", Some("k"), &server.url("")),
                "openrouter:x/jev",
            ),
        ] {
            assert_eq!(jev.name(), name);
            let judged = judgments(&jev, &questions, Observation::default()).await;
            assert_eq!(
                judged.is_ok(),
                name.starts_with("typesafe"),
                "the second reply is out of range"
            );
        }
    }

    #[tokio::test]
    async fn says_which_key_is_missing() {
        let http = Http::new();
        for (jev, key) in [
            (
                Jev::direct(&http, MODEL, None, URL),
                "no TypeSafe API key (set TYPESAFE_API_KEY)",
            ),
            (
                Jev::through_openrouter(&http, "x", None, URL),
                "no OpenRouter API key (set OPENROUTER_API_KEY)",
            ),
        ] {
            let error = judgments(&jev, &[predicate("done")], Observation::default()).await;
            assert_eq!(error, Err(DecideError::Unreachable(key.into())));
        }
    }

    #[test]
    fn an_id_is_a_new_uuid_each_time() {
        let ids = [uuid().unwrap(), uuid().unwrap()];
        assert_ne!(ids[0], ids[1]);
        for id in ids {
            let parts: Vec<&str> = id.split('-').collect();
            assert_eq!(parts.iter().map(|p| p.len()).collect::<Vec<_>>(), [8, 4, 4, 4, 12]);
            assert!(
                parts[2].starts_with('4') && parts[3].starts_with(['8', '9', 'a', 'b']),
                "{id}"
            );
        }
    }
}
