//! What the user can paste into an issue, so that "it does not work" arrives
//! with evidence. Never a key, what they asked for, or what was on the screen.

use std::fmt::Write;

use freefall_app::View;
use freefall_data::Lack;
use freefall_kernel::redact::redact;

/// Of the last problem. The rest of a longer one is no evidence any more.
const LONGEST: usize = 300;

/// This Mac, as it calls itself.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Machine {
    pub system: String,
    pub model: String,
    /// The folder of the user, whose name is in it.
    pub home: String,
}

pub fn text(view: &View, machine: &Machine) -> String {
    let mut text = String::from("Freefall report (no keys, no requests, nothing from the screen)\n\n");
    let mut line = |line: String| writeln!(text, "{line}").expect("a string takes everything");
    let settings = &view.settings;
    let sees = match settings.only_app {
        Some(_) => "one app",
        None => "the whole screen",
    };
    line(format!("App: {}", env!("CARGO_PKG_VERSION")));
    line(format!("macOS: {}", machine.system));
    line(format!("Mac: {}", machine.model));
    line(format!("Mode: {}, sees {sees}", settings.mode.as_str()));
    line(format!("Model: {}, {}", view.model, key(view)));
    for lack in Lack::ALL {
        let is_on = if view.lacks.contains(&lack) { "off" } else { "on" };
        line(format!("{}: {is_on}", lack.name()));
    }
    if let Some(task) = view.tasks.first() {
        let state = format!("{:?}", task.state).to_lowercase();
        let steps = task.steps.len();
        let s = if steps == 1 { "" } else { "s" };
        let seconds = task.ended.map(|ended| format!(", {:.1} s", ended - task.started));
        line(format!(
            "Last task: {state}, {}, {steps} step{s}{}",
            task.mode.as_str(),
            seconds.unwrap_or_default()
        ));
    }
    let failed = view.card.as_ref().filter(|card| card.is_problem).map(|card| &card.text);
    let problem = failed.or(view.problem.as_ref().map(|problem| &problem.notice.full));
    if let Some(problem) = problem {
        line(format!("Last problem: {}", clean(problem, &machine.home)));
    }
    text
}

/// Whether the model has its key, and never which it is.
fn key(view: &View) -> &'static str {
    let vendor = view.model.split(':').next();
    let provider = view.providers.iter().find(|provider| Some(&*provider.vendor) == vendor);
    match provider.map(|provider| &provider.key) {
        None => "key unknown",
        Some(None) => "no key needed",
        Some(Some(name)) if view.keys.contains(name) => "key saved",
        Some(Some(_)) => "key missing",
    }
}

fn clean(line: &str, home: &str) -> String {
    let mut line = redact(line);
    if !home.is_empty() {
        line = line.replace(home, "~");
    }
    without_quotes(&line).chars().take(LONGEST).collect()
}

/// Between quotes is what somebody wrote. One that never closes goes on to
/// the end.
fn without_quotes(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line.chars();
    while let Some(quote) = rest.next() {
        let is_word = out.ends_with(|before: char| !before.is_whitespace() && !"([=:".contains(before));
        let end = match quote {
            '"' => '"',
            '“' => '”',
            // Not the one in "didn't".
            '\'' if !is_word => '\'',
            other => {
                out.push(other);
                continue;
            }
        };
        out.extend([quote, '…', end]);
        while let Some(inside) = rest.next().filter(|inside| *inside != end) {
            if inside == '\\' {
                rest.next();
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_app::{Card, Fix, Notice, Problem, Provider, Settings};
    use freefall_data::Lack;

    use super::*;
    use crate::testing::samples::{NOW, step, task};

    fn machine() -> Machine {
        Machine {
            system: "Version 27.0 (Build 26A123)".into(),
            model: "Mac16,1".into(),
            home: "/Users/dana".into(),
        }
    }

    fn openai(key: Option<&str>) -> View {
        View {
            model: "openai:gpt-6-luna".into(),
            providers: vec![Provider {
                vendor: "openai".into(),
                name: "OpenAI".into(),
                models: vec!["gpt-6-luna".into()],
                key: key.map(str::to_owned),
                problem: None,
            }],
            keys: ["OPENAI_API_KEY".to_owned()].into(),
            ..View::default()
        }
    }

    #[test]
    fn it_has_what_helps_and_nothing_of_the_user() {
        let mut view = openai(Some("OPENAI_API_KEY"));
        view.settings = Arc::new(Settings {
            only_app: Some("Bank of Dana".into()),
            ..Settings::default()
        });
        view.lacks = [Lack::Microphone].into();
        view.tasks = Arc::new(vec![task(
            "pay Dana 420 dollars",
            "done",
            NOW,
            vec![step("Clicked \"Pay\"", true)],
        )]);
        view.card = Some(Card {
            text: "Claude did not answer to \"pay Dana 420 dollars\": key sk-proj-reportsecret1234567890 \
                   refused, see /Users/dana/log"
                .into(),
            is_problem: true,
            note: None,
        });
        let version = env!("CARGO_PKG_VERSION");
        let expected = format!(
            "Freefall report (no keys, no requests, nothing from the screen)\n\n\
             App: {version}\n\
             macOS: Version 27.0 (Build 26A123)\n\
             Mac: Mac16,1\n\
             Mode: background, sees one app\n\
             Model: openai:gpt-6-luna, key saved\n\
             Screen Recording: on\n\
             Accessibility: on\n\
             Microphone: off\n\
             Last task: done, background, 1 step, 12.4 s\n\
             Last problem: Claude did not answer to \"…\": key [redacted] refused, see ~/log\n"
        );
        assert_eq!(text(&view, &machine()), expected);
    }

    #[test]
    fn the_key_of_the_model_is_only_there_or_not() {
        let key = |view: &View| {
            let text = text(view, &machine());
            let line = text.lines().find(|line| line.starts_with("Model: ")).unwrap();
            line.rsplit(", ").next().unwrap().to_owned()
        };
        assert_eq!(key(&openai(Some("OPENAI_API_KEY"))), "key saved");
        assert_eq!(key(&openai(Some("OTHER_KEY"))), "key missing");
        assert_eq!(key(&openai(None)), "no key needed");
        // Nobody has looked at the models yet.
        assert_eq!(key(&View::default()), "key unknown");
    }

    #[test]
    fn a_problem_that_is_there_counts_when_no_answer_failed() {
        let mut view = View {
            problem: Some(Problem {
                notice: Notice::new("Short", "Nobody answers at ws://127.0.0.1:9."),
                fix: Fix::Again,
            }),
            card: Some(Card {
                text: "Seven mails.".into(),
                is_problem: false,
                note: None,
            }),
            ..View::default()
        };
        assert!(text(&view, &machine()).contains("Last problem: Nobody answers at ws://127.0.0.1:9.\n"));
        view.problem = None;
        let text = text(&view, &machine());
        assert!(!text.contains("Last problem") && !text.contains("Last task") && !text.contains("mails"));
    }

    #[test]
    fn what_was_said_word_for_word_is_left_out() {
        for (line, expected) in [
            (r#"typed "Hello \"you\" there" twice"#, r#"typed "…" twice"#),
            ("typed “Hello you”, then stopped", "typed “…”, then stopped"),
            (r#"cut off: "Hello yo"#, r#"cut off: "…""#),
            (
                "found ('Dana') but it didn't answer",
                "found ('…') but it didn't answer",
            ),
        ] {
            assert_eq!(without_quotes(line), expected);
        }
        assert_eq!(clean(&"a".repeat(400), "").chars().count(), 300);
    }
}
