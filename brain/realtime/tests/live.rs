//! A conversation from end to end, with a WebSocket server on this computer in
//! the place of each service.

use std::cell::RefCell;
use std::rc::Rc;

use freefall_http::Http;
use freefall_kernel::{Config, Job, Platform, SessionClock};
use freefall_live::News;
use freefall_live::testing::World;
use freefall_realtime::{Parts, Realtime, make};
use futures_util::future::join;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::LocalSet;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::{WebSocketStream, accept_hdr_async};

const KEY: &str = "synthetic-key-123";

/// One connection, from the service's side.
struct Line {
    path: String,
    /// The header with the key in it.
    key: String,
    hello: Value,
    socket: WebSocketStream<TcpStream>,
}

impl Line {
    async fn accept(listener: &TcpListener) -> Line {
        let (stream, _) = listener.accept().await.unwrap();
        let (mut path, mut key) = (String::new(), String::new());
        let note = |request: &Request, response: Response| {
            path = request.uri().to_string();
            for (name, value) in request.headers() {
                if value.to_str().unwrap().contains(KEY) {
                    key += &format!("{name}: {}", value.to_str().unwrap());
                }
            }
            Ok(response)
        };
        let socket = accept_hdr_async(stream, note).await.unwrap();
        let mut line = Line {
            path,
            key,
            hello: Value::Null,
            socket,
        };
        line.hello = line.hear().await.expect("it begins");
        line
    }

    async fn say(&mut self, value: &Value) {
        self.socket.send(Message::text(value.to_string())).await.unwrap();
    }

    /// `None`: they hung up.
    async fn hear(&mut self) -> Option<Value> {
        while let Ok(message) = self.socket.next().await? {
            if let Message::Text(text) = message {
                return Some(serde_json::from_str(&text).unwrap());
            }
        }
        None
    }

    async fn refuse(mut self, reason: &str) {
        let (code, reason) = (CloseCode::Policy, reason.into());
        self.socket.close(Some(CloseFrame { code, reason })).await.unwrap();
    }
}

struct Stub {
    listener: TcpListener,
    config: Config,
    world: World,
}

impl Stub {
    async fn new() -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let mut config = Config::default();
        let keys = ["GEMINI_API_KEY", "OPENAI_API_KEY", "DASHSCOPE_API_KEY"];
        config.env = keys.map(|name| (name.to_owned(), KEY.to_owned())).into_iter().collect();
        for (vendor, path) in [("gemini", "v1beta"), ("openai", "v1"), ("dashscope", "api-ws/v1")] {
            config
                .base_urls
                .insert(vendor.into(), format!("http://{address}/{path}"));
        }
        Stub {
            listener,
            config,
            world: World::new(),
        }
    }

    async fn call(&self, spec: &str, owner: bool) -> Result<Realtime, String> {
        let parts = Parts {
            finder: self.world.finder(),
            clock: SessionClock::start(),
            platform: Platform::Macos,
            speak: true,
            owner,
        };
        make(spec, &self.config, &Http::new(), parts).await
    }

    /// Call it while it answers like this: with the reason why it refuses a
    /// model, or not at all when it takes it. The answer is the models too.
    async fn call_while(
        self,
        spec: &str,
        owner: bool,
        refuses: fn(&str) -> Option<&'static str>,
    ) -> (Result<Realtime, String>, Vec<String>) {
        let this = Rc::new(self);
        let models = Rc::new(RefCell::new(vec![]));
        let (service, asked) = (this.clone(), models.clone());
        let _answers = Job::spawn(async move {
            let mut lines = vec![];
            loop {
                let mut line = Line::accept(&service.listener).await;
                let model = line.hello["setup"]["model"].as_str().or(line.hello["model"].as_str());
                let model = model.unwrap().trim_start_matches("models/").to_owned();
                asked.borrow_mut().push(model.clone());
                match refuses(&model) {
                    Some(why) => line.refuse(why).await,
                    None => {
                        line.say(&json!({"setupComplete": {}})).await;
                        lines.push(line);
                    }
                }
            }
        });
        let live = this.call(spec, owner).await;
        (live, models.take())
    }
}

async fn run(test: impl Future<Output = ()>) {
    LocalSet::new().run_until(test).await;
}

