//! What a model can do in a live conversation: act on the screen, look for
//! something on it, say something and hand over a job.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use freefall_kernel::{Frame, Job};
use freefall_planner::{Ended, why_unread};
use serde_json::Value;
use tokio::sync::mpsc::UnboundedSender;

use crate::desk::{ActingTurn, Delegated, Desk, News, Note};
use crate::failure::Failure;
use crate::plan::Plan;
use crate::targets::Targets;

/// Of a message in the bubble, in characters.
const MAX_SAID: usize = 400;
const MAX_NOTE: usize = 500;
/// What becomes of something that was to follow an action that did not go
/// well.
pub const AFTER_A_FAILURE: &str = "not run: the one before it did not finish";
/// No order to stop it: a model would, and the other action may be what the
/// user waits for.
pub const BUSY: &str = "busy: another action is running, and stop ends it";

pub struct Tools {
    desk: Rc<dyn Desk>,
    targets: Targets,
    /// Where the news of a delegated task goes.
    notes: UnboundedSender<String>,
    delegated: RefCell<Vec<Job<()>>>,
    /// The user has just asked for what the model does now, and it handed over
    /// no job for that.
    is_urgent: Cell<bool>,
    /// The last one it wrote.
    plan: RefCell<Plan>,
    /// That is for what the model does now, and not for something before that.
    is_planned: Cell<bool>,
}

impl Tools {
    pub fn new(desk: Rc<dyn Desk>, targets: Targets, notes: UnboundedSender<String>) -> Tools {
        Tools {
            desk,
            targets,
            notes,
            delegated: RefCell::default(),
            is_urgent: Cell::default(),
            plan: RefCell::default(),
            is_planned: Cell::default(),
        }
    }

    /// What the model does from now on is for what the user said last. If not, it
    /// goes on by itself.
    pub fn serves_the_user(&self, yes: bool) {
        self.is_urgent.set(yes);
    }

    /// What a request begins with, when that needs no model.
    pub async fn first_step(&self, request: &str) -> Option<String> {
        self.desk.first_step(request).await
    }

    /// Before it acts: what the user asks for now does not wait for a job from
    /// before that.
    pub async fn make_room(&self) {
        if self.is_urgent.get()
            && let Some(note) = self.desk.make_room().await
        {
            // When nobody reads it, the conversation is about to end.
            let _ = self.notes.send(note);
        }
    }

    /// The model writes its next lines with this screenshot in front of it.
    pub fn looks_at(&self, shown: Option<&Rc<Frame>>) {
        self.targets.looks_at(shown);
    }

    /// Nothing else acts until it is dropped.
    pub fn take_turn(&self) -> Result<Turn<'_>, String> {
        let turn = self.desk.take_turn().ok_or(BUSY)?;
        Ok(Turn { tools: self, turn })
    }

    pub fn note(&self, note: Note<'_>) {
        self.desk.note(note);
    }

    /// Look for something and show the user where it is. The answer is a name
    /// for it (`t1`, which a line writes as `@t1`) and what it is.
    pub async fn find(&self, target: &str) -> Option<(String, String)> {
        let (name, found) = self.targets.find(target).await?;
        self.desk.tell(News::Found(found.at));
        Some((name, found.label))
    }

    /// A message in the bubble.
    pub fn say(&self, text: &str) {
        self.desk.tell(News::Says(text.chars().take(MAX_SAID).collect()));
    }

    /// What the user asked for did not work.
    pub fn give_up(&self, failure: &Failure) {
        self.desk.tell(News::Failed(failure.clone()));
    }

    /// What the model has to know before it says that something was sent.
    pub async fn unread(&self) -> Option<&'static str> {
        self.desk.unread().await.map(why_unread)
    }

    /// The user said something. That may go on with what they asked for before.
    pub fn begin(&self) {
        self.is_planned.set(false);
    }

    /// What is left to do for the user, part by part.
    pub fn plan(&self, steps: &[String]) {
        if !self.is_planned.replace(true) {
            self.plan.take();
        }
        self.plan.borrow_mut().go_on_with(steps);
        self.show_plan();
    }

    /// The next part of it is done.
    pub fn tick(&self) {
        self.is_planned.set(true);
        if self.plan.borrow_mut().tick() {
            self.show_plan();
        }
    }

    /// What the user asked for is done, and with it the plan for that.
    pub fn finish(&self) {
        if self.is_planned.get() && self.plan.borrow_mut().finish() {
            self.show_plan();
        }
    }

    fn show_plan(&self) {
        self.desk.tell(News::Plan(self.plan.borrow().clone()));
    }

    /// Hand a job over. The answer is the number of its task; how it
    /// ends comes as a note.
    pub fn delegate(&self, job: &str) -> Result<u64, String> {
        let job = self.desk.delegate(job)?;
        let task = job.task;
        self.watch(job);
        self.is_urgent.set(false);
        Ok(task)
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

    /// Everything was stopped: how the delegated tasks end is no news.
    pub fn let_go(&self) {
        self.delegated.borrow_mut().clear();
    }

    /// Note a task for later. The answer is its number.
    pub fn add_task(&self, title: &str) -> u64 {
        self.desk.add_task(title)
    }

    /// The last tasks, for the model to read.
    pub fn tasks(&self) -> Value {
        self.desk.tasks()
    }

    /// One of the user's own words, or none of them any more.
    pub fn learn(&self, word: &str, on: bool) -> Result<(), String> {
        self.desk.learn(word, on)
    }

    /// Stop everything that works for the user.
    pub async fn stop(&self) {
        self.let_go();
        self.desk.stop().await;
    }
}

