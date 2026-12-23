//! Which tasks of the brain go on. It works at them beside what the user says.

use freefall_protocol::{Origin, TaskUpdated};
use serde_json::Value;

/// By the number that the brain gave each of them in this session.
#[derive(Debug, Default)]
pub struct Tasks(Vec<Value>);

impl Tasks {
    pub fn go_on(&self) -> bool {
        !self.0.is_empty()
    }

    /// True: the user just asked for this one.
    pub fn update(&mut self, task: &TaskUpdated) -> bool {
        let went_on = self.0.contains(&task.task_id);
        self.0.retain(|id| *id != task.task_id);
        if task.state != "active" {
            return false;
        }
        self.0.push(task.task_id.clone());
        !went_on && task.origin == Some(Origin::User)
    }

    /// Their session is over.
    pub fn end(&mut self) {
        self.0.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn news(id: u64, state: &str) -> TaskUpdated {
        TaskUpdated {
            task_id: id.into(),
            state: state.into(),
            title: "open Notes".into(),
            notes: None,
            origin: Some(Origin::User),
        }
    }

    #[test]
    fn it_says_when_the_user_asked_for_one() {
        let mut tasks = Tasks::default();
        assert!(!tasks.update(&news(1, "queued")));
        assert!(tasks.update(&news(1, "active")));
        assert!(!tasks.update(&news(1, "active")), "it runs already");
        assert!(!tasks.update(&news(1, "done")));
        assert!(tasks.update(&news(1, "active")), "once more");
        for origin in [Some(Origin::Model), None] {
            let of_a_model = TaskUpdated {
                origin,
                ..news(2, "active")
            };
            assert!(!tasks.update(&of_a_model));
        }
    }

    #[test]
    fn they_go_on_until_they_are_over_or_their_session_is() {
        let mut tasks = Tasks::default();
        tasks.update(&news(1, "queued"));
        assert!(!tasks.go_on(), "it waits");
        for over in ["done", "stopped"] {
            tasks.update(&news(1, "active"));
            tasks.update(&news(2, "active"));
            tasks.update(&news(1, over));
            assert!(tasks.go_on(), "the other one");
            tasks.update(&news(2, over));
            assert!(!tasks.go_on());
        }
        tasks.update(&news(1, "active"));
        tasks.end();
        assert!(!tasks.go_on());
    }
}
