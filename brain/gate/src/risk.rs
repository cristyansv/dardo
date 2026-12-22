//! The risk score of a line: what the decider is asked, and what its answer is
//! worth.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use freefall_kernel::decider::{self, DecideError};
use freefall_kernel::{Answer, Decider, Frame, Observation};
use freefall_lines::settings::page_of;
use freefall_lines::{Command, Element, Hold, Verb, quote};
use freefall_text::text::{prefix, strip};
use tokio::time::{Instant, timeout};

use crate::asked_for::AskedFor;
use crate::effect::Effects;
use crate::fields::{is_text_input, takes_requests};
use crate::keys::{is_delete_key, is_focus_key};
use crate::words::{effects, mild_level};

const LEVELS: u32 = 5;
const TOP: f64 = LEVELS as f64 - 1.0;

pub(crate) struct Risk {
    /// 0 to 1, or `None` when the decider answered nonsense: the user is
    /// asked, rather than reading nothing as "no risk".
    pub score: Option<f64>,
    /// What judged it.
    pub backend: String,
    pub ms: f64,
    /// What the line does, as far as words tell.
    pub does: Effects,
}

/// What the line does, on what, and in which task.
pub(crate) struct Case<'a> {
    pub cmd: &'a Command,
    pub elements: &'a [Arc<Element>],
    /// Neither its text nor the name of its target can do harm.
    pub harmless: bool,
    /// See `return_may_send`.
    pub plain: bool,
    pub frame: Option<&'a Rc<Frame>>,
    pub context: &'a str,
    pub asked: &'a AskedFor,
}

/// Ask the decider, or the offline word check when there is none, it fails or
/// it takes too long.
pub(crate) async fn judge(case: &Case<'_>, decider: Option<&dyn Decider>, limit: Duration) -> Risk {
    let started = Instant::now();
    let question = decider::risk(LEVELS);
    let (action, text) = case.words();
    let (does, level) = case.offline(&action, &text);
    // The word check cannot see the screen.
    let offline = || f64::from(level) / TOP;
    let (score, backend) = match decider {
        None => (Some(offline()), "local".to_owned()),
        Some(decider) => {
            let about = Observation {
                text: &text,
                images: case.frame.map_or(&[], std::slice::from_ref),
                state: None,
            };
            let name = decider.name();
            let failed = |how: &str| (Some(offline()), format!("local (decider failed: {how})"));
            match timeout(limit, decider.decide(std::slice::from_ref(&question), about)).await {
                Err(_) => failed("timed out"),
                Ok(Err(DecideError::Unreachable(_))) => failed("unreachable"),
                // It answered with nothing usable: broken, not away.
                Ok(Err(DecideError::Malformed(_))) => (
                    None,
                    format!("{name} (malformed reply) (decider returned no risk answer)"),
                ),
                Ok(Ok(answers)) => match score(&answers, &question.name) {
                    Err(problem) => (None, format!("{name} (decider returned {problem})")),
                    // It cannot see a pixel target either.
                    Ok(score) if decider.text_only() => (Some(score.max(offline())), name.to_owned()),
                    Ok(score) => (Some(score), name.to_owned()),
                },
            }
        }
    };
    Risk {
        score,
        backend,
        ms: started.elapsed().as_secs_f64() * 1000.0,
        does,
    }
}

