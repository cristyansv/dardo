//! What a model can do in a live conversation: act on the screen, look for
//! something on it, draw on it, say something and hand over a task.

use std::cell::RefCell;
use std::rc::Rc;

use freefall_kernel::Job;
use freefall_lines::{drawing, verb_of};
use freefall_planner::Ended;
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedSender;

use crate::desk::{ActingTurn, Delegated, Desk, News};
use crate::targets::Targets;

/// Lines of one call.
pub const MAX_LINES: usize = 12;
/// Of a message in the bubble, in characters.
pub const MAX_SAID: usize = 400;
const MAX_NOTE: usize = 500;
/// The answer to a call that came after one that touched the screen and did
/// not go well.
pub const AFTER_A_FAILURE: &str = "not run: the one before it did not finish";
const BUSY: &str = "busy: another action is running, and stop ends it";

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
}

pub struct Tools {
    desk: Rc<dyn Desk>,
    targets: Targets,
    /// Where the news of a delegated task goes.
    notes: UnboundedSender<String>,
    delegated: RefCell<Vec<Job<()>>>,
}

impl Tools {
    pub fn new(desk: Rc<dyn Desk>, targets: Targets, notes: UnboundedSender<String>) -> Tools {
        Tools {
            desk,
            targets,
            notes,
            delegated: RefCell::default(),
        }
    }

    /// Do it. The answer is what the model is told; `ok` in it is false when
    /// not all of it was done.
    pub async fn run(&self, call: &Call) -> Value {
        match call {
            Call::Act { lines } => self.act(lines).await,
            Call::Draw { lines } => match lines.iter().find(|line| !draws(line)) {
                Some(other) => refused(format!("{other:?}: not a draw line")),
                None => self.act(lines).await,
            },
            Call::Find { target } => self.find(target).await,
            Call::Say { text } => {
                self.say(text);
                json!({"ok": true})
            }
            Call::Task { op, text } => self.task(*op, text).await,
        }
    }

    /// Nothing else acts until it is dropped.
    pub fn take_turn(&self) -> Result<Turn<'_>, String> {
        let turn = self.desk.take_turn().ok_or(BUSY)?;
        let targets = &self.targets;
        Ok(Turn { targets, turn })
    }

    /// A message in the bubble.
    pub fn say(&self, text: &str) {
        self.desk.tell(News::Says(text.chars().take(MAX_SAID).collect()));
    }

    /// The user stopped everything: how the delegated tasks end is no news.
    pub fn let_go(&self) {
        self.delegated.borrow_mut().clear();
    }

    async fn act(&self, lines: &[String]) -> Value {
        if lines.is_empty() {
            return refused("no lines");
        }
        // Not its first lines: the model would send all of it again.
        if lines.len() > MAX_LINES {
            return refused(format!("at most {MAX_LINES} lines in one call. No lines ran."));
        }
        let turn = match self.take_turn() {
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
        json!({"ok": true, "done": done})
    }

    async fn find(&self, target: &str) -> Value {
        let Some((name, found)) = self.targets.find(target).await else {
            return json!({"ok": true, "found": false});
        };
        self.desk.tell(News::Found(found.at));
        json!({"ok": true, "found": true, "ref": name, "label": found.label})
    }

    async fn task(&self, op: Op, text: &str) -> Value {
        match op {
            Op::Delegate if text.trim().is_empty() => refused("delegate needs text"),
            Op::Delegate => match self.delegate(text) {
                Ok(task) => json!({
                    "ok": true,
                    "task_id": task,
                    "note": "the planner is working; you will get a note when it ends",
                }),
                Err(why) => refused(why),
            },
            Op::Add => json!({"ok": true, "task_id": self.add_task(text)}),
            Op::Status => json!({"ok": true, "tasks": self.tasks()}),
            Op::Stop => {
                self.stop().await;
                json!({"ok": true})
            }
        }
    }

    /// Hand a job to the planner. The answer is the number of its task; how it
    /// ends comes as a note.
    pub fn delegate(&self, job: &str) -> Result<u64, String> {
        let job = self.desk.delegate(job)?;
        let task = job.task;
        self.watch(job);
        Ok(task)
    }

    /// Note a task for later. The answer is its number.
    pub fn add_task(&self, title: &str) -> u64 {
        self.desk.add_task(title)
    }

    /// The last tasks, for the model to read.
    pub fn tasks(&self) -> Value {
        self.desk.tasks()
    }

    /// Stop everything that works for the user.
    pub async fn stop(&self) {
        self.desk.stop().await;
    }

    fn watch(&self, job: Delegated) {
        let notes = self.notes.clone();
        let mut delegated = self.delegated.borrow_mut();
        delegated.retain(|job| !job.is_finished());
        delegated.push(Job::spawn(async move {
            let note = format!("Delegated task #{} ended: {}", job.task, job.ended.await);
            // Nobody listens once the conversation is over.
            let _ = notes.send(note.chars().take(MAX_NOTE).collect());
        }));
    }
}

