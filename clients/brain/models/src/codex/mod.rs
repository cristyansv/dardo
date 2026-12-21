//! `chatgpt:` plans on the user's ChatGPT plan, through their own Codex CLI.
//!
//! Codex runs as an app-server that is locked down (`launch`): it can only
//! hand command lines to the one tool Freefall offers. They go through the
//! same parser and safety gate as those of any other model. Each turn is a
//! thread of its own that Codex does not save, since the planner sends the
//! whole prompt and context every time.

mod launch;
mod problem;
mod server;
mod turn;

use std::path::PathBuf;
use std::rc::Rc;

use async_stream::try_stream;
use freefall_http::image::DataUrl;
use freefall_kernel::config::Env;
use freefall_kernel::model::Place;
use freefall_kernel::{Delta, Frame, Message, Model, ModelError, Turn};
use freefall_pycompat::text::strip;
use futures_util::future::LocalBoxFuture;
use futures_util::stream::LocalBoxStream;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::OnceCell;

use self::launch::Launch;
use self::problem::Asked;
use self::server::Server;
use self::turn::{CodexTurn, MAX_LINES, Said, TOOL};
use crate::program::{CAN_TRUST, Program, Programs};
use crate::prompt::{said, system, transcript};

pub const SIGN_IN_HINT: &str = "Run `codex login` in Terminal and choose Sign in with ChatGPT.";
/// Without Codex, or without a way to tell whose file it is.
pub const MISSING: &str = if CAN_TRUST {
    "Freefall could not find a trusted Codex CLI. Install it yourself (see developers.openai.com/codex), run `codex \
     login`, or set codex_bin / FREEFALL_CODEX_BIN to its absolute path."
} else {
    "Freefall could not find a trusted Codex CLI because file ownership checks are unavailable on this platform. Choose \
     another provider."
};

/// The user's Codex CLI: the path they chose in the settings or in
/// `FREEFALL_CODEX_BIN`, otherwise where it is usually installed.
pub fn find(env: &Env, codex_bin: &str) -> Option<Program> {
    let chosen = Some(codex_bin)
        .filter(|c| !c.is_empty())
        .or_else(|| env.get("FREEFALL_CODEX_BIN"));
    Programs::new(env).find("codex", chosen)
}

pub struct ChatGpt {
    name: String,
    /// Empty: the one in Codex's own settings.
    model: String,
    effort: String,
    codex: Option<Program>,
    /// Empty and private. Codex works here and not in a project of the user.
    folder: PathBuf,
    launch: OnceCell<Launch>,
}

impl ChatGpt {
    pub fn new(model: &str, effort: &str, codex: Option<Program>, folder: PathBuf) -> ChatGpt {
        let model = if model == "default" { "" } else { model };
        ChatGpt {
            name: format!("chatgpt:{}", if model.is_empty() { "default" } else { model }),
            model: model.into(),
            effort: effort.into(),
            codex,
            folder,
            launch: OnceCell::new(),
        }
    }

    async fn server(&self) -> Result<Rc<Server>, ModelError> {
        let codex = self.codex.as_ref().ok_or_else(|| ModelError::other(MISSING))?;
        let launch = self.launch.get_or_try_init(|| Launch::locked_down(codex)).await?;
        private_folder(&self.folder)
            .map_err(|e| ModelError::other(format!("could not create {}: {e}", self.folder.display())))?;
        Server::shared(codex, launch, &self.folder).await
    }

    fn thread(&self, messages: &[Message]) -> Value {
        let mut thread = json!({
            "baseInstructions": preamble() + &system(messages),
            "sandbox": "read-only",
            "approvalPolicy": "never",
            "ephemeral": true,
            "dynamicTools": [tool()],
            "config": {"web_search": "disabled"},
            "serviceName": "freefall",
            "cwd": self.folder,
        });
        if !self.model.is_empty() {
            thread["model"] = self.model.as_str().into();
        }
        thread
    }
}

impl Model for ChatGpt {
    fn name(&self) -> &str {
        &self.name
    }