/// The one turn to act.
pub struct Turn<'a> {
    tools: &'a Tools,
    turn: Box<dyn ActingTurn>,
}

impl Turn<'_> {
    /// One line. It may name what it is about, as `click @"Send"`. An error:
    /// it could not even begin.
    pub async fn act(&self, line: &str) -> Result<Ended, String> {
        let placed = self.tools.targets.put_in(line.trim()).await;
        let placed = placed.inspect_err(|why| self.tools.note(Note::Refused { line, why }))?;
        self.turn.act(&placed).await
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::sync::mpsc::unbounded_channel;
    use tokio::task::LocalSet;
    use tokio::time::sleep;

    use super::*;
    use crate::testing::{World, button};

    #[tokio::test(start_paused = true)]
    async fn shows_the_user_what_it_found_and_what_it_says() {
        let world = World::new();
        world.desk.shows([button("Search", 1180, 558)]);
        let tools = world.tools(unbounded_channel().0);
        let found = Some(("t1".into(), "button \"Search\"".into()));
        assert_eq!(tools.find("search button").await, found);
        assert_eq!(tools.find("trash").await, None);
        tools.say(&"ñ".repeat(500));
        let long = News::Says("ñ".repeat(MAX_SAID));
        assert_eq!(*world.desk.news.borrow(), [News::Found((1200, 568)), long]);
    }

    #[test]
    fn a_plan_is_for_one_request_that_can_go_on() {
        let world = World::new();
        let tools = world.tools(unbounded_channel().0);
        let shown = || {
            let last = world.desk.news.take().pop();
            last.map(|news| match news {
                News::Plan(plan) => (plan.steps.join(", "), plan.done),
                other => panic!("{other:?}"),
            })
        };
        let list = |steps: &[&str]| tools.plan(&steps.iter().map(|&step| step.into()).collect::<Vec<_>>());
        tools.tick();
        tools.finish();
        assert_eq!(shown(), None, "there is no plan");
        list(&["find it", "copy it", "send it"]);
        assert_eq!(shown(), Some(("find it, copy it, send it".into(), 0)));
        tools.tick();
        list(&["ask for it"]);
        assert_eq!(shown(), Some(("find it, ask for it".into(), 1)));
        // They ask for the time in the middle of it, and then say "go on".
        tools.begin();
        tools.finish();
        assert_eq!(shown(), None, "that was something else");
        tools.begin();
        tools.tick();
        assert_eq!(shown(), Some(("find it, ask for it".into(), 2)));
        tools.begin();
        list(&["another", "thing"]);
        tools.finish();
        assert_eq!(shown(), Some(("another, thing".into(), 2)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_delegated_task_tells_how_it_ended_unless_it_was_let_go() {
        let world = World::new();
        LocalSet::new()
            .run_until(async {
                let (notes, mut told) = unbounded_channel();
                let tools = world.tools(notes);
                assert_eq!(tools.delegate("tidy the desktop"), Ok(1));
                assert_eq!(
                    told.recv().await.unwrap(),
                    "Delegated task #1 ended: done: tidy the desktop"
                );
                tools.delegate("tidy it again").unwrap();
                tools.let_go();
                sleep(Duration::from_millis(1)).await;
                tools.delegate("and again").unwrap();
                tools.stop().await;
                sleep(Duration::from_secs(1)).await;
                assert!(told.is_empty());
            })
            .await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_request_that_was_typed_tells_that_it_made_room() {
        let world = World::new();
        let (notes, mut told) = unbounded_channel();
        let tools = world.tools(notes);
        tools.serves_the_user(true);
        world.desk.elsewhere.replace(Some("\"tidy up\" was stopped".into()));
        tools.make_room().await;
        assert_eq!(told.try_recv().unwrap(), "\"tidy up\" was stopped");
        tools.make_room().await;
        assert!(told.is_empty());
    }
}
