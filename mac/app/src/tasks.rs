//! What the agent was asked for and what it did, from the newest: the last
//! tasks, kept in a file of the user.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::Arc;

use freefall_kernel::private;
use freefall_protocol::brain::ClockReport;
use freefall_protocol::{Mode, Origin, TaskUpdated};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Of the ended ones.
const KEPT: usize = 200;

/// The parts of a step, in the order they happen.
pub const STAGES: [&str; 6] = ["See", "Send", "Think", "Act", "App", "Check"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Queued,
    Active,
    Done,
    Stopped,
}

impl State {
    pub fn is_over(self) -> bool {
        matches!(self, State::Done | State::Stopped)
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    /// Of the brain, which counts from 1 again in each session. Only the
    /// steps and the tasks of this one have it.
    #[serde(skip)]
    pub command: String,
    pub line: String,
    /// What was done, in words.
    pub text: String,
    pub ok: bool,
    /// How long each of [`STAGES`] took, in milliseconds.
    pub took: [f64; STAGES.len()],
    /// How long of it a question to the user waited, in milliseconds.
    pub asked: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    #[serde(skip)]
    id: Option<Value>,
    pub title: String,
    pub state: State,
    /// In seconds since 1970.
    pub started: f64,
    pub ended: Option<f64>,
    pub mode: Mode,
    pub notes: Vec<String>,
    pub steps: Vec<Step>,
}

/// Whoever shows them has the list as it was when they looked.
#[derive(Debug, Clone, Default)]
pub struct Tasks(Arc<Vec<Task>>);

impl Tasks {
    pub fn new(all: Arc<Vec<Task>>) -> Tasks {
        Tasks(all)
    }

    pub fn load(file: &Path) -> Tasks {
        let text = fs::read(file).unwrap_or_default();
        let mut tasks = Tasks(Arc::new(serde_json::from_slice(&text).unwrap_or_default()));
        tasks.new_session();
        tasks
    }

    pub fn save(&self, file: &Path) -> io::Result<()> {
        private::replace(file, &serde_json::to_vec(&*self.0)?)
    }

    pub fn all(&self) -> Arc<Vec<Task>> {
        self.0.clone()
    }

    pub fn active(&self) -> Option<&Task> {
        self.0.iter().find(|task| task.state == State::Active)
    }

    /// Only what still goes on stays.
    pub fn forget(&mut self) {
        Arc::make_mut(&mut self.0).retain(|task| !task.state.is_over());
    }

    /// The brain knows nothing of the ones there are: they are over, and its
    /// next number 1 is another task.
    pub fn new_session(&mut self) {
        for task in Arc::make_mut(&mut self.0) {
            task.id = None;
            for step in &mut task.steps {
                step.command.clear();
            }
            if !task.state.is_over() {
                task.state = State::Stopped;
            }
        }
    }

    /// True: the user just asked for this one.
    pub fn update(&mut self, news: TaskUpdated, mode: Mode, now: f64) -> bool {
        let Ok(state) = serde_json::from_value::<State>(news.state.into()) else {
            return false;
        };
        let tasks = Arc::make_mut(&mut self.0);
        let id = Some(news.task_id);
        let place = tasks.iter().position(|task| task.id == id).unwrap_or_else(|| {
            let new = Task {
                id,
                title: String::new(),
                state: State::Queued,
                started: now,
                ended: None,
                mode,
                notes: vec![],
                steps: vec![],
            };
            tasks.insert(0, new);
            0
        });
        let task = &mut tasks[place];
        let begins = state == State::Active && task.state != State::Active;
        task.title = news.title;
        task.notes = news.notes.unwrap_or(std::mem::take(&mut task.notes));
        task.ended = state.is_over().then(|| task.ended.unwrap_or(now));
        task.state = state;
        let mut over = 0;
        tasks.retain(|task| {
            over += usize::from(task.state.is_over());
            !task.state.is_over() || over <= KEPT
        });
        begins && news.origin == Some(Origin::User)
    }

    /// The agent did something for the task that runs.
    pub fn did(&mut self, step: Step) {
        let tasks = Arc::make_mut(&mut self.0);
        if let Some(task) = tasks.iter_mut().find(|task| task.state == State::Active) {
            task.steps.push(step);
        }
    }