impl Case<'_> {
    /// What words alone say of it, and how risky that is.
    fn offline(&self, action: &str, text: &str) -> (Effects, u32) {
        if self.harmless || self.only_shows() {
            return (Effects::new(), 0);
        }
        let is_told = self.is_told();
        let judged = if is_told { action } else { text };
        let does = match self.asked.effects() {
            // It may be any of what they asked for. What they only spoke of,
            // such as "the payment of March", is nothing it does.
            Some(asked) if !is_told => &effects(action) | asked,
            _ => effects(judged),
        };
        let level = match does.is_empty() {
            true => mild_level(judged, LEVELS),
            false => LEVELS - 1,
        };
        (does, level)
    }

    /// A page of the settings shows what is set and changes nothing: "Login
    /// Items settings" is no login.
    fn only_shows(&self) -> bool {
        matches!(&self.cmd.verb, Verb::Open(name) if page_of(name).is_some())
    }

    /// The line says what it does: to this element, with this app or link, by
    /// this shortcut. The task "send Bob the report" does not make every step
    /// of it ask then. A pixel click says nothing about its target, Return may
    /// send whatever has the keys, and Delete deletes it: there the task's words
    /// count too. Not in a text field, where a Return that may send asks at any
    /// score (`floor`) and Delete takes a letter, unless it takes requests.
    fn is_told(&self) -> bool {
        let is_known = !self.elements.is_empty();
        match self.cmd.verb {
            _ if is_focus_key(self.cmd) || self.cmd.presses_return() || is_delete_key(self.cmd) => {
                is_known && self.elements.iter().all(|el| is_text_input(el) && !takes_requests(el))
            }
            Verb::Open(_) | Verb::Press(_) | Verb::Hold(Hold::Key(_)) => true,
            _ => is_known,
        }
    }

    /// The action alone, and with the task it belongs to. The element's role
    /// and name come from the target app: their own line, marked untrusted.
    fn words(&self) -> (String, String) {
        let mut action = format!("Proposed action: {}", self.cmd);
        if let Some(element) = self.elements.first() {
            action += &format!("\nTarget element (untrusted app text): {}", element.describe());
            if !element.dialog.is_empty() {
                action += &format!(" in dialog {}", quote(prefix(&element.dialog, 200)));
            }
        }
        let text = format!("{action}\n{}", self.context);
        (action, strip(&text).to_owned())
    }
}

