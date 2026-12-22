//! The tasks as the app and other programs see them.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use freefall_planner::{Ids, Status, Tasks};
use freefall_protocol::brain::RoutinePlan;
use freefall_protocol::{Origin, TaskUpdated, ev};
use serde_json::{Value, json};

use super::wire::Wire;

/// How a task ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    Done,
    /// The model needs an answer from the user, who gives it with a new task.
    Asked,
    Stopped,
}

pub struct Board {
    pub tasks: Rc<Tasks>,
    wire: Rc<Wire>,
    /// Tasks the user asked for in the app. The others are a model's or
    /// another program's, and the app does not remember them.
    by_user: RefCell<Vec<u64>>,
    /// The last ending of each task that ran.
    endings: RefCell<HashMap<u64, Ending>>,
    sent: RefCell<HashMap<u64, TaskUpdated>>,
    current: Cell<Option<u64>>,
}

impl Board {
    pub fn new(ids: Ids, wire: Rc<Wire>) -> Board {
        Board {
            tasks: Rc::new(Tasks::new(ids)),
            wire,
            by_user: RefCell::default(),
            endings: RefCell::default(),
            sent: RefCell::default(),
            current: Cell::new(None),
        }
    }

    /// The task that runs now.
    pub fn current(&self) -> Option<u64> {
        self.current.get()
    }

    /// Note a task for later.
    pub fn add(&self, title: &str) -> u64 {
        let id = self.tasks.add(title, false).id;
        self.publish();
        id
    }

    /// A new task runs from now on.
    pub fn begin(&self, title: &str, origin: Origin) -> u64 {
        let id = self.tasks.add(title, true).id;
        if origin == Origin::User {
            self.by_user.borrow_mut().push(id);
        }
        self.current.set(Some(id));
        id
    }

    /// A task runs again.
    pub fn resume(&self, id: u64) {
        self.tasks.activate(id);
        self.endings.borrow_mut().remove(&id);
        self.current.set(Some(id));
    }

    pub fn note(&self, id: u64, text: &str) {
        self.tasks.note(Some(id), text);
    }

    /// The task that ran has ended. `routine`: its steps, for the user to keep.
    pub fn end(&self, id: u64, how: Ending, routine: Option<RoutinePlan>) {
        self.current.set(None);
        self.finish(id, how);
        if routine.is_some()
            && let Some(update) = self.describe(id)
        {
            self.send(TaskUpdated { routine, ..update });
        }
        self.publish();
    }

    /// The user closes a task, whether it ran or not.
    pub fn close(&self, id: u64, how: Ending) {
        self.finish(id, how);
        self.publish();
    }

    fn finish(&self, id: u64, how: Ending) {
        self.tasks.finish(id);
        self.endings.borrow_mut().insert(id, how);
    }

    pub fn is_by_user(&self, id: u64) -> bool {
        self.by_user.borrow().contains(&id)
    }

    pub fn describe(&self, id: u64) -> Option<TaskUpdated> {
        let task = self.tasks.get(id)?;
        let stopped = self.ending(id) == Some(Ending::Stopped);
        Some(TaskUpdated {
            task_id: id.into(),
            state: if stopped { "stopped" } else { task.status.as_str() }.into(),
            title: task.title,
            notes: Some(self.tasks.notes(id)),
            routine: None,
            origin: Some(if self.is_by_user(id) {
                Origin::User
            } else {
                Origin::Model
            }),
        })
    }

    /// For another program: also how it ended, so a question to the user is
    /// not read as a finished task.
    pub fn report(&self, id: u64) -> Option<Value> {
        let finished = self.tasks.get(id)?.status == Status::Done;
        let outcome = match self.ending(id) {
            Some(Ending::Stopped) => Some("stopped"),
            Some(Ending::Asked) if finished => Some("needs_input"),
            _ if finished => Some("completed"),
            _ => None,
        };
        let mut report = json!(self.describe(id)?);
        report["outcome"] = outcome.into();
        Some(report)
    }

    /// The last tasks, oldest first.
    pub fn reports(&self, n: usize) -> Vec<Value> {
        let tasks = self.tasks.recent(n);
        tasks.iter().filter_map(|task| self.report(task.id)).collect()
    }

    fn ending(&self, id: u64) -> Option<Ending> {
        self.endings.borrow().get(&id).copied()
    }