    /// How long a step took, which the brain knows only after it.
    pub fn took(&mut self, report: &ClockReport) {
        let mut steps = Arc::make_mut(&mut self.0).iter_mut().flat_map(|task| &mut task.steps);
        if let Some(step) = steps.find(|step| step.command == report.cmd_id) {
            let parts = [report.obs, report.net, report.inf, report.disp, report.app, report.fb];
            step.took = parts.map(Option::unwrap_or_default);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn news(id: u64, state: &str, title: &str) -> TaskUpdated {
        TaskUpdated {
            task_id: id.into(),
            state: state.into(),
            title: title.into(),
            notes: None,
            routine: None,
            origin: Some(Origin::User),
        }
    }

    fn step(command: &str, line: &str) -> Step {
        Step {
            command: command.into(),
            line: line.into(),
            ok: true,
            ..Step::default()
        }
    }

    fn update(tasks: &mut Tasks, id: u64, state: &str, title: &str, now: f64) -> bool {
        tasks.update(news(id, state, title), Mode::Background, now)
    }

    fn lines(task: &Task) -> Vec<&str> {
        task.steps.iter().map(|step| step.line.as_str()).collect()
    }

    #[test]
    fn the_same_number_in_another_session_is_another_task() {
        let mut tasks = Tasks::default();
        update(&mut tasks, 1, "active", "open Notes", 1000.0);
        tasks.did(step("c1", "open \"Notes\""));
        update(&mut tasks, 1, "done", "open Notes", 1005.0);
        tasks.new_session();
        tasks.update(news(1, "active", "tidy up"), Mode::Drive, 2000.0);
        tasks.did(step("c1", "click 10 10"));
        tasks.took(&ClockReport {
            cmd_id: "c1".into(),
            obs: Some(1.0),
            net: None,
            inf: Some(3.0),
            line: Some(9.0),
            disp: Some(4.0),
            app: None,
            fb: Some(6.0),
        });
        let all = tasks.all();
        let [new, old] = &all[..] else { panic!("{all:?}") };
        assert_eq!(
            (&*old.title, old.state, old.mode),
            ("open Notes", State::Done, Mode::Background)
        );
        assert_eq!((old.started, old.ended), (1000.0, Some(1005.0)));
        assert_eq!((lines(old), old.steps[0].took), (vec!["open \"Notes\""], [0.0; 6]));
        assert_eq!(
            (&*new.title, new.state, new.mode),
            ("tidy up", State::Active, Mode::Drive)
        );
        assert_eq!((new.started, new.ended), (2000.0, None));
        assert_eq!(
            (lines(new), new.steps[0].took),
            (vec!["click 10 10"], [1.0, 0.0, 3.0, 4.0, 0.0, 6.0])
        );
    }

    #[test]
    fn come_back_with_nothing_still_running() {
        let home = tempfile::tempdir().unwrap();
        let file = home.path().join("tasks.json");
        let mut tasks = Tasks::default();
        update(&mut tasks, 1, "done", "over", 1.0);
        update(&mut tasks, 2, "active", "cut short", 2.0);
        tasks.did(step("c1", "click 1 2"));
        tasks.save(&file).unwrap();
        let mut back = Tasks::load(&file);
        assert_eq!(back.active(), None);
        let states: Vec<_> = back.all().iter().map(|task| (task.title.clone(), task.state)).collect();
        assert_eq!(
            states,
            [("cut short".into(), State::Stopped), ("over".into(), State::Done)]
        );
        update(&mut back, 2, "active", "new", 3.0);
        assert_eq!(back.all().len(), 3);
        assert!(Tasks::load(&home.path().join("none")).all().is_empty());
    }

    #[test]
    fn the_oldest_that_are_over_make_room() {
        let mut tasks = Tasks::default();
        update(&mut tasks, 1, "queued", "waits", 0.0);
        for id in 2..=250 {
            update(&mut tasks, id, "done", &format!("task {id}"), id as f64);
        }
        let all = tasks.all();
        assert_eq!(all.len(), KEPT + 1);
        assert_eq!(all[0].title, "task 250");
        assert_eq!((&*all[KEPT - 1].title, &*all[KEPT].title), ("task 51", "waits"));
    }

    #[test]
    fn it_says_when_the_user_asked_for_one() {
        let mut tasks = Tasks::default();
        assert!(!update(&mut tasks, 1, "queued", "later", 0.0));
        assert!(update(&mut tasks, 1, "active", "later", 1.0));
        assert!(
            !update(&mut tasks, 1, "active", "later, with a note", 2.0),
            "it runs already"
        );
        update(&mut tasks, 1, "done", "later", 3.0);
        assert!(update(&mut tasks, 1, "active", "later", 4.0), "once more");
        assert_eq!(tasks.active().unwrap().ended, None);
        for origin in [Some(Origin::Model), None] {
            let of_a_model = TaskUpdated {
                origin,
                ..news(2, "active", "its idea")
            };
            assert!(!tasks.update(of_a_model, Mode::Background, 5.0));
        }
    }

    #[test]
    fn notes_stay_until_there_are_others() {
        let mut tasks = Tasks::default();
        let with = |notes: Option<&str>| TaskUpdated {
            notes: notes.map(|note| vec![note.into()]),
            ..news(1, "active", "a task")
        };
        for (sent, kept) in [(Some("one"), "one"), (None, "one"), (Some("two"), "two")] {
            tasks.update(with(sent), Mode::Background, 0.0);
            assert_eq!(tasks.active().unwrap().notes, [kept]);
        }
    }

    #[test]
    fn a_step_without_a_task_and_a_state_nobody_knows_change_nothing() {
        let mut tasks = Tasks::default();
        tasks.did(step("c1", "click 1 2"));
        update(&mut tasks, 1, "paused", "from tomorrow", 0.0);
        assert!(tasks.all().is_empty());
    }
}
