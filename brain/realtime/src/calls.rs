//! What the model asked for and has no answer yet.

use std::collections::VecDeque;
use std::future::poll_fn;
use std::rc::Rc;
use std::task::Poll;

use freefall_live::{AFTER_A_FAILURE, Op, Tools};
use futures_util::future::LocalBoxFuture;
use serde_json::{Value, json};

use crate::check::Check;
use crate::pace::Work;
use crate::service::Input;

const STOPPED: &str = "stopped by the user";
/// The last answers are kept for a service that asks again.
const KEPT: usize = 64;

pub struct Calls {
    tools: Rc<Tools>,
    check: Option<Rc<Check>>,
    running: Vec<Running>,
    /// They come after one that changes the screen.
    waiting: VecDeque<Wanted>,
    /// Not told yet.
    ready: VecDeque<Input>,
    /// By the names of the calls. A service that connects again may repeat
    /// one, and nothing must run twice.
    answered: VecDeque<(String, Value)>,
}

struct Wanted {
    id: String,
    tool: String,
    call: Call,
}

struct Running {
    wanted: Rc<Wanted>,
    work: LocalBoxFuture<'static, Value>,
}

enum Call {
    Check(Rc<Check>, String),
    Tool(freefall_live::Call),
}

impl Call {
    async fn run(&self, tools: &Tools) -> Value {
        match self {
            Call::Check(check, question) => check.ask(question).await,
            Call::Tool(call) => tools.run(call).await,
        }
    }

    fn acts(&self) -> bool {
        matches!(self, Call::Tool(freefall_live::Call::Act { .. }))
    }

    fn changes_the_screen(&self) -> bool {
        self.acts() || matches!(self, Call::Tool(freefall_live::Call::Draw { .. }))
    }

    fn needs_the_screen(&self) -> bool {
        self.changes_the_screen() || matches!(self, Call::Check(..) | Call::Tool(freefall_live::Call::Find { .. }))
    }

    fn stops(&self) -> bool {
        matches!(self, Call::Tool(freefall_live::Call::Task { op: Op::Stop, .. }))
    }
}

impl Calls {
    pub fn new(tools: Tools, check: Option<Check>) -> Calls {
        Calls {
            tools: Rc::new(tools),
            check: check.map(Rc::new),
            running: vec![],
            waiting: VecDeque::new(),
            ready: VecDeque::new(),
            answered: VecDeque::new(),
        }
    }

    /// Do what the model wants, unless there is a reason not to do anything.
    pub fn begin(&mut self, id: String, tool: String, args: Value, refusal: Option<&str>) {
        if !id.is_empty() {
            if let Some((_, answer)) = self.answered.iter().find(|(answered, _)| *answered == id) {
                let result = answer.clone();
                return self.ready.push_back(Input::Result { id, tool, result });
            }
            let running = self.running.iter().map(|running| &running.wanted.id);
            if running
                .chain(self.waiting.iter().map(|wanted| &wanted.id))
                .any(|known| *known == id)
            {
                return;
            }
        }
        let call = match refusal {
            Some(why) => Err(why.to_owned()),
            None => self.read(&tool, args),
        };
        let call = match call {
            Ok(call) => call,
            Err(why) => return self.answer(id, tool, refused(&why)),
        };
        if call.stops() {
            self.stop();
        }
        let waits = call.needs_the_screen() && (self.is_changing_the_screen() || !self.waiting.is_empty());
        let wanted = Wanted { id, tool, call };
        if waits {
            self.waiting.push_back(wanted);
        } else {
            self.start(wanted);
        }
    }

    fn read(&self, tool: &str, args: Value) -> Result<Call, String> {
        match (tool, &self.check, args["question"].as_str()) {
            ("check", Some(check), Some(question)) => Ok(Call::Check(check.clone(), question.into())),
            ("check", Some(_), None) => Err("missing field `question`".into()),
            _ => freefall_live::Call::read(tool, args).map(Call::Tool),
        }
    }

    fn is_changing_the_screen(&self) -> bool {
        self.running
            .iter()
            .any(|running| running.wanted.call.changes_the_screen())
    }

    fn start(&mut self, wanted: Wanted) {
        let wanted = Rc::new(wanted);
        let (this, tools) = (wanted.clone(), self.tools.clone());
        let work = Box::pin(async move { this.call.run(&tools).await });
        self.running.push(Running { wanted, work });
    }

    /// Start what waits no longer.
    fn go_on(&mut self) {
        while !self.is_changing_the_screen()
            && let Some(wanted) = self.waiting.pop_front()
        {
            self.start(wanted);
        }
    }

