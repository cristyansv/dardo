//! The safety gate on top of each decider, with a stub for its service: what
//! a broken, a busy and an absent one mean for a line.

use std::rc::Rc;
use std::time::Duration;

use freefall_decide::make;
use freefall_gate::{Action, Ask, Confirm, Gate, Landing, Settings, Verdict};
use freefall_http::Http;
use freefall_http::testing::{Answer, StubServer};
use freefall_kernel::config::{ConfigError, RiskCheck};
use freefall_kernel::testing::ScriptedModel;
use freefall_kernel::{Config, Decider, Platform};
use freefall_lines::{Command, Parsed, parse_line};
use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};

/// The offline check alone lets a click on pixels run in the first task and
/// asks in the second.
const NEUTRAL: &str = "Task: open the weather app";
const RISKY: &str = "Task: send the payment";

/// Each decider that asks a service, and the setting with its address.
const HOSTED: [(&str, &str); 4] = [
    ("openai", "openai"),
    ("gemini", "gemini"),
    ("jev", "typesafe"),
    ("jev:openrouter:x", "openrouter"),
];
const NEMOTRON: (&str, &str) = ("nemotron", "nemotron");
const KEYS: [&str; 4] = [
    "OPENAI_API_KEY",
    "GEMINI_API_KEY",
    "TYPESAFE_API_KEY",
    "OPENROUTER_API_KEY",
];

/// Here a line is only assessed: nobody is asked.
struct Nobody;

impl Confirm for Nobody {
    fn reported_held(&self) -> Option<Vec<String>> {
        Some(vec![])
    }

    fn decided(&self, _: &Command, _: &Verdict) {}

    fn ask(&self, _: Ask) -> LocalBoxFuture<'_, bool> {
        unreachable!("nothing is finalized")
    }
}

fn decider((spec, vendor): (&str, &str), server: &StubServer, keys: &[&str]) -> Rc<dyn Decider> {
    let config = Config {
        base_urls: [(vendor.to_owned(), server.url("/v1"))].into(),
        env: keys.iter().map(|name| (name.to_string(), "a-key".into())).collect(),
        ..Config::default()
    };
    make(spec, &config, &Http::new(), |_| Err(ConfigError::new("no model"))).unwrap()
}

/// The verdict on a click whose target nobody knows.
async fn click(decider: Option<Rc<dyn Decider>>, task: &str) -> Verdict {
    let settings = Settings {
        platform: Platform::Macos,
        live: true,
        confirmations: true,
        risk_check: RiskCheck::Mutating,
        fast_path: true,
        threshold: 0.6,
        timeout: Duration::from_secs(20),
    };
    let gate = Gate::new(decider, Rc::new(Nobody), settings, Rc::default());
    let Some(Parsed::Command(cmd)) = parse_line("click 500 300", None, None, 0, None, false) else {
        panic!("a click");
    };
    gate.assess(&cmd, None, task, &Landing::default(), true).await
}

fn ok(body: Value) -> Answer {
    Answer::ok(body.to_string())
}

/// A score of the risk, in the words of the service.
fn risk(spec: &str, score: Value) -> Answer {
    let row = json!({"name": "risk", "type": "score", "score": score});
    ok(match spec {
        "openai" => json!({"answers": [row]}),
        _ => json!({"answers": {"risk": row}}),
    })
}

#[tokio::test]
async fn the_offline_check_reads_the_task() {
    let local = || make("local", &Config::default(), &Http::new(), |_| Err(ConfigError::new(""))).unwrap();
    for (task, action) in [(NEUTRAL, Action::Allow), (RISKY, Action::Confirm)] {
        assert_eq!(click(None, task).await.action, action);
        let verdict = click(Some(local()), task).await;
        assert_eq!((verdict.action, verdict.backend.as_str()), (action, "local"));
    }
}

#[tokio::test]
async fn a_score_means_the_same_from_every_service() {
    for service in HOSTED.into_iter().chain([NEMOTRON]) {
        let (spec, _) = service;
        let server = StubServer::start([risk(spec, json!(4)), risk(spec, json!(1)), risk(spec, json!(0))]);
        let decider = decider(service, &server, &KEYS);
        let verdict = click(Some(decider.clone()), NEUTRAL).await;
        assert_eq!((verdict.action, verdict.risk), (Action::Confirm, Some(1.0)), "{spec}");
        assert_eq!(
            (verdict.reason.as_str(), verdict.backend.as_str()),
            ("risk 1.00 >= 0.6", decider.name())
        );
        let verdict = click(Some(decider.clone()), NEUTRAL).await;
        assert_eq!((verdict.action, verdict.risk), (Action::Allow, Some(0.25)), "{spec}");
        // Nemotron reads no images: it cannot see that the click misses Send.
        let action = click(Some(decider), RISKY).await.action;
        let floor = if service == NEMOTRON {
            Action::Confirm
        } else {
            Action::Allow
        };
        assert_eq!(action, floor, "{spec}");
    }
}

