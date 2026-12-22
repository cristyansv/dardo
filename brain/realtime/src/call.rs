//! One thing the model wants done, as it asks for it: a tool and its
//! arguments, and the answer it reads.

use freefall_lines::{drawing, verb_of};
use freefall_live::Tools;
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

/// Lines of one call.
pub const MAX_LINES: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "tool", content = "args", rename_all = "lowercase")]
pub enum Call {
    Act {
        #[serde(deserialize_with = "lines")]
        lines: Vec<String>,
    },
    Find {
        target: String,
    },
    Say {
        text: String,
    },
    Draw {
        #[serde(deserialize_with = "lines")]
        lines: Vec<String>,
    },
    Task {
        op: Op,
        #[serde(default)]
        text: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Op {
    Delegate,
    Add,
    Status,
    Stop,
}

/// A list, or one text with a command on each line.
fn lines<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Lines {
        Text(String),
        List(Vec<String>),
    }
    let lines = match Lines::deserialize(from)? {
        Lines::Text(text) => text.lines().map(str::to_owned).collect(),
        Lines::List(lines) => lines,
    };
    Ok(lines.into_iter().filter(|line| !line.trim().is_empty()).collect())
}

impl Call {
    /// The error says what the model wrote wrong.
    pub fn read(tool: &str, args: Value) -> Result<Call, String> {
        serde_json::from_value(json!({"tool": tool, "args": args})).map_err(|e| e.to_string())
    }

    /// Do it. The answer is what the model is told; `ok` in it is false when
    /// not all of it was done.
    pub async fn run(&self, tools: &Tools) -> Value {
        match self {
            Call::Act { lines } => act(tools, lines).await,
            Call::Draw { lines } => match lines.iter().find(|line| !draws(line)) {
                Some(other) => refused(format!("{other:?}: not a draw line")),
                None => act(tools, lines).await,
            },
            Call::Find { target } => match tools.find(target).await {
                Some((name, label)) => json!({"ok": true, "found": true, "ref": name, "label": label}),
                None => json!({"ok": true, "found": false}),
            },
            Call::Say { text } => {
                tools.say(text);
                json!({"ok": true})
            }
            Call::Task { op, text } => task(tools, *op, text).await,
        }
    }
}

async fn act(tools: &Tools, lines: &[String]) -> Value {
    if lines.is_empty() {
        return refused("no lines");
    }
    // Not its first lines: the model would send all of it again.
    if lines.len() > MAX_LINES {
        return refused(format!("at most {MAX_LINES} lines in one call. No lines ran."));
    }
    if !lines.iter().all(|line| draws(line)) {
        tools.make_room().await;
    }
    let turn = match tools.take_turn() {
        Ok(turn) => turn,
        Err(why) => return refused(why),
    };
    let mut done = vec![];
    for line in lines {
        match turn.act(line).await {
            Ok(ended) if ended.ran() => done.push(ended.to_string()),
            Ok(ended) => return json!({"ok": false, "done": done, "error": ended.to_string()}),
            Err(why) => return json!({"ok": false, "done": done, "error": why}),
        }
    }
    drop(turn);
    let mut answer = json!({"ok": true, "done": done});
    if let Some(why) = tools.unread().await {
        answer["note"] = why.into();
    }
    answer
}

async fn task(tools: &Tools, op: Op, text: &str) -> Value {
    match op {
        Op::Delegate if text.trim().is_empty() => refused("delegate needs text"),
        Op::Delegate => match tools.delegate(text) {
            Ok(task) => json!({
                "ok": true,
                "task_id": task,
                "note": "the planner is working; you will get a note when it ends",
            }),
            Err(why) => refused(why),
        },
        Op::Add => json!({"ok": true, "task_id": tools.add_task(text)}),
        Op::Status => json!({"ok": true, "tasks": tools.tasks()}),
        Op::Stop => {
            tools.stop().await;
            json!({"ok": true})
        }
    }
}

fn draws(line: &str) -> bool {
    verb_of(line).is_some_and(|verb| drawing::draws(&verb))
}

pub fn refused(why: impl Into<String>) -> Value {
    json!({"ok": false, "error": why.into()})
}

#[cfg(test)]
mod tests {
    use freefall_live::testing::{World, button};
    use freefall_live::{Desk, News};
    use freefall_planner::How;
    use freefall_protocol::brain::Unread;
    use tokio::sync::mpsc::unbounded_channel;
    use tokio::task::LocalSet;

    use super::*;

    fn call(tool: &str, args: Value) -> Call {
        Call::read(tool, args).unwrap()
    }

    fn act(lines: &[&str]) -> Call {
        call("act", json!({ "lines": lines }))
    }

    async fn run(world: &World, call: Call) -> Value {
        call.run(&world.tools(unbounded_channel().0)).await
    }