    fn answer(&mut self, id: String, tool: String, result: Value) {
        self.remember(&id, &result);
        self.ready.push_back(Input::Result { id, tool, result });
    }

    fn remember(&mut self, id: &str, result: &Value) {
        if id.is_empty() {
            return;
        }
        if self.answered.len() == KEPT {
            self.answered.pop_front();
        }
        self.answered.push_back((id.to_owned(), result.clone()));
    }

    /// The service no longer wants these done, nor an answer to them.
    pub fn cancel(&mut self, ids: &[String]) {
        let running = self.running.extract_if(.., |running| ids.contains(&running.wanted.id));
        let mut cancelled: Vec<_> = running.map(|running| running.wanted.id.clone()).collect();
        self.waiting.retain(|wanted| {
            let stays = !ids.contains(&wanted.id);
            if !stays {
                cancelled.push(wanted.id.clone());
            }
            stays
        });
        for id in cancelled {
            self.remember(&id, &refused("cancelled"));
        }
        self.go_on();
    }

    /// End all of them where they are, and tell the model why. Only a stop of
    /// its own gets done.
    pub fn break_off(&mut self, why: &str) {
        let running = self.running.extract_if(.., |running| !running.wanted.call.stops());
        let running = running.map(|running| (running.wanted.id.clone(), running.wanted.tool.clone()));
        let waiting = self.waiting.drain(..).map(|wanted| (wanted.id, wanted.tool));
        for (id, tool) in running.chain(waiting).collect::<Vec<_>>() {
            self.answer(id, tool, refused(why));
        }
    }

    /// The user stopped everything.
    pub fn stop(&mut self) {
        self.tools.let_go();
        self.break_off(STOPPED);
    }

    pub fn work(&self) -> Work {
        if self.running.iter().any(|running| running.wanted.call.acts()) {
            Work::Acting
        } else if self.running.is_empty() {
            Work::Nothing
        } else {
            Work::Something
        }
    }

    /// The next answer for the service. Nothing is lost when this is dropped
    /// before it is ready.
    pub async fn next(&mut self) -> Input {
        poll_fn(|cx| {
            loop {
                if let Some(answer) = self.ready.pop_front() {
                    return Poll::Ready(answer);
                }
                let mut running = self.running.iter_mut().enumerate();
                let done = running.find_map(|(i, running)| match running.work.as_mut().poll(cx) {
                    Poll::Ready(result) => Some((i, result)),
                    Poll::Pending => None,
                });
                let Some((i, result)) = done else {
                    return Poll::Pending;
                };
                let ended = self.running.remove(i).wanted;
                let failed = ended.call.changes_the_screen() && result["ok"] != true;
                self.answer(ended.id.clone(), ended.tool.clone(), result);
                if failed {
                    // They were asked for as if it had gone well.
                    for wanted in std::mem::take(&mut self.waiting) {
                        self.answer(wanted.id, wanted.tool, refused(AFTER_A_FAILURE));
                    }
                }
                self.go_on();
            }
        })
        .await
    }
}