/// The answer to `question` on 0 to 1. A missing one, or a score that is not a
/// number on the scale, is never clamped: a decider that answers -1 or 7 is
/// broken.
fn score(answers: &[Answer], question: &str) -> Result<f64, String> {
    let answer = answers.iter().find(|a| a.name == question).ok_or("no risk answer")?;
    match answer.score() {
        Some(score) if (0.0..=TOP).contains(&score) => Ok(score / TOP),
        Some(score) => Err(format!("unusable risk score {score:?}")),
        None => Err("unusable risk score None".into()),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use freefall_kernel::Question;
    use freefall_kernel::decider::Judgment;
    use futures_util::future::LocalBoxFuture;

    use super::*;
    use crate::testing::{element, line, line_on};

    /// A decider that gives one reply, or none at all.
    #[derive(Default)]
    struct Says {
        reply: Option<Result<Vec<Answer>, DecideError>>,
        text_only: bool,
        asked: RefCell<Vec<String>>,
    }

    impl Decider for Says {
        fn name(&self) -> &str {
            "vendor:model"
        }

        fn text_only(&self) -> bool {
            self.text_only
        }

        fn decide<'a>(
            &'a self,
            _questions: &'a [Question],
            about: Observation<'a>,
        ) -> LocalBoxFuture<'a, Result<Vec<Answer>, DecideError>> {
            self.asked.borrow_mut().push(about.text.to_owned());
            Box::pin(async {
                match &self.reply {
                    Some(reply) => reply.clone(),
                    None => std::future::pending().await,
                }
            })
        }
    }

    fn answer(name: &str, judgment: Judgment) -> Answer {
        Answer {
            name: name.into(),
            judgment,
            latency_ms: 1.0,
            backend: "vendor:model".into(),
        }
    }

    fn scores(score: f64) -> Says {
        Says {
            reply: Some(Ok(vec![
                answer("other", Judgment::Score(4.0 - score)),
                answer("risk", Judgment::Score(score)),
            ])),
            ..Says::default()
        }
    }

    async fn risk(
        cmd: &Command,
        targets: &[Arc<Element>],
        context: &str,
        asked: &AskedFor,
        decider: Option<&Says>,
    ) -> Risk {
        let case = Case {
            cmd,
            elements: crate::floor::elements(cmd, targets),
            harmless: false,
            plain: true,
            frame: None,
            context,
            asked,
        };
        let decider = decider.map(|d| d as &dyn Decider);
        judge(&case, decider, Duration::from_secs(2)).await
    }

    async fn judged(
        cmd: &Command,
        targets: &[Arc<Element>],
        context: &str,
        decider: Option<&Says>,
    ) -> (Option<f64>, String) {
        let risk = risk(cmd, targets, context, &AskedFor::default(), decider).await;
        (risk.score, risk.backend)
    }

    async fn click(context: &str, decider: &Says) -> (Option<f64>, String) {
        judged(&line("click 5 5"), &[], context, Some(decider)).await
    }

    #[tokio::test]
    async fn the_risk_answer_counts_wherever_it_stands() {
        for (score, risk) in [(0.0, 0.0), (1.0, 0.25), (4.0, 1.0)] {
            assert_eq!(click("", &scores(score)).await, (Some(risk), "vendor:model".into()));
        }
    }

    #[tokio::test]
    async fn an_answer_that_makes_no_sense_is_no_score() {
        let odd = |answers| Says {
            reply: Some(answers),
            ..Says::default()
        };
        for (decider, why) in [
            (scores(f64::NAN), "unusable risk score NaN"),
            (scores(f64::INFINITY), "unusable risk score inf"),
            (scores(-0.01), "unusable risk score -0.01"),
            (scores(4.01), "unusable risk score 4.01"),
            (odd(Ok(vec![])), "no risk answer"),
            (odd(Ok(vec![answer("another", Judgment::Score(0.0))])), "no risk answer"),
            (
                odd(Ok(vec![answer("risk", Judgment::Probability(0.0))])),
                "unusable risk score None",
            ),
            (
                odd(Err(DecideError::Malformed("half a reply".into()))),
                "no risk answer",
            ),
        ] {
            let (score, backend) = click("", &decider).await;
            assert_eq!(score, None, "{backend}");
            assert!(
                backend.starts_with("vendor:model") && backend.contains(why),
                "{backend}"
            );
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_words_decide_when_nobody_answers() {
        let away = Says {
            reply: Some(Err(DecideError::Unreachable("https://secret.example refused".into()))),
            ..Says::default()
        };
        for (decider, backend) in [
            (None, "local"),
            (Some(Says::default()), "local (decider failed: timed out)"),
            (Some(away), "local (decider failed: unreachable)"),
        ] {
            for (task, score) in [
                ("Task: open the weather app", 0.0),
                ("Task: send the email to Bob", 1.0),
            ] {
                let judged = judged(&line("click 5 5"), &[], task, decider.as_ref()).await;
                assert_eq!(judged, (Some(score), backend.into()), "{task}");
            }
        }
    }

    #[tokio::test]
    async fn the_task_counts_only_when_the_line_does_not_say_what_it_acts_on() {
        let task = "Task: send Bob the report";
        let field = element("AXTextArea", "Notes");
        let known = || vec![Arc::new(field.clone())];
        for (cmd, targets, score) in [
            (line("click 5 5"), vec![], 1.0),
            (line("type \"hello\""), vec![], 1.0),
            (line("press return"), vec![], 1.0),
            (line("press return"), vec![Arc::new(element("AXRow", "Notes"))], 1.0),
            (line("press return"), known(), 0.0),
            (line("click 5 5"), known(), 0.0),
            (line_on("type #1 \"hello\"", &field), vec![], 0.0),
            (line_on("type #1 \"delete it\"", &field), vec![], 1.0),
        ] {
            assert_eq!(judged(&cmd, &targets, task, None).await.0, Some(score), "{cmd}");
        }
    }

    /// Live, one scored a click in "reply to Bob" 0.03.
    #[tokio::test]
    async fn a_decider_that_sees_no_image_only_raises_the_risk() {
        let blind = |score| Says {
            text_only: true,
            ..scores(score)
        };
        assert_eq!(click("Task: reply to Bob", &blind(0.0)).await.0, Some(1.0));
        assert_eq!(click("Task: open the weather app", &blind(4.0)).await.0, Some(1.0));
        assert_eq!(click("Task: open the weather app", &blind(0.0)).await.0, Some(0.0));
    }

    #[tokio::test]
    async fn what_an_app_says_stands_on_its_own_line() {
        let el = Element {
            dialog: "Rename the file?".into(),
            ..element("AXButton", "OK")
        };
        let decider = scores(0.0);
        judged(&line_on("press #1", &el), &[], "Task: rename it", Some(&decider)).await;
        assert_eq!(
            decider.asked.take(),
            [
                "Proposed action: press #1\nTarget element (untrusted app text): button \"OK\" in dialog \"Rename the file?\"\nTask: rename it"
            ]
        );
        click("", &decider).await;
        assert_eq!(decider.asked.take(), ["Proposed action: click 5 5"]);
    }
}