    #[test]
    fn reads_calls_and_says_what_is_wrong_with_one() {
        assert_eq!(
            call("act", json!({"lines": "click 1 2\n\npress enter"})),
            act(&["click 1 2", "press enter"])
        );
        assert_eq!(
            call("task", json!({"op": "status"})),
            Call::Task {
                op: Op::Status,
                text: String::new()
            }
        );
        for (tool, args, why) in [
            ("shell", json!({"command": "ls"}), "unknown variant `shell`"),
            ("find", json!({}), "missing field `target`"),
            ("act", json!({"lines": [1]}), "did not match"),
            ("task", json!({"op": "erase"}), "unknown variant `erase`"),
            ("say", json!("hi"), "invalid type"),
        ] {
            let error = Call::read(tool, args).unwrap_err();
            assert!(error.contains(why), "{tool}: {error}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn acts_line_by_line_in_one_turn() {
        let world = World::new();
        world.desk.shows([button("Search field", 1016, 558)]);
        let answer = run(
            &world,
            act(&["click @\"search field\"", " type \"Jev\"", "press enter"]),
        )
        .await;
        assert_eq!(
            answer,
            json!({"ok": true, "done": ["click 1036 568 (ok)", "type \"Jev\" (ok)", "press enter (ok)"]})
        );
        assert_eq!((world.desk.turns.get(), world.desk.is_acting()), (1, false));
    }

    #[tokio::test(start_paused = true)]
    async fn hears_that_what_it_sent_was_not_read() {
        let world = World::new();
        world.desk.unread.set(Some(Unread::Compacting));
        let answer = run(&world, act(&["type \"Hi\"", "press enter"])).await;
        assert_eq!(answer["ok"], true);
        let note = answer["note"].as_str().unwrap();
        assert!(note.contains("No key makes it faster"), "{note}");
        assert_eq!(run(&world, act(&["press tab"])).await.get("note"), None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_line_that_does_not_run_ends_the_batch() {
        let world = World::new();
        for how in [
            How::Denied("risk 1.00 (not confirmed)".into()),
            How::Failed("ok, but no".into()),
            How::Skipped("skipped: interrupted".into()),
        ] {
            world.desk.lines.borrow_mut().clear();
            world.desk.ends.borrow_mut().push_back(Ok(how.clone()));
            let answer = run(&world, act(&["click 1 2", "press enter"])).await;
            assert_eq!(
                answer,
                json!({"ok": false, "done": [], "error": format!("click 1 2 ({how})")})
            );
            assert_eq!(*world.desk.lines.borrow(), ["click 1 2"]);
        }
        world
            .desk
            .ends
            .borrow_mut()
            .push_back(Err("held: a password field".into()));
        let answer = run(&world, act(&["click 1 2", "press enter"])).await;
        assert_eq!(answer["error"], "held: a password field");
        let answer = run(&world, act(&["press tab", "click @t9", "press enter"])).await;
        assert_eq!(
            answer,
            json!({"ok": false, "done": ["press tab (ok)"], "error": "unknown ref t9"})
        );
    }

    #[tokio::test(start_paused = true)]
    async fn refuses_a_batch_before_any_of_it_runs() {
        let world = World::new();
        assert_eq!(run(&world, act(&[])).await, refused("no lines"));
        let answer = run(&world, act(&["press tab"; MAX_LINES + 1])).await;
        assert_eq!(answer, refused("at most 12 lines in one call. No lines ran."));
        assert_eq!(world.desk.turns.get(), 0);
        let answer = run(&world, act(&["press tab"; MAX_LINES])).await;
        assert_eq!(answer["done"].as_array().unwrap().len(), MAX_LINES);
        let turn = world.desk.take_turn();
        let answer = run(&world, act(&["press tab"])).await;
        assert!(answer["error"].as_str().unwrap().starts_with("busy"), "{answer}");
        drop(turn);
        assert_eq!(world.desk.lines.borrow().len(), MAX_LINES);
    }

    #[tokio::test(start_paused = true)]
    async fn draws_at_what_it_finds_and_never_acts() {
        let world = World::new();
        world.desk.shows([button("Search", 1180, 558)]);
        let draw = |lines: &[&str]| call("draw", json!({ "lines": lines }));
        let answer = run(&world, draw(&["circle @\"Search\" 30", "clear"])).await;
        assert_eq!(answer["done"], json!(["circle 1200 568 30 (ok)", "clear (ok)"]));
        let answer = run(&world, draw(&["circle 1 2 30", "click 10 10"])).await;
        assert_eq!(answer, refused("\"click 10 10\": not a draw line"));
        assert_eq!(world.desk.lines.borrow().len(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn finds_and_says() {
        let world = World::new();
        world.desk.shows([button("Search", 1180, 558)]);
        let answer = run(&world, call("find", json!({"target": "search button"}))).await;
        assert_eq!(
            answer,
            json!({"ok": true, "found": true, "ref": "t1", "label": "button \"Search\""})
        );
        let answer = run(&world, call("find", json!({"target": "trash"}))).await;
        assert_eq!(answer, json!({"ok": true, "found": false}));
        run(&world, call("say", json!({"text": "On it."}))).await;
        assert_eq!(world.desk.news.borrow()[1..], [News::Says("On it.".into())]);
    }

    #[tokio::test(start_paused = true)]
    async fn keeps_the_list_of_tasks() {
        let world = World::new();
        LocalSet::new()
            .run_until(async {
                let task = |op: &str, text: &str| run(&world, call("task", json!({"op": op, "text": text})));
                let answer = task("delegate", "tidy the desktop").await;
                assert_eq!((&answer["ok"], &answer["task_id"]), (&json!(true), &json!(1)));
                assert_eq!(task("add", "buy milk").await, json!({"ok": true, "task_id": 2}));
                assert_eq!(
                    task("status", "").await["tasks"],
                    json!(["tidy the desktop", "buy milk"])
                );
                assert_eq!(task("delegate", " ").await, refused("delegate needs text"));
                task("stop", "").await;
                assert_eq!(world.desk.stops.get(), 1);
            })
            .await;
    }
}
