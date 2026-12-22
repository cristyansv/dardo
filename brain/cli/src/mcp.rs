//! `freefall mcp`: the session of the app as tools for other agents (Model
//! Context Protocol: JSON-RPC over stdio, one message per line).

use std::io::stdin;
use std::path::Path;
use std::rc::Rc;
use std::sync::LazyLock;
use std::thread;

use freefall_kernel::config::Env;
use freefall_server::{ask, ports};
use serde_json::{Value, json};
use tokio::sync::mpsc::unbounded_channel;
use tokio::task::spawn_local;

use crate::{Failure, runtime, tell};

/// The newest first. The tools are the same in all of them.
const PROTOCOLS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const NO_APP: &str = "Freefall is not running. Open the app, then try again.";

static TOOLS: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(include_str!("tools.json")).expect("the file is JSON"));

pub fn run(env: Env) -> Result<(), Failure> {
    let port = env.get("FREEFALL_PORT").map(str::parse).transpose();
    let port: Option<u16> = port.map_err(|_| Failure::Usage("FREEFALL_PORT is not a port".into()))?;
    let home: Rc<Path> = env.home().into();
    let (hand_over, mut lines) = unbounded_channel();
    // Reading standard input cannot be given up, so it is not the runtime's
    // thread.
    thread::spawn(move || {
        stdin()
            .lines()
            .map_while(Result::ok)
            .try_for_each(|line| hand_over.send(line))
    });
    runtime::run(async {
        while let Some(line) = lines.recv().await {
            let home = home.clone();
            // A stop must get through while a long request runs.
            spawn_local(async move {
                if let Some(reply) = reply(&line, async |request| brain(&home, port, request).await).await {
                    tell(reply);
                }
            });
        }
    })?;
    Ok(())
}

/// Ask the brain an app is connected to, wherever it listens.
async fn brain(home: &Path, port: Option<u16>, request: Value) -> Result<Value, String> {
    let ports = port.map_or_else(|| ports(home), |port| vec![port]);
    for port in ports {
        if let Some(value) = ask(home, port, request.clone()).await? {
            return Ok(value);
        }
    }
    Err(NO_APP.into())
}

/// `None`: the message wants no answer.
async fn reply(line: &str, brain: impl AsyncFn(Value) -> Result<Value, String>) -> Option<Value> {
    let failed = |id: Value, code: i32, why: &str| {
        Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": why}}))
    };
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return failed(Value::Null, -32700, "not JSON");
    };
    let (id, params) = (message.get("id")?.clone(), &message["params"]);
    let result = match message["method"].as_str() {
        Some("initialize") => {
            let wanted = params["protocolVersion"].as_str();
            let version = PROTOCOLS
                .into_iter()
                .find(|v| wanted == Some(*v))
                .unwrap_or(PROTOCOLS[0]);
            json!({
                "protocolVersion": version,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "freefall", "version": env!("CARGO_PKG_VERSION")},
            })
        }
        Some("ping") => json!({}),
        Some("tools/list") => json!({"tools": *TOOLS}),
        Some("tools/call") => {
            let name = params["name"].as_str().unwrap_or_default();
            if !TOOLS.as_array()?.iter().any(|tool| tool["name"] == name) {
                return failed(id, -32602, &format!("there is no tool {name:?}"));
            }
            let mut request = match &params["arguments"] {
                Value::Object(arguments) => arguments.clone(),
                _ => serde_json::Map::new(),
            };
            request.insert("op".into(), name.trim_start_matches("freefall_").into());
            told(brain(request.into()).await)
        }
        _ => return failed(id, -32601, "there is no such method"),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

/// What a tool did, as the other agent reads it.
fn told(done: Result<Value, String>) -> Value {
    let text = |text: String| json!({"type": "text", "text": text});
    match done {
        Ok(mut value) => {
            let picture = value.as_object_mut().and_then(|seen| seen.remove("jpeg"));
            let mut content = vec![text(value.to_string())];
            content.extend(picture.map(|jpeg| json!({"type": "image", "data": jpeg, "mimeType": "image/jpeg"})));
            json!({"content": content, "isError": false})
        }
        Err(why) => json!({"content": [text(why)], "isError": true}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn answered(message: Value) -> Option<Value> {
        let brain = async |request: Value| match request["op"].as_str() {
            Some("observe") => Ok(json!({"seq": 3, "jpeg": "/9j/"})),
            Some("act") => Err("busy, stop the active task first".into()),
            _ => Ok(request),
        };
        reply(&message.to_string(), brain).await
    }

    async fn called(name: &str, arguments: Value) -> Value {
        let params = json!({"name": name, "arguments": arguments});
        let message = json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": params});
        let reply = answered(message).await.unwrap();
        assert_eq!(reply["id"], 7);
        reply["result"].clone()
    }

    #[tokio::test]
    async fn an_agent_gets_to_know_the_tools() {
        let hello = |version: &str| json!({"id": 1, "method": "initialize", "params": {"protocolVersion": version}});
        let version = async |v: &str| answered(hello(v)).await.unwrap()["result"]["protocolVersion"].clone();
        assert_eq!(version("2024-11-05").await, "2024-11-05");
        assert_eq!(version("3000-01-01").await, PROTOCOLS[0]);
        assert_eq!(answered(json!({"method": "notifications/initialized"})).await, None);
        let listed = answered(json!({"id": 2, "method": "tools/list"})).await.unwrap();
        assert_eq!(listed["result"]["tools"].as_array().unwrap().len(), 8);
    }

    #[tokio::test]
    async fn a_tool_is_an_operation_of_the_session() {
        let task = called("freefall_run_task", json!({"text": "tidy up"})).await;
        let request: Value = serde_json::from_str(task["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(request, json!({"op": "run_task", "text": "tidy up"}));
        let screen = called("freefall_observe", Value::Null).await;
        assert_eq!(screen["content"][0]["text"], r#"{"seq":3}"#);
        assert_eq!(screen["content"][1]["data"], "/9j/");
        let refused = called("freefall_act", json!({"lines": ["press tab"]})).await;
        assert_eq!(refused["isError"], true);
        assert_eq!(refused["content"][0]["text"], "busy, stop the active task first");
    }

    #[tokio::test]
    async fn what_nobody_understands_is_an_error_not_an_end() {
        let code = |reply: Option<Value>| reply.unwrap()["error"]["code"].clone();
        assert_eq!(code(reply("{", async |v| Ok(v)).await), -32700);
        assert_eq!(
            code(answered(json!({"id": 1, "method": "resources/list"})).await),
            -32601
        );
        let params = json!({"name": "freefall_erase"});
        assert_eq!(
            code(answered(json!({"id": 1, "method": "tools/call", "params": params})).await),
            -32602
        );
    }

    #[tokio::test]
    async fn without_an_app_it_says_what_to_do() {
        let home = tempfile::tempdir().unwrap();
        assert_eq!(
            brain(home.path(), None, json!({"op": "tasks"})).await,
            Err(NO_APP.into())
        );
        assert_eq!(
            brain(home.path(), Some(1), json!({"op": "tasks"})).await,
            Err(NO_APP.into())
        );
    }
}