fn refused(why: &str) -> Value {
    json!({"ok": false, "error": why})
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use freefall_live::testing::{World, button};
    use freefall_live::{MAX_LINES, Targets};
    use freefall_planner::How;
    use serde_json::json;
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
    use tokio::task::LocalSet;
    use tokio::time::{Instant, timeout};

    use super::*;

    /// A line takes a second.
    fn world() -> World {
        let world = World::new();
        world.desk.takes.set(Duration::from_secs(1));
        world.desk.shows([button("Go", 1180, 558)]);
        world
    }

    fn calls(world: &World) -> (Calls, UnboundedReceiver<String>) {
        let (notes, told) = unbounded_channel();
        let tools = Tools::new(world.desk.clone(), Targets::by_name(world.finder()), notes);
        (Calls::new(tools, None), told)
    }

    fn act(calls: &mut Calls, id: &str, line: &str) {
        calls.begin(id.into(), "act".into(), json!({"lines": [line]}), None);
    }

    fn begin(calls: &mut Calls, id: &str, tool: &str, args: Value) {
        calls.begin(id.into(), tool.into(), args, None);
    }

    /// The next answer: which call it is for, and what it says.
    async fn answer(calls: &mut Calls) -> (String, Value) {
        match timeout(Duration::from_secs(60), calls.next()).await {
            Ok(Input::Result { id, result, .. }) => (id, result),
            other => panic!("{other:?}"),
        }
    }

    async fn answers<const N: usize>(calls: &mut Calls) -> [(String, String); N] {
        let mut answers = [const { (String::new(), String::new()) }; N];
        for answer_of in &mut answers {
            let (id, result) = answer(calls).await;
            *answer_of = (id, result["error"].as_str().unwrap_or("ok").to_owned());
        }
        answers
    }

    async fn nothing_more(calls: &mut Calls) {
        assert!(timeout(Duration::from_secs(60), calls.next()).await.is_err());
    }

    fn told<const N: usize>(answers: [(&str, &str); N]) -> [(String, String); N] {
        answers.map(|(id, error)| (id.into(), error.into()))
    }

    #[tokio::test(start_paused = true)]
    async fn only_one_call_touches_the_screen_at_a_time() {
        let world = world();
        let (mut calls, _) = calls(&world);
        act(&mut calls, "c1", "press a");
        act(&mut calls, "c2", "press b");
        begin(&mut calls, "c3", "draw", json!({"lines": ["clear"]}));
        begin(&mut calls, "c4", "say", json!({"text": "hello"}));
        assert_eq!(calls.work(), Work::Acting);
        let start = Instant::now();
        for (id, seconds) in [("c4", 0), ("c1", 1), ("c2", 2), ("c3", 3)] {
            let (answered, result) = answer(&mut calls).await;
            assert_eq!(
                (&*answered, &result["ok"], start.elapsed().as_secs()),
                (id, &json!(true), seconds)
            );
        }
        assert_eq!(*world.desk.lines.borrow(), ["press a", "press b", "clear"]);
        assert_eq!(calls.work(), Work::Nothing);
    }

    #[tokio::test(start_paused = true)]
    async fn what_reads_the_screen_waits_for_what_changes_it() {
        let world = world();
        let (mut calls, _) = calls(&world);
        let find = |target: &str| json!({ "target": target });
        // These two look at the same time: neither changes anything.
        begin(&mut calls, "c1", "find", find("Stop"));
        begin(&mut calls, "c2", "find", find("Cancel"));
        assert_eq!(calls.work(), Work::Something);
        let start = Instant::now();
        assert_eq!(answers(&mut calls).await, told([("c1", "ok"), ("c2", "ok")]));
        assert!(start.elapsed().as_millis() < 1000);
        act(&mut calls, "c3", "press a");
        begin(&mut calls, "c4", "find", find("Go"));
        act(&mut calls, "c5", "press b");
        assert_eq!(
            answers(&mut calls).await,
            told([("c3", "ok"), ("c4", "ok"), ("c5", "ok")])
        );
    }

    #[tokio::test(start_paused = true)]
    async fn nothing_follows_an_action_that_did_not_go_well() {
        for how in [How::Denied("risk 1.00".into()), How::Failed("no such key".into())] {
            let world = world();
            let (mut calls, _) = calls(&world);
            world.desk.ends.borrow_mut().push_back(Ok(how.clone()));
            act(&mut calls, "c1", "press a");
            act(&mut calls, "c2", "press b");
            begin(&mut calls, "c3", "find", json!({"target": "Go"}));
            begin(&mut calls, "c4", "draw", json!({"lines": ["clear"]}));
            let failed = format!("press a ({how})");
            assert_eq!(
                answers(&mut calls).await,
                told([
                    ("c1", &failed),
                    ("c2", AFTER_A_FAILURE),
                    ("c3", AFTER_A_FAILURE),
                    ("c4", AFTER_A_FAILURE)
                ])
            );
            // The model knows now. What it asks for next is something else.
            act(&mut calls, "c5", "press c");
            assert_eq!(answers(&mut calls).await, told([("c5", "ok")]));
            assert_eq!(*world.desk.lines.borrow(), ["press a", "press c"]);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn says_what_is_wrong_with_a_call() {
        let world = world();
        let (mut calls, _) = calls(&world);
        for (tool, args, why) in [
            ("shell", json!({"command": "ls"}), "unknown variant `shell`"),
            ("act", json!("{\"lines\": [\"pre"), "invalid type: string"),
            ("check", json!({"question": "Is it open?"}), "unknown variant `check`"),
            ("act", json!({"lines": ["click 1 2"]}), "not raw coordinates"),
        ] {
            begin(&mut calls, "", tool, args);
            let (_, result) = answer(&mut calls).await;
            assert!(result["error"].as_str().unwrap().contains(why), "{tool}: {result}");
        }
        calls.begin(
            "c1".into(),
            "act".into(),
            json!({"lines": ["press a"]}),
            Some("not now"),
        );
        assert_eq!(answers(&mut calls).await, told([("c1", "not now")]));
        assert!(world.desk.lines.borrow().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn a_call_that_comes_again_never_runs_twice() {
        let world = world();
        let (mut calls, _) = calls(&world);
        // Still running, or waiting: it is answered once.
        for _ in 0..2 {
            act(&mut calls, "c1", "press a");
            act(&mut calls, "c2", "press b");
        }
        let first = answer(&mut calls).await;
        answer(&mut calls).await;
        nothing_more(&mut calls).await;
        act(&mut calls, "c1", "press a");
        assert_eq!(answer(&mut calls).await, first);
        // Neither does one that was refused as a whole.
        for _ in 0..2 {
            let lines = vec!["press c"; MAX_LINES + 1];
            begin(&mut calls, "c3", "act", json!({ "lines": lines }));
            assert_eq!(
                answers(&mut calls).await,
                told([("c3", "at most 12 lines in one call. No lines ran.")])
            );
        }
        assert_eq!(*world.desk.lines.borrow(), ["press a", "press b"]);
        // Without a name nobody can tell.
        for _ in 0..2 {
            act(&mut calls, "", "press d");
            answer(&mut calls).await;
        }
        assert_eq!(world.desk.lines.borrow().len(), 4);
    }

    #[tokio::test(start_paused = true)]
    async fn a_cancelled_call_ends_at_once_without_an_answer() {
        let world = world();
        let (mut calls, _) = calls(&world);
        for (id, key) in [("c1", "a"), ("c2", "b"), ("c3", "c")] {
            act(&mut calls, id, &format!("press {key}"));
        }
        assert!(timeout(Duration::from_millis(500), calls.next()).await.is_err());
        assert!(world.desk.is_acting());
        calls.cancel(&["c1".into(), "c2".into(), "c9".into()]);
        assert_eq!(answers(&mut calls).await, told([("c3", "ok")]));
        assert_eq!(*world.desk.lines.borrow(), ["press a", "press c"]);
        for id in ["c1", "c2"] {
            act(&mut calls, id, "press a");
            assert_eq!(answers(&mut calls).await, told([(id, "cancelled")]));
        }
        assert_eq!(world.desk.lines.borrow().len(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn a_stop_ends_all_calls_and_answers_each() {
        let world = world();
        let (mut calls, _) = calls(&world);
        act(&mut calls, "c1", "press a");
        act(&mut calls, "c2", "press b");
        begin(&mut calls, "c3", "find", json!({"target": "Trash"}));
        assert!(timeout(Duration::from_millis(500), calls.next()).await.is_err());
        calls.stop();
        // Whoever waits for the screen to be free gets it now.
        assert!(!world.desk.is_acting());
        assert_eq!(calls.work(), Work::Nothing);
        assert_eq!(
            answers(&mut calls).await,
            told([("c1", STOPPED), ("c2", STOPPED), ("c3", STOPPED)])
        );
        nothing_more(&mut calls).await;
        assert_eq!(*world.desk.lines.borrow(), ["press a"]);
    }

    #[tokio::test(start_paused = true)]
    async fn the_model_can_stop_what_it_is_doing() {
        let world = world();
        world.desk.takes.set(Duration::from_secs(1000));
        let (mut calls, _) = calls(&world);
        act(&mut calls, "c1", "press a");
        assert!(timeout(Duration::from_millis(500), calls.next()).await.is_err());
        let start = Instant::now();
        begin(&mut calls, "c2", "task", json!({"op": "stop"}));
        // Not even the user talking keeps it from getting done.
        calls.break_off("stopped: the user started talking over you");
        assert_eq!(answers(&mut calls).await, told([("c1", STOPPED), ("c2", "ok")]));
        assert!(start.elapsed().as_millis() < 10);
        assert_eq!(world.desk.stops.get(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn after_a_stop_a_delegated_task_is_no_news() {
        let world = world();
        LocalSet::new()
            .run_until(async {
                for (stops, news) in [(false, Some("Delegated task #1 ended: done: tidy up")), (true, None)] {
                    let (mut calls, mut notes) = calls(&world);
                    begin(&mut calls, "c1", "task", json!({"op": "delegate", "text": "tidy up"}));
                    answer(&mut calls).await;
                    if stops {
                        calls.stop();
                    }
                    let note = timeout(Duration::from_secs(1), notes.recv()).await;
                    assert_eq!(note.ok().flatten().as_deref(), news);
                }
            })
            .await;
    }
}