/// The one turn to act.
pub struct Turn<'a> {
    targets: &'a Targets,
    turn: Box<dyn ActingTurn>,
}

impl Turn<'_> {
    /// One line. It may name what it is about, as `click @"Send"`. An error:
    /// it could not even begin.
    pub async fn act(&self, line: &str) -> Result<Ended, String> {
        let line = self.targets.put_in(line.trim()).await?;
        self.turn.act(&line).await
    }
}

fn draws(line: &str) -> bool {
    verb_of(line).is_some_and(|verb| drawing::draws(&verb))
}

fn refused(why: impl Into<String>) -> Value {
    json!({"ok": false, "error": why.into()})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{World, button};
    use freefall_planner::How;
    use tokio::sync::mpsc::unbounded_channel;
    use tokio::task::LocalSet;

    fn call(tool: &str, args: Value) -> Call {
        Call::read(tool, args).unwrap()
    }

    fn act(lines: &[&str]) -> Call {
        call("act", json!({ "lines": lines }))
    }

    async fn run(world: &World, call: Call) -> Value {
        world.tools(unbounded_channel().0).run(&call).await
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
        assert_eq!(run(&world, act(&["press tab"])).await, refused(BUSY));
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
        run(&world, call("say", json!({"text": "ñ".repeat(500)}))).await;
        let long = News::Says("ñ".repeat(MAX_SAID));
        assert_eq!(*world.desk.news.borrow(), [News::Found((1200, 568)), long]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_delegated_task_tells_how_it_ended() {
        let world = World::new();
        let (notes, mut told) = unbounded_channel();
        LocalSet::new()
            .run_until(async {
                let tools = world.tools(notes);
                let task = |op: &str, text: &str| call("task", json!({"op": op, "text": text}));
                let answer = tools.run(&task("delegate", "tidy the desktop")).await;
                assert_eq!((&answer["ok"], &answer["task_id"]), (&json!(true), &json!(1)));
                assert_eq!(
                    told.recv().await.unwrap(),
                    "Delegated task #1 ended: done: tidy the desktop"
                );
                assert_eq!(
                    tools.run(&task("add", "buy milk")).await,
                    json!({"ok": true, "task_id": 2})
                );
                assert_eq!(
                    tools.run(&task("status", "")).await["tasks"],
                    json!(["tidy the desktop", "buy milk"])
                );
                assert_eq!(tools.run(&task("delegate", " ")).await, refused("delegate needs text"));
                tools.run(&task("stop", "")).await;
                assert_eq!(world.desk.stops.get(), 1);
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_task_that_was_let_go_tells_nothing() {
        let world = World::new();
        let (notes, mut told) = unbounded_channel();
        LocalSet::new()
            .run_until(async {
                let tools = world.tools(notes);
                tools
                    .run(&call("task", json!({"op": "delegate", "text": "tidy the desktop"})))
                    .await;
                tools.let_go();
                drop(tools);
                assert_eq!(told.recv().await, None);
            })
            .await;
    }
}
