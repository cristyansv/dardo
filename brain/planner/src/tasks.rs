//! The user's requests in this session, and the notes the model takes.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use tokio::sync::Notify;

/// Notes a prompt shows at most.
const NOTES_SHOWN: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Active,
    Queued,
    Done,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Active => "active",
            Status::Queued => "queued",
            Status::Done => "done",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    pub id: u64,
    pub title: String,
    pub status: Status,
}

/// Where task ids come from. One counter serves every session of a brain, so
/// a caller still asking about an id from before a reconnect hears that it is
/// unknown, and never about a newer task.
pub type Ids = Rc<Cell<u64>>;

#[derive(Default)]
pub struct Tasks {
    ids: Ids,
    tasks: RefCell<Vec<Task>>,
    /// The task a note belongs to, if any, and its text.
    notes: RefCell<Vec<(Option<u64>, String)>>,
    news: Notify,
}

impl Tasks {
    pub fn new(ids: Ids) -> Tasks {
        Tasks {
            ids,
            ..Tasks::default()
        }
    }

    /// Add a task, active when nothing else is or when `activate` says so.
    pub fn add(&self, title: &str, activate: bool) -> Task {
        let id = self.ids.get() + 1;
        self.ids.set(id);
        let status = if activate || self.active().is_none() {
            Status::Active
        } else {
            Status::Queued
        };
        if status == Status::Active {
            self.queue_active();
        }
        let task = Task {
            id,
            title: title.to_owned(),
            status,
        };
        self.tasks.borrow_mut().push(task.clone());
        self.news.notify_one();
        task
    }

    /// Returns once something changed since the last time. For one listener.
    pub async fn changed(&self) {
        self.news.notified().await;
    }

    fn queue_active(&self) {
        for task in self
            .tasks
            .borrow_mut()
            .iter_mut()
            .filter(|t| t.status == Status::Active)
        {
            task.status = Status::Queued;
        }
    }

    /// False when there is no such task.
    pub fn activate(&self, id: u64) -> bool {
        if self.get(id).is_none() {
            return false;
        }
        self.queue_active();
        self.set(id, Status::Active)
    }

    pub fn finish(&self, id: u64) -> bool {
        self.set(id, Status::Done)
    }

    fn set(&self, id: u64, status: Status) -> bool {
        let mut tasks = self.tasks.borrow_mut();
        let task = tasks.iter_mut().find(|t| t.id == id);
        self.news.notify_one();
        task.map(|t| t.status = status).is_some()
    }

    pub fn get(&self, id: u64) -> Option<Task> {
        self.tasks.borrow().iter().find(|t| t.id == id).cloned()
    }

    pub fn active(&self) -> Option<Task> {
        self.tasks.borrow().iter().find(|t| t.status == Status::Active).cloned()
    }

    /// The last `n` tasks, oldest first.
    pub fn recent(&self, n: usize) -> Vec<Task> {
        let tasks = self.tasks.borrow();
        tasks[tasks.len().saturating_sub(n)..].to_vec()
    }

    /// A note keeps the task it was written for, or none.
    pub fn note(&self, task: Option<u64>, text: &str) {
        self.notes.borrow_mut().push((task, text.to_owned()));
        self.news.notify_one();
    }

    /// The last notes of a task, oldest first.
    pub fn notes(&self, task: u64) -> Vec<String> {
        let notes = self.notes.borrow();
        let mut last: Vec<_> = notes
            .iter()
            .rev()
            .filter(|(t, _)| *t == Some(task))
            .take(NOTES_SHOWN)
            .map(|(_, n)| n.clone())
            .collect();
        last.reverse();
        last
    }

    /// Every note after the first `n`, with its task.
    pub fn notes_after(&self, n: usize) -> Vec<(Option<u64>, String)> {
        self.notes.borrow().get(n..).unwrap_or_default().to_vec()
    }

    /// What is open, one per line, for the prompt.
    pub fn summary(&self) -> String {
        let tasks = self.tasks.borrow();
        let open = tasks.iter().filter(|t| t.status != Status::Done);
        open.map(|t| format!("#{} [{}] {}", t.id, t.status.as_str(), t.title))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt;

    use super::*;

    #[test]
    fn one_task_is_active_at_a_time() {
        let tasks = Tasks::default();
        assert_eq!(tasks.add("first", false).status, Status::Active);
        assert_eq!(tasks.add("second", false).status, Status::Queued);
        assert_eq!(tasks.add("third", true).status, Status::Active);
        assert_eq!(
            tasks.summary(),
            "#1 [queued] first\n#2 [queued] second\n#3 [active] third"
        );
        assert!(tasks.activate(1) && !tasks.activate(9));
        assert_eq!(tasks.active().unwrap().id, 1);
        assert!(tasks.finish(1) && !tasks.finish(9));
        assert_eq!((tasks.active(), tasks.recent(2).len()), (None, 2));
        assert_eq!(tasks.summary(), "#2 [queued] second\n#3 [queued] third");
    }

    #[test]
    fn ids_are_never_reused_across_sessions() {
        let ids = Ids::default();
        assert_eq!(Tasks::new(ids.clone()).add("a", false).id, 1);
        assert_eq!(Tasks::new(ids).add("b", false).id, 2);
    }

    #[tokio::test]
    async fn tells_its_listener_of_every_change() {
        let tasks = Tasks::default();
        assert!(tasks.changed().now_or_never().is_none());
        for change in [
            |t: &Tasks| drop(t.add("a", true)),
            |t: &Tasks| t.note(Some(1), "found it"),
            |t: &Tasks| assert!(t.finish(1)),
            |t: &Tasks| assert!(t.activate(1)),
        ] {
            change(&tasks);
            assert!(tasks.changed().now_or_never().is_some());
            assert!(tasks.changed().now_or_never().is_none());
        }
    }

    #[test]
    fn notes_stay_with_their_task() {
        let tasks = Tasks::default();
        for i in 0..12 {
            tasks.note(Some(1), &i.to_string());
        }
        tasks.note(None, "nobody's");
        assert_eq!(tasks.notes(1), (2..12).map(|i| i.to_string()).collect::<Vec<_>>());
        assert!(tasks.notes(2).is_empty());
        assert_eq!(tasks.notes_after(12), [(None, "nobody's".into())]);
    }
}