    /// Starts the app-server. Nothing of the user goes to it.
    fn warm(&self) -> LocalBoxFuture<'_, Result<(), ModelError>> {
        Box::pin(async { self.server().await.map(drop) })
    }

    fn stream<'a>(&'a self, turn: Turn<'a>) -> LocalBoxStream<'a, Result<Delta, ModelError>> {
        Box::pin(try_stream! {
            let server = self.server().await?;
            let ask = |thread_id| Ask { thread_id, input: input(turn.messages, turn.images), effort: &self.effort };
            let mut codex = CodexTurn::start(server, &self.thread(turn.messages), ask).await?;
            turn.timing.mark_headers();
            let asked = if self.model.is_empty() { Asked::Nothing } else { Asked::Model(&self.model) };
            let mut offset = 0;
            loop {
                match codex.next(asked, turn.timing).await? {
                    Said::Lines(lines) => {
                        for line in lines {
                            turn.timing.mark_token();
                            let text = line + "\n";
                            let place = Some(Place { offset, attempt: 0 });
                            offset += text.len();
                            yield Delta { text, place };
                        }
                    }
                    // The model may write its lines as text instead. After a
                    // call the text is only talk.
                    Said::End(chat) if offset == 0 && !strip(&chat).is_empty() => {
                        turn.timing.mark_token();
                        yield format!("{}\n", strip(&chat)).into();
                        break;
                    }
                    Said::End(_) => break,
                }
            }
            turn.timing.mark_done();
        })
    }
}

fn private_folder(path: &PathBuf) -> std::io::Result<()> {
    let mut folder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
    folder.recursive(true).create(path)
}

fn preamble() -> String {
    format!(
        "You are running inside Freefall through the Codex CLI. You have exactly one tool, {TOOL}. Deliver this turn's \
         command lines by calling {TOOL} once with all of them, then end your turn. Do not write the commands as chat \
         text and do not use any other tool.\n\n"
    )
}

fn tool() -> Value {
    json!({
        "type": "function",
        "name": TOOL,
        "description": "Hand Freefall the next command lines to run on the user's Mac. Each string is one command in the \
            Freefall grammar from your instructions (for example: press cmd+t, click 412 230, type \"hello\", done \
            \"summary\"). Freefall checks every line with its safety gate before anything happens.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "lines": {
                    "type": "array",
                    "items": {"type": "string"},
                    "minItems": 1,
                    "maxItems": MAX_LINES,
                    "description": "Command lines, in order, one command per string.",
                }
            },
            "required": ["lines"],
            "additionalProperties": false,
        },
    })
}

/// The request of a turn.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Ask<'a> {
    thread_id: String,
    input: Vec<Input<'a>>,
    #[serde(skip_serializing_if = "str::is_empty")]
    effort: &'a str,
}

/// The screenshots travel inside the message, never as files.
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Input<'a> {
    Image { url: DataUrl<'a> },
    Text { text: String, text_elements: [(); 0] },
}

