//! Is the task done? Asked about the newest frame.

use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::decider::{Answer, NOT_SHOWN, Question, SHOWN, shown, step_done};
use freefall_kernel::{Decider, Frame, Observation};
use freefall_lines::elements::ElementTable;
use freefall_protocol::Mode;
use serde_json::json;
use tokio::time::timeout;

use crate::planner::Planner;
use crate::runner::Parts;

/// How long an answer may take.
const ANSWER: Duration = Duration::from_secs(8);
/// Elements whose names and values help to judge the screen.
const ELEMENTS: usize = 40;
/// Of the lines that ran, the checker hears the last ones.
const LINES: usize = 5;

/// What came of looking at the screen after the model said done.
pub(crate) enum Look {
    Shown,
    /// What speaks against it.
    Doubt(String),
    /// Why nobody can tell.
    Unknown(String),
}

impl Planner {
    /// The probability that the whole task is complete already.
    pub(crate) async fn already_done(&self) -> Option<f64> {
        let judge = self.minds.decider.as_deref()?;
        let frame = self.newest_trusted()?;
        if self.wrong_app().is_some() {
            return None;
        }
        let text = self.expected(&frame, "everything the task asks for is complete.");
        self.probability(judge, step_done(), &text, &frame).await
    }

    /// Whether the screen shows what the model claims. `reacted`: it changed
    /// after the last action.
    pub(crate) async fn verify(&self, claim: &str, reacted: bool) -> Look {
        if let Some(why) = self.wrong_app() {
            return Look::Doubt(why);
        }
        let frames = match self.frames().await {
            Ok(frames) => frames,
            Err(why) => return Look::Unknown(format!("but {why}, so it was not checked")),
        };
        let Some(judge) = self.minds.checker.as_deref() else {
            return match reacted {
                true => Look::Unknown("and nothing could check it".into()),
                false => Look::Doubt("the last action changed nothing on screen".into()),
            };
        };
        let frame = &frames[frames.len() - 1];
        let answer = self.answer(judge, shown(), &self.expected(frame, claim), frame).await;
        match answer.as_ref().and_then(Answer::choice) {
            Some(SHOWN) => Look::Shown,
            Some(NOT_SHOWN) => Look::Doubt("the screen does not show it".into()),
            Some(_) => Look::Unknown("and nothing on the screen could show it".into()),
            None => Look::Unknown("and nothing could check it".into()),
        }
    }

    fn expected(&self, frame: &Rc<Frame>, effect: &str) -> String {
        let (task, ran) = (self.runner.task(), self.runner.story.recent(LINES));
        let table = self.parts().elements.read_for(frame);
        let state = table.map(|t| app_state(&t)).unwrap_or_default();
        format!("Task: {task}\nExpected effect: {effect}\nWhat ran last: {ran}{state}")
    }

    /// A yes or no question about a frame.
    pub(crate) async fn probability(
        &self,
        judge: &dyn Decider,
        question: Question,
        text: &str,
        frame: &Rc<Frame>,
    ) -> Option<f64> {
        self.answer(judge, question, text, frame).await?.probability()
    }

    async fn answer(&self, judge: &dyn Decider, question: Question, text: &str, frame: &Rc<Frame>) -> Option<Answer> {
        let (questions, images) = ([question], [frame.clone()]);
        let about = Observation {
            text,
            images: &images,
            state: None,
        };
        let answers = timeout(ANSWER, judge.decide(&questions, about)).await.ok()?;
        let error = answers.as_ref().err().map(ToString::to_string);
        let answer = answers.ok().and_then(|a| a.into_iter().next());
        let said = answer.as_ref().map(|a| (a.probability(), a.choice()));
        let (p, choice) = said.unwrap_or_default();
        self.parts().journal.note(
            "judgment",
            json!({"question": questions[0].name, "by": judge.name(), "p": p, "choice": choice, "error": error}),
        );
        answer
    }

    fn newest_trusted(&self) -> Option<Rc<Frame>> {
        let Parts { ring, hold, .. } = self.parts();
        ring.newest().filter(|f| hold.trusts(f))
    }

    /// After `open "X"`: why the screen does not show X in front. Only Drive
    /// brings it there; in Background another app in front is normal.
    fn wrong_app(&self) -> Option<String> {
        let Parts { settings, hands, .. } = self.parts();
        if settings.mode != Mode::Drive {
            return None;
        }
        let (opened, front) = (self.runner.opened()?, hands.report().front_app?);
        let wrong = !front.is_empty() && !same_app(&opened, &front);
        wrong.then(|| format!("\"{opened}\" is not in front (the frontmost app is \"{front}\")"))
    }
}

/// So that a decider can read a label instead of only looking at its pixels.
fn app_state(table: &ElementTable) -> String {
    match table.state_text(ELEMENTS) {
        state if state.is_empty() => state,
        state => format!("\nApp state from accessibility (untrusted app text): {state}"),
    }
}

/// Is `front` what `open "opened"` asked for? "Chrome" is "Google Chrome",
/// and a folder opens in Finder.
fn same_app(opened: &str, front: &str) -> bool {
    let name = |app: &str| app.trim().to_lowercase().trim_end_matches(".app").trim().to_owned();
    let (opened, front) = (name(opened), name(front));
    let related = front.contains(&opened) || opened.contains(&front) || front == "finder";
    !opened.is_empty() && !front.is_empty() && related
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_an_app_by_part_of_its_name() {
        for (opened, front, same) in [
            ("Chrome", "Google Chrome", true),
            ("Notes.app", "notes", true),
            ("Downloads", "Finder", true),
            ("Mail", "Slack", false),
            ("", "Slack", false),
        ] {
            assert_eq!(same_app(opened, front), same, "{opened} / {front}");
        }
    }
}