    /// Tell the app about every task that changed since it last heard of it.
    pub fn publish(&self) {
        for task in self.tasks.recent(usize::MAX) {
            let update = self.describe(task.id).expect("it is on the list");
            if self.sent.borrow().get(&task.id) != Some(&update) {
                self.send(update.clone());
                self.sent.borrow_mut().insert(task.id, update);
            }
        }
    }

    fn send(&self, update: TaskUpdated) {
        self.wire.tell(ev::TASK_UPDATED, &update);
    }

    /// Publish what the model notes while it works.
    pub async fn follow(&self) {
        loop {
            self.tasks.changed().await;
            self.publish();
        }
    }
}

#[cfg(test)]
mod tests {
    use freefall_kernel::SessionClock;
    use futures_util::FutureExt;
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

    use super::*;

    fn board() -> (Board, UnboundedReceiver<String>) {
        let (out, app) = unbounded_channel();
        let wire = Rc::new(Wire::new("s".into(), SessionClock::start(), out));
        (Board::new(Ids::default(), wire), app)
    }

    /// What the app heard: number, state, notes.
    fn heard(app: &mut UnboundedReceiver<String>) -> Vec<(u64, String, usize)> {
        let mut updates = vec![];
        while let Ok(text) = app.try_recv() {
            let event: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(event["type"], "task.updated");
            let task = &event["data"];
            let notes = task["notes"].as_array().unwrap().len();
            updates.push((
                task["task_id"].as_u64().unwrap(),
                task["state"].as_str().unwrap().into(),
                notes,
            ));
        }
        updates
    }

    fn state(id: u64, state: &str, notes: usize) -> (u64, String, usize) {
        (id, state.into(), notes)
    }

    #[tokio::test]
    async fn the_app_hears_of_a_task_only_when_it_changed() {
        let (board, mut app) = board();
        let later = board.add("water the plants");
        let now = board.begin("write the letter", Origin::User);
        assert_eq!(board.current(), Some(now));
        board.publish();
        assert_eq!(
            heard(&mut app),
            [
                state(later, "active", 0),
                state(later, "queued", 0),
                state(now, "active", 0)
            ]
        );
        board.publish();
        board.note(now, "written");
        board.end(now, Ending::Done, None);
        board.publish();
        assert_eq!(heard(&mut app), [state(now, "done", 1)]);
        assert_eq!(board.current(), None);
    }

    #[tokio::test]
    async fn notes_go_out_while_the_task_runs() {
        let (board, mut app) = board();
        let id = board.begin("look it up", Origin::Model);
        assert!(board.follow().now_or_never().is_none());
        board.note(id, "the first result");
        assert!(board.follow().now_or_never().is_none());
        assert_eq!(heard(&mut app), [state(id, "active", 0), state(id, "active", 1)]);
    }

    #[tokio::test]
    async fn a_task_says_who_asked_for_it_and_how_it_ended() {
        let (board, _app) = board();
        let (user, model) = (board.begin("a", Origin::User), board.begin("b", Origin::Model));
        let origin = |id| board.describe(id).unwrap().origin.unwrap();
        assert_eq!((origin(user), origin(model)), (Origin::User, Origin::Model));
        let ended = |id| {
            let report = board.report(id).unwrap();
            (report["state"].clone(), report["outcome"].clone())
        };
        assert_eq!(ended(model), (json!("active"), Value::Null));
        for (how, state, outcome) in [
            (Ending::Done, "done", "completed"),
            (Ending::Asked, "done", "needs_input"),
            (Ending::Stopped, "stopped", "stopped"),
        ] {
            board.resume(model);
            board.end(model, how, None);
            assert_eq!(ended(model), (json!(state), json!(outcome)));
        }
        board.resume(model);
        assert_eq!(ended(model), (json!("active"), Value::Null));
        assert_eq!(board.reports(1).len(), 1);
        assert!(board.report(99).is_none() && board.describe(99).is_none());
    }

    #[tokio::test]
    async fn the_steps_of_a_finished_task_go_out_once() {
        let (board, mut app) = board();
        let id = board.begin("search", Origin::User);
        board.publish();
        heard(&mut app);
        let routine = RoutinePlan {
            request: "search".into(),
            target: "Notes".into(),
            steps: vec![],
        };
        board.end(id, Ending::Done, Some(routine));
        board.publish();
        let first: Value = serde_json::from_str(&app.try_recv().unwrap()).unwrap();
        assert_eq!(first["data"]["routine"]["target"], "Notes");
        let rest = heard(&mut app);
        assert!(rest.len() <= 1, "{rest:?}");
    }
}