fn input<'a>(messages: &[Message], images: &'a [Rc<Frame>]) -> Vec<Input<'a>> {
    let said: Vec<&Message> = said(messages).filter(|m| !m.content.is_empty()).collect();
    let text = match said.as_slice() {
        [] => "Look at the screen and choose the next commands.".into(),
        [one] => one.content.clone(),
        several => transcript(several.iter().copied()),
    };
    let images = images.iter().map(|f| Input::Image { url: DataUrl(f) });
    images
        .chain([Input::Text {
            text,
            text_elements: [],
        }])
        .collect()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testing::{Stub, frame, reply_to, stand_still, text_of, until};
    use freefall_kernel::Role::{System, User};
    use freefall_kernel::StreamTiming;
    use futures_util::future::join;
    use futures_util::{FutureExt, StreamExt};
    use std::time::Duration;

    const DONE: &str = r#"lines 7 c1 '["press cmd+t","done \"ok\""]'; chat 'All queued.'; finish"#;

    fn model(stub: &Stub, model: &str) -> ChatGpt {
        let env = stub.env();
        ChatGpt::new(model, "low", find(&env, ""), env.home().join("data/chatgpt-workdir"))
    }

    /// The methods it was sent.
    fn asked(stub: &Stub) -> Vec<String> {
        stub.messages()
            .iter()
            .filter_map(|m| m["method"].as_str().map(str::to_owned))
            .collect()
    }

    fn sent(stub: &Stub, method: &str) -> Value {
        stub.messages().iter().find(|m| m["method"] == method).unwrap()["params"].clone()
    }

    async fn error(stub: &Stub, model: &ChatGpt) -> String {
        let error = reply_to(model, "go", &[], &StreamTiming::start()).await.unwrap_err();
        assert!(!error.to_string().is_empty(), "{:?}", stub.messages());
        error.to_string()
    }

    #[tokio::test(flavor = "local")]
    async fn plans_one_step_with_the_screenshot() {
        let usage =
            r#"note thread/tokenUsage/updated '{"tokenUsage":{"last":{"inputTokens":1200,"outputTokens":30}}}'"#;
        let reasoning = r#"note item/started '{"item":{"type":"reasoning"}}'"#;
        let stub = Stub::codex(&format!("{reasoning}; {usage}; {DONE}"));
        let (codex, timing) = (model(&stub, ""), StreamTiming::start());
        assert_eq!(codex.name(), "chatgpt:default");
        let pieces = reply_to(&codex, "go", &[frame(64, 40)], &timing).await.unwrap();
        let at = |offset, text: &str| Delta {
            text: text.into(),
            place: Some(Place { offset, attempt: 0 }),
        };
        // The chat text after a call is not a command.
        assert_eq!(pieces, [at(0, "press cmd+t\n"), at(12, "done \"ok\"\n")]);
        assert_eq!(
            (timing.input_tokens.get(), timing.output_tokens.get()),
            (Some(1200), Some(30))
        );
        assert!(timing.headers() <= timing.first_token() && timing.first_token() <= timing.done());

        let start = [
            "initialize",
            "initialized",
            "account/read",
            "mcpServerStatus/list",
            "mcpServerStatus/list",
        ];
        assert_eq!(
            asked(&stub),
            [start.as_slice(), &["thread/start", "turn/start"]].concat()
        );
        let thread = sent(&stub, "thread/start");
        for (key, value) in [
            ("sandbox", json!("read-only")),
            ("approvalPolicy", json!("never")),
            ("ephemeral", json!(true)),
            ("config", json!({"web_search": "disabled"})),
            ("dynamicTools", json!([tool()])),
            ("model", json!(null)),
        ] {
            assert_eq!(thread[key], value, "{key}");
        }
        assert_eq!(thread["baseInstructions"], preamble() + "SYS");
        assert_eq!(
            sent(&stub, "turn/start"),
            json!({
                "threadId": "thr_1",
                "input": [
                    {"type": "image", "url": "data:image/jpeg;base64,/9hqcGVn"},
                    {"type": "text", "text": "go", "text_elements": []},
                ],
                "effort": "low",
            })
        );
        let answers = stub
            .messages()
            .into_iter()
            .filter(|m| m["id"] == 7 && m["result"]["success"] == true);
        assert_eq!(answers.count(), 1);
    }

    #[tokio::test(flavor = "local")]
    async fn codex_works_in_an_empty_private_folder_without_keys() {
        use std::os::unix::fs::PermissionsExt;
        let stub = Stub::codex(DONE);
        text_of(&model(&stub, ""), &[]).await;
        let folder = PathBuf::from(&stub.seen("folder")[0]);
        assert!(folder.ends_with("data/chatgpt-workdir"), "{folder:?}");
        assert_eq!(folder.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(folder.read_dir().unwrap().count(), 0);
        assert!(
            !stub
                .seen("env")
                .iter()
                .any(|v| v.contains("sk-ant") || v.starts_with("FREEFALL"))
        );
    }

    #[tokio::test(flavor = "local")]
    async fn it_starts_ahead_and_one_process_serves_every_turn() {
        let stub = Stub::codex(DONE);
        model(&stub, "").warm().await.unwrap();
        assert!(!asked(&stub).contains(&"thread/start".into()));
        // A new model finds the one that runs.
        for _ in 0..3 {
            assert_eq!(text_of(&model(&stub, ""), &[]).await, "press cmd+t\ndone \"ok\"\n");
        }
        assert_eq!(stub.seen("pids").len(), 1);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn another_command_line_gets_a_process_of_its_own() {
        let _clock = stand_still();
        let stub = Stub::codex(DONE);
        model(&stub, "").warm().await.unwrap();
        // Meanwhile the user added an MCP server.
        stub.set(r#"servers='[{"name":"new-server"}]' page='{"result":{"data":[]}}'"#);
        assert!(text_of(&model(&stub, ""), &[]).await.contains("done"));
        assert_eq!(stub.seen("pids").len(), 2);
        // The first one gets the time to end by itself.
        stub.wait_seen("ended", 1).await;
        stub.wait_gone(0).await;
    }

    #[tokio::test(flavor = "local")]
    async fn a_turn_during_the_start_waits_for_it() {
        let stub = Stub::codex(DONE);
        let (warming, planning) = (model(&stub, ""), model(&stub, ""));
        let (warm, text) = join(warming.warm(), text_of(&planning, &[])).await;
        assert!(warm.is_ok() && text.contains("done"));
        assert_eq!(stub.seen("pids").len(), 1);
    }

    #[tokio::test(flavor = "local", start_paused = true)]
    async fn a_start_that_is_given_up_leaves_no_process() {
        // The second one does not stop when its input ends.
        for program in ["cat > /dev/null", "sleep 60"] {
            let clock = stand_still();
            let stub = Stub::codex(DONE);
            stub.set(&format!(
                r#"case "$*" in app-server*) echo $$ >> "$seen/pids"; exec {program} ;; esac"#
            ));
            let codex = model(&stub, "");
            let mut warm = codex.warm();
            until("it starts", || {
                assert!((&mut warm).now_or_never().is_none());
                !stub.seen("pids").is_empty()
            })
            .await;
            drop((warm, clock));
            tokio::time::sleep(Duration::from_secs(3)).await;
            stub.wait_gone(0).await;
        }
    }

    #[tokio::test(flavor = "local")]
    async fn one_that_ends_during_the_start_says_why() {
        let stub = Stub::codex(DONE);
        stub.set(r#"case "$*" in app-server*) read -r line; echo broken >&2; exit 1 ;; esac"#);
        assert_eq!(error(&stub, &model(&stub, "")).await, "the Codex CLI stopped: broken");
    }

    #[tokio::test(flavor = "local")]
    async fn a_sign_in_works_without_restarting_the_brain() {
        let stub = Stub::codex(DONE);
        stub.set("account=null");
        let codex = model(&stub, "");
        for _ in 0..2 {
            assert_eq!(
                error(&stub, &codex).await,
                format!("the Codex CLI is not signed in. {SIGN_IN_HINT}")
            );
        }
        stub.set("");
        assert!(text_of(&codex, &[]).await.contains("done"));
        assert_eq!(stub.seen("pids").len(), 3, "a signed-out one is not kept");
        stub.wait_gone(0).await;
    }

    #[tokio::test(flavor = "local")]
    async fn a_codex_that_may_have_other_tools_gets_no_thread() {
        for (settings, expected) in [
            (
                r#"page='{"result":{"data":[{"name":"other","tools":{}}]}}'"#,
                r#"the Codex MCP server "other" is still on"#,
            ),
            (
                r#"page='{"result":{"data":[{"name":"demo-server","tools":{"send":{}}}]}}'"#,
                r#"the Codex MCP server "demo-server" is still on"#,
            ),
            (
                r#"page='{"error":{"code":-32601,"message":"unknown method"}}'"#,
                "could not confirm that Codex MCP servers are off (Codex mcpServerStatus/list failed: unknown method)",
            ),
            (
                "page='{\"result\":{}}'",
                "could not confirm that Codex MCP servers are off (unexpected answer)",
            ),
            (
                "last_page=$page",
                "could not confirm that Codex MCP servers are off (too many pages)",
            ),
        ] {
            let stub = Stub::codex(DONE);
            stub.set(settings);
            let error = error(&stub, &model(&stub, "")).await;
            assert!(error.starts_with(expected), "{error}");
            assert!(!asked(&stub).contains(&"thread/start".into()));
        }
    }

    #[tokio::test(flavor = "local")]
    async fn any_other_tool_stops_the_step_and_codex() {
        let started = |item: &str| format!("note item/started '{{\"item\":{item}}}'");
        for (turn, what, answer) in [
            (
                started(r#"{"type":"commandExecution","command":"ls"}"#),
                "started a commandExecution step",
                None,
            ),
            (started(r#"{"type":"webSearch"}"#), "started a webSearch step", None),
            (
                started(r#"{"type":"dynamicToolCall","tool":"other"}"#),
                "started a dynamicToolCall step",
                None,
            ),
            (
                r#"ask 9 item/commandExecution/requestApproval '{"command":"rm"}'"#.into(),
                "asked for item/commandExecution/requestApproval",
                Some(json!({"result": {"decision": "cancel"}})),
            ),
            (
                r#"ask 9 execCommandApproval '{"command":"rm"}'"#.into(),
                "asked for execCommandApproval",
                Some(json!({"result": {"decision": "abort"}})),
            ),
            (
                r#"ask 9 item/tool/call '{"tool":"other","arguments":{"lines":["wait 1"]}}'"#.into(),
                "asked for item/tool/call",
                Some(json!({"error": {"code": -32601, "message": "not supported by Freefall"}})),
            ),
            (
                r#"ask 9 item/tool/call '{"tool":"freefall_commands","namespace":"mcp","arguments":{"lines":["wait 1"]}}'"#.into(),
                "asked for item/tool/call",
                Some(json!({"error": {"code": -32601, "message": "not supported by Freefall"}})),
            ),
        ] {
            let stub = Stub::codex(&turn);
            let error = error(&stub, &model(&stub, "")).await;
            assert_eq!(
                error,
                format!("Codex {what}, which Freefall does not allow; the step was stopped")
            );
            stub.wait_seen("messages", 8 + usize::from(answer.is_some())).await;
            assert_eq!(
                sent(&stub, "turn/interrupt"),
                json!({"threadId": "thr_1", "turnId": "U"})
            );
            if let Some(mut answer) = answer {
                answer["id"] = 9.into();
                assert!(stub.messages().contains(&answer), "{answer}");
            }
        }
    }

    #[tokio::test(flavor = "local")]
    async fn a_request_outside_the_turn_is_refused() {
        // For another thread, and after the turn.
        let ask = |id| {
            let call = r#"{"tool":"freefall_commands","arguments":{"lines":["press cmd+q"]}}"#;
            format!("ask {id} item/tool/call '{call}'")
        };
        let turn = format!(
            "thread=other; {}; thread=thr_1; {DONE}; wait_for end; {}",
            ask(8),
            ask(9)
        );
        let stub = Stub::codex(&turn);
        assert_eq!(text_of(&model(&stub, ""), &[]).await, "press cmd+t\ndone \"ok\"\n");
        stub.tell("end");
        stub.wait_seen("messages", 10).await;
        for id in [8, 9] {
            let refused = json!({"id": id, "error": {"code": -32601, "message": "not supported by Freefall"}});
            assert!(stub.messages().contains(&refused), "{id}");
        }
    }

    #[tokio::test(flavor = "local")]
    async fn text_counts_only_when_the_tool_was_not_called() {
        let retried = "error '{\"willRetry\":true,\"error\":{}}'";
        for (turn, expected) in [
            (
                r"chat 'press cmd'; chat '+t\n'; chat 'wait 5'; finish".into(),
                "press cmd+t\nwait 5\n",
            ),
            (
                format!("chat 'click 1'; note {retried}; chat 'wait 5'; finish"),
                "wait 5\n",
            ),
            ("chat ' '; finish".into(), ""),
            // Delivered twice, it runs once. A second call runs, also with the same line.
            (
                format!(
                    r#"lines 7 c1 '["press tab"]'; note {retried}; lines 8 c1 '["press tab"]'; lines 9 c2 '["press tab"]'; finish"#
                ),
                "press tab\npress tab\n",
            ),
        ] {
            let stub = Stub::codex(&turn);
            assert_eq!(text_of(&model(&stub, ""), &[]).await, expected, "{turn}");
        }
    }

    #[tokio::test(flavor = "local")]
    async fn a_failed_turn_says_why() {
        for (name, turn, expected) in [
            (
                "m",
                r#"note error '{"error":{"message":"rate limited"}}'"#,
                "Codex error: rate limited",
            ),
            (
                "m",
                r#"note turn/completed '{"turn":{"status":"failed","error":{"message":"model_not_found"}}}'"#,
                "Codex turn failed: model_not_found Freefall asked Codex for \"m\".",
            ),
            (
                "default",
                r#"note error '{"error":{"message":"The model x does not exist"}}'"#,
                "Codex error: The model x does not exist Freefall asked for no model",
            ),
            (
                "m",
                "for line in one two three four; do echo $line >&2; done; exit 1",
                "the Codex CLI stopped mid-turn: two | three | four",
            ),
            (
                "m",
                "printf '%0500d' 7 >&2; exit 1",
                &format!("the Codex CLI stopped mid-turn: {:0400}", 7),
            ),
        ] {
            let stub = Stub::codex(turn);
            let codex = model(&stub, name);
            let error = error(&stub, &codex).await;
            assert!(error.starts_with(expected), "{error}");
            assert_eq!(
                sent(&stub, "thread/start")["model"],
                if name == "m" { json!("m") } else { json!(null) }
            );
        }
    }

    #[tokio::test(flavor = "local")]
    async fn a_codex_that_stopped_is_started_again() {
        let stub = Stub::codex(&format!("[ $threads = 2 ] && exit 1; {DONE}"));
        let codex = model(&stub, "");
        assert!(text_of(&codex, &[]).await.contains("done"));
        assert_eq!(error(&stub, &codex).await, "the Codex CLI stopped mid-turn");
        assert!(text_of(&codex, &[]).await.contains("done"));
        assert_eq!(stub.seen("pids").len(), 2);
    }

    #[tokio::test(flavor = "local")]
    async fn two_turns_at_once_do_not_mix() {
        let stub = Stub::codex(
            r#"if [ $threads = 2 ]; then
                 for thread in thr_2 thr_1 thr_2; do chat "$thread "; done
                 for thread in thr_1 thr_2; do finish; done
               fi"#,
        );
        let codex = model(&stub, "");
        codex.warm().await.unwrap();
        let messages = [Message::new(System, "SYS"), Message::new(User, "go")];
        let (one, two) = (StreamTiming::start(), StreamTiming::start());
        let turn = |timing| Turn {
            messages: &messages,
            images: &[],
            tools: &[],
            max_tokens: 800,
            timing,
        };
        // The second starts once the first is on its way.
        let mut first = codex.stream(turn(&one));
        while asked(&stub).len() < 7 {
            assert!(first.next().now_or_never().is_none());
            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        }
        let mut second = codex.stream(turn(&two));
        let (first, second) = join(first.next(), second.next()).await;
        let text = |piece: Option<Result<Delta, ModelError>>| piece.unwrap().unwrap().text;
        assert_eq!((text(first), text(second)), ("thr_1\n".into(), "thr_2 thr_2\n".into()));
    }

    #[tokio::test(flavor = "local")]
    async fn a_turn_that_is_given_up_or_late_is_interrupted() {
        for late in [false, true] {
            let stub = Stub::codex(r#"lines 7 c1 '["press cmd+t"]'"#);
            let codex = model(&stub, "");
            let (timing, messages) = (StreamTiming::start(), [Message::new(User, "go")]);
            let turn = Turn {
                messages: &messages,
                images: &[],
                tools: &[],
                max_tokens: 800,
                timing: &timing,
            };
            let mut reply = codex.stream(turn);
            assert_eq!(reply.next().await.unwrap().unwrap().text, "press cmd+t\n");
            if late {
                tokio::time::pause();
                let error = reply.next().await.unwrap().unwrap_err();
                assert_eq!(error.to_string(), "the Codex turn took longer than 90 s");
                tokio::time::resume();
            }
            drop(reply);
            // The start (5), the thread, the turn, the answer to the call.
            stub.wait_seen("messages", 9).await;
            assert_eq!(asked(&stub).last().unwrap(), "turn/interrupt");
        }
    }

    #[tokio::test]
    async fn without_the_cli_it_says_how_to_install_it() {
        let codex = ChatGpt::new(
            "",
            "low",
            find(&crate::testing::env(&[]), "/nonexistent/codex"),
            PathBuf::new(),
        );
        let error = reply_to(&codex, "go", &[], &StreamTiming::start()).await.unwrap_err();
        assert_eq!(error.to_string(), MISSING);
    }
}
