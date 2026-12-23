//! What a model can do in a live conversation: act on the screen, look for
//! something on it, say something and hand over a job.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::{Frame, Job};
use freefall_planner::{Ended, why_unread};
use serde_json::Value;
use tokio::sync::mpsc::UnboundedSender;
use tokio::time::Instant;

use crate::desk::{ActingTurn, Delegated, Desk, News, Note};
use crate::failure::Failure;
use crate::plan::Plan;
use crate::targets::{Targets, has_to_look};

/// Of a message in the bubble, in characters.
const MAX_SAID: usize = 400;
const MAX_NOTE: usize = 500;
/// A list that nobody came back to for so long is not under way any more.
const FORGOTTEN: Duration = Duration::from_secs(300);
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
    /// Since when it is as it is.
    planned: Cell<Instant>,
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
            planned: Cell::new(Instant::now()),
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
        self.end_plan();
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

    /// What is left to do for the user, part by part. A list that is not
    /// through goes on, whatever they said since.
    pub fn plan(&self, steps: &[String]) {
        if !self.is_planned.replace(true) && self.left().is_empty() {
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

    /// Whether the list is of what the model does now.
    pub fn is_planned(&self) -> bool {
        self.is_planned.get()
    }

    /// The parts of the list that are still to do.
    pub fn left(&self) -> Vec<String> {
        match self.planned.get().elapsed() < FORGOTTEN {
            true => self.plan.borrow().left().iter().map(|step| step.says.clone()).collect(),
            false => vec![],
        }
    }

    /// Nobody goes on with what is left of the list. One that is through goes
    /// by itself.
    pub fn end_plan(&self) {
        if !self.plan.borrow().left().is_empty() {
            self.plan.take();
            self.show_plan();
        }
    }

    fn show_plan(&self) {
        self.planned.set(Instant::now());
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
        let line = line.trim();
        if has_to_look(line) {
            self.tools.note(Note::Names(line));
        }
        let placed = self.tools.targets.put_in(line).await;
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

    /// The last list that the user was shown: its parts, and how many are done.
    fn shown(world: &World) -> Option<(String, usize)> {
        let last = world.desk.news.take().pop();
        last.map(|news| match news {
            News::Plan(Plan { steps, done }) => {
                let says: Vec<_> = steps.into_iter().map(|step| step.says).collect();
                (says.join(", "), done)
            }
            other => panic!("{other:?}"),
        })
    }

    fn list(tools: &Tools, steps: &[&str]) {
        tools.plan(&steps.iter().map(|&step| step.into()).collect::<Vec<_>>());
    }

    #[tokio::test(start_paused = true)]
    async fn a_list_is_open_until_all_of_it_is_done() {
        let world = World::new();
        let tools = world.tools(unbounded_channel().0);
        tools.tick();
        tools.end_plan();
        assert!(shown(&world).is_none() && tools.left().is_empty(), "there is none");
        list(&tools, &["find it", "copy it", "send it"]);
        assert_eq!(shown(&world), Some(("find it, copy it, send it".into(), 0)));
        tools.tick();
        list(&tools, &["ask for it"]);
        assert_eq!(shown(&world), Some(("find it, ask for it".into(), 1)));
        // They ask for something more in the middle of it.
        tools.begin();
        assert_eq!(tools.left(), ["ask for it"]);
        list(&tools, &["ask for it", "send it"]);
        assert_eq!(shown(&world), Some(("find it, ask for it, send it".into(), 1)));
        tools.tick();
        tools.tick();
        assert_eq!((shown(&world).unwrap().1, tools.left()), (3, vec![]));
        list(&tools, &["archive it"]);
        assert_eq!(
            shown(&world),
            Some(("find it, ask for it, send it, archive it".into(), 3)),
            "of the same request"
        );
        tools.tick();
        tools.begin();
        list(&tools, &["another", "thing"]);
        assert_eq!(shown(&world), Some(("another, thing".into(), 0)), "nothing was left");
    }

    #[tokio::test(start_paused = true)]
    async fn a_list_that_is_over_goes_away() {
        let world = World::new();
        let tools = world.tools(unbounded_channel().0);
        let nothing_worked = Failure {
            what: "No.".into(),
            tried: vec![],
        };
        for end in [&|| tools.end_plan(), &|| tools.give_up(&nothing_worked)] as [&dyn Fn(); 2] {
            list(&tools, &["find it", "copy it"]);
            tools.tick();
            world.desk.news.take();
            end();
            let gone = News::Plan(Plan::default());
            assert!(world.desk.news.take().contains(&gone) && tools.left().is_empty());
            list(&tools, &["find it"]);
            tools.tick();
            world.desk.news.take();
            end();
            assert!(
                !world.desk.news.take().contains(&gone),
                "they see that all of it is done"
            );
        }
    }

    /// Nobody pays a bill that they spoke of an hour ago.
    #[tokio::test(start_paused = true)]
    async fn a_list_that_nobody_came_back_to_is_forgotten() {
        let world = World::new();
        let tools = world.tools(unbounded_channel().0);
        list(&tools, &["find it", "pay it"]);
        sleep(FORGOTTEN - Duration::from_secs(1)).await;
        tools.tick();
        sleep(FORGOTTEN - Duration::from_secs(1)).await;
        assert_eq!(tools.left(), ["pay it"], "since they were last at it");
        sleep(Duration::from_secs(2)).await;
        assert!(tools.left().is_empty());
        tools.begin();
        list(&tools, &["another", "thing"]);
        assert_eq!(shown(&world), Some(("another, thing".into(), 0)));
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
