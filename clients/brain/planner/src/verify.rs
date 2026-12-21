//! Is the task done? Asked about the newest frame.

use std::rc::Rc;
use std::time::Duration;

use freefall_kernel::decider::{Question, step_done};
use freefall_kernel::{Frame, Observation};
use freefall_lines::elements::ElementTable;
use freefall_protocol::Mode;
use serde_json::json;
use tokio::time::timeout;

use crate::planner::{Doubt, Planner};
use crate::runner::Parts;

/// How long an answer may take.
const ANSWER: Duration = Duration::from_secs(8);
/// Below this the model's `done` is not believed.
const DONE: f64 = 0.5;
/// Elements whose names and values help to judge the screen.
const ELEMENTS: usize = 40;

impl Planner {
    /// The probability that the whole task is complete already.
    pub(crate) async fn already_done(&self) -> Option<f64> {
        let frame = self.newest_trusted()?;
        if self.wrong_app().is_some() {
            return None;
        }
        self.done_on(&frame, "everything the task asks for is complete.").await
    }

    /// Whether the screen shows what the model claims, or what speaks against
    /// it. An error when nobody can tell.
    pub(crate) async fn verify(&self, claim: &str) -> Result<Option<Doubt>, String> {
        if let Some(why) = self.wrong_app() {
            let news = format!("You wrote done, but {why}. Check the screen and continue, or say what went wrong.");
            return Ok(Some(Doubt {
                news,
                why: format!("the model said done, but {why}"),
            }));
        }
        let frames = self
            .frames()
            .await
            .map_err(|why| format!("the model said done, but {why}, so it was not checked"))?;
        let Some(p) = self.done_on(&frames[frames.len() - 1], claim).await else {
            return Err("the model said done, and nothing could check it".into());
        };
        Ok((p < DONE).then(|| Doubt {
            news: format!("Verifier thinks the task is not done yet (p={p:.2}). Check the screen and continue."),
            why: format!("the model said done, but the screen does not show it (p={p:.2})"),
        }))
    }

    async fn done_on(&self, frame: &Rc<Frame>, effect: &str) -> Option<f64> {
        let table = self.parts().elements.read_for(frame);
        let state = table.map(|t| app_state(&t)).unwrap_or_default();
        let text = format!("Task: {}\nExpected effect: {effect}{state}", self.runner.task());
        self.probability(step_done(), &text, frame).await
    }

    /// A yes or no question about a frame, answered as a probability.
    pub(crate) async fn probability(&self, question: Question, text: &str, frame: &Rc<Frame>) -> Option<f64> {
        let decider = self.decider.as_ref()?;
        let (questions, images) = ([question], [frame.clone()]);
        let about = Observation {
            text,
            images: &images,
            state: None,
        };
        let answers = timeout(ANSWER, decider.decide(&questions, about)).await.ok()?;
        let p = answers.as_ref().ok().and_then(|a| a.first()?.probability());
        let error = answers.as_ref().err().map(ToString::to_string);
        self.parts().journal.note(
            "judgment",
            json!({"question": questions[0].name, "by": decider.name(), "p": p, "error": error}),
        );
        p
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