#[tokio::test]
async fn each_service_speaks_and_gets_things_done() {
    let google = format!("x-goog-api-key: {KEY}");
    let bearer = format!("authorization: Bearer {KEY}");
    let text = r#"{"lines": ["press enter"]}"#;
    let args: Value = serde_json::from_str(text).unwrap();
    let item = json!({
        "type": "function_call", "status": "completed", "call_id": "c1", "name": "act", "arguments": text,
    });
    for (spec, provider, path, key, says) in [
        (
            "gemini-live",
            "gemini-live:gemini-live-1",
            "/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent",
            &google,
            [
                json!({"setupComplete": {}}),
                json!({"serverContent": {"modelTurn": {"parts": [{"inlineData": {"data": "YWI="}}]}}}),
                json!({"toolCall": {"functionCalls": [{"id": "c1", "name": "act", "args": args}]}}),
            ],
        ),
        (
            "gemini-duplex",
            "gemini-duplex:gemini-live-duplex-1",
            "/v1beta/interactions/live",
            &google,
            [
                json!({"event_type": "interaction.created", "interaction_id": "int_1"}),
                json!({"event_type": "output.audio.append", "data": "YWI="}),
                json!({"event_type": "function_call", "call_id": "c1", "name": "act", "arguments": args}),
            ],
        ),
        (
            "openai",
            "openai-realtime:gpt-realtime-2.1",
            "/v1/realtime?model=gpt-realtime-2.1",
            &bearer,
            [
                json!({"type": "session.created"}),
                json!({"type": "response.output_audio.delta", "delta": "YWI="}),
                json!({"type": "response.output_item.done", "item": item}),
            ],
        ),
        (
            "Qwen-Omni: qwen4-omni ",
            "qwen:qwen4-omni",
            "/api-ws/v1/realtime?model=qwen4-omni",
            &bearer,
            [
                json!({"type": "session.created"}),
                json!({"type": "response.audio.delta", "delta": "YWI="}),
                json!({
                    "type": "response.function_call_arguments.done",
                    "call_id": "c1", "name": "act", "arguments": text,
                }),
            ],
        ),
    ] {
        run(async {
            let stub = Stub::new().await;
            let service = async {
                let mut line = Line::accept(&stub.listener).await;
                for message in &says {
                    line.say(message).await;
                }
                loop {
                    let result = line.hear().await.expect("they are there").to_string();
                    if result.contains("c1") {
                        assert!(result.contains("press enter (ok)"), "{result}");
                        return line;
                    }
                }
            };
            let (live, mut line) = join(stub.call(spec, true), service).await;
            let live = live.unwrap();
            assert_eq!((live.provider(), live.fell_back()), (provider, None));
            assert!(live.fps() > 0.0);
            assert_eq!((&*line.path, &line.key), (path, key));
            // The key is in that header only, and the model knows its job.
            let hello = line.hello.to_string();
            assert!(!hello.contains(KEY) && hello.contains("You are Freefall"), "{hello}");
            assert!(
                ["act", "find", "say", "draw", "task"]
                    .iter()
                    .all(|tool| hello.contains(&format!("\"name\":\"{tool}\"")))
            );
            assert_eq!(stub.world.desk.news.take(), [News::Voice(b"ab".into())], "{spec}");
            drop(live);
            let mut last = Value::Null;
            while let Some(message) = line.hear().await {
                last = message;
            }
            let says_goodbye = last == json!({"event_type": "interaction.complete"});
            assert_eq!(says_goodbye, spec == "gemini-duplex", "{last}");
        })
        .await;
    }
}

#[tokio::test]
async fn another_model_of_the_same_company_steps_in() {
    run(async {
        let (live, models) = Stub::new()
            .await
            .call_while("gemini-duplex:gemini-live-duplex-1", true, |model| match model {
                "gemini-live-duplex-1" => Some("not served"),
                "gemini-live-1" => Some("quota"),
                _ => None,
            })
            .await;
        let live = live.unwrap();
        assert_eq!(models, ["gemini-live-duplex-1", "gemini-live-1", "gemini-4-live"]);
        assert_eq!(live.provider(), "gemini-live:gemini-4-live");
        assert_eq!(
            live.fell_back(),
            Some("127.0.0.1 closed the connection (1008: not served)")
        );
    })
    .await;
}

#[tokio::test]
async fn the_reason_is_about_the_one_that_was_asked_for() {
    run(async {
        for (spec, tried) in [
            ("gemini-live:gemini-live-1", &["gemini-live-1", "gemini-4-live"][..]),
            ("gemini-live:models/gemini-4-live", &["gemini-4-live"]),
        ] {
            let stub = Stub::new().await;
            let (live, models) = stub
                .call_while(spec, true, |model| {
                    Some(if model == "gemini-live-1" {
                        "quota"
                    } else {
                        "not served"
                    })
                })
                .await;
            assert_eq!(models, tried);
            let why = if tried.len() > 1 { "quota" } else { "not served" };
            let why = format!("127.0.0.1 closed the connection (1008: {why})");
            assert_eq!(live.err(), Some(why));
        }
    })
    .await;
}

#[tokio::test]
async fn another_client_gets_only_what_the_settings_allow() {
    run(async {
        let refuses = |model: &str| (model != "gemini-4-live").then_some("quota");
        let stub = Stub::new().await;
        let (live, models) = stub.call_while("gemini-live:gemini-live-1", false, refuses).await;
        assert!(live.is_err());
        assert_eq!(models, ["gemini-live-1"]);
        let mut stub = Stub::new().await;
        stub.config.allowed_providers = vec!["gemini-live:gemini-4-live".into()];
        let (live, models) = stub.call_while("gemini-live:gemini-live-1", false, refuses).await;
        assert_eq!(live.unwrap().provider(), "gemini-live:gemini-4-live");
        assert_eq!(models, ["gemini-live-1", "gemini-4-live"]);
    })
    .await;
}

#[tokio::test]
async fn its_owner_hears_that_the_service_ended_it() {
    run(async {
        let stub = Stub::new().await;
        let service = async {
            let mut line = Line::accept(&stub.listener).await;
            line.say(&json!({"setupComplete": {}})).await;
            line
        };
        let (live, line) = join(stub.call("gemini-live:x", true), service).await;
        let live = live.unwrap();
        line.refuse("the quota is used up").await;
        let why = "127.0.0.1 closed the connection (1008: the quota is used up)";
        assert_eq!(live.ended().await, why);
    })
    .await;
}