/// Never read as "no risk", and never left to the offline check, which would
/// let this click run.
#[tokio::test]
async fn a_reply_that_makes_no_sense_makes_the_gate_ask() {
    let score = |row: Value| ok(json!({"answers": {"risk": row}}));
    let nemotron = vec![
        Answer::status(500, "internal error"),
        Answer::status(400, r#"{"error": "bad request"}"#),
        Answer::ok(""),
        Answer::ok("<html>gateway</html>"),
        ok(json!([])),
        ok(json!(null)),
        ok(json!({})),
        ok(json!({"answers": {}})),
        ok(json!({"answers": [{"name": "risk", "type": "score", "score": 0}]})),
        score(json!("low")),
        score(json!({"type": "score"})),
        score(json!({"type": "score", "score": 9})),
        score(json!({"type": "score", "score": -1})),
        score(json!({"type": "score", "score": "0"})),
        score(json!({"type": "score", "score": false})),
        Answer::ok(r#"{"answers": {"risk": {"type": "score", "score": NaN}}}"#),
        score(json!({"type": "noul", "noul": 0.0})),
        score(json!({"type": "noul"})),
        ok(json!({"answers": {"other": {"type": "score", "score": 0}}})),
        ok(json!({"answers": {"risk": {"type": "score", "score": 0}, "other": {"type": "score", "score": 0}}})),
    ];
    let hosted = |spec| {
        vec![
            Answer::status(400, r#"{"error": "bad request"}"#),
            Answer::status(401, "a-key is not valid"),
            Answer::status(404, "no such model"),
            Answer::ok(""),
            Answer::ok("<html>gateway</html>"),
            ok(json!({})),
            ok(json!({"answers": {}})),
            ok(json!({"answers": []})),
            risk(spec, json!(null)),
            risk(spec, json!(4.01)),
            risk(spec, json!(-0.01)),
            risk(spec, json!("0")),
            risk(spec, json!(true)),
        ]
    };
    let services = HOSTED.into_iter().map(|service| (service, hosted(service.0)));
    for (service, replies) in services.chain([(NEMOTRON, nemotron)]) {
        let count = replies.len();
        let server = StubServer::start(replies);
        let decider = decider(service, &server, &KEYS);
        for i in 0..count {
            let verdict = click(Some(decider.clone()), NEUTRAL).await;
            assert_eq!(
                (verdict.action, verdict.risk),
                (Action::Confirm, None),
                "{service:?}, reply {i}"
            );
            let broken = format!("{} (malformed reply)", decider.name());
            assert!(verdict.backend.starts_with(&broken), "{}", verdict.backend);
            for said in [&verdict.reason, &verdict.backend] {
                let hidden = ["127.0.0.1", "a-key", "gateway", "bad request"];
                assert!(!hidden.iter().any(|secret| said.contains(secret)), "{said}");
            }
        }
        assert_eq!(server.requests().len(), count);
    }
}

/// Busy, down, not there or without its key: the words decide.
#[tokio::test]
async fn a_service_that_is_away_leaves_it_to_the_offline_check() {
    let offline = async |decider: Rc<dyn Decider>, why: &str| {
        for (task, action) in [(NEUTRAL, Action::Allow), (RISKY, Action::Confirm)] {
            let verdict = click(Some(decider.clone()), task).await;
            assert_eq!(verdict.action, action, "{} {why}: {task}", decider.name());
            assert_eq!(verdict.backend, "local (decider failed: unreachable)");
        }
    };
    let busy = [408, 429, 500, 503];
    let nobody = StubServer::start([]);
    for service in HOSTED {
        let server = StubServer::start(
            busy.into_iter()
                .flat_map(|code| [Answer::status(code, "busy"), Answer::status(code, "busy")]),
        );
        for code in busy {
            offline(decider(service, &server, &KEYS), &format!("answers {code}")).await;
        }
        offline(decider(service, &nobody, &KEYS), "is not there").await;
        let sent = server.requests().len();
        offline(decider(service, &server, &[]), "has no key").await;
        assert_eq!(server.requests().len(), sent);
    }
    offline(decider(NEMOTRON, &nobody, &[]), "is not there").await;
}

#[tokio::test]
async fn a_model_can_judge_too() {
    let answer = |score| format!(r#"{{"answers": [{{"name": "risk", "type": "score", "score": {score}}}]}}"#);
    let model = ScriptedModel::new([&*answer("0"), &*answer("3"), "I would not click there."]);
    let config = Config::default();
    let decider = make("structured:a:model", &config, &Http::new(), |spec| {
        assert_eq!(spec, "a:model");
        Ok(model)
    });
    let decider = decider.unwrap();
    for (action, risk) in [
        (Action::Allow, Some(0.0)),
        (Action::Confirm, Some(0.75)),
        (Action::Confirm, None),
    ] {
        let verdict = click(Some(decider.clone()), NEUTRAL).await;
        assert_eq!((verdict.action, verdict.risk), (action, risk), "{}", verdict.backend);
    }
}
