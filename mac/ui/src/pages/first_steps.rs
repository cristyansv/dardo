//! What there is to choose and to allow before the first task, one question on
//! each page.

use freefall_app::{Rehearsal, View, Wish};
use freefall_kernel::split_spec;

use super::{capital, permissions, providers, sight, speech, step, talk_keys};
use crate::own::{Own, Todo};
use crate::page::{Mark, Page, Paint, Row, bare, button, dart, label, line, painted, primary, sentence, title};

/// Only shown, and nothing is done.
const TRY: &str = "Find the most obvious button on screen and say what it does. Dry run: do not change anything.";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Who thinks.
    Agent,
    /// Who gets what.
    Sharing,
    Permissions,
    Voice,
    Try,
}

impl Step {
    pub const ALL: [Step; 5] = [Step::Agent, Step::Sharing, Step::Permissions, Step::Voice, Step::Try];

    /// Where to go on: macOS may want the app to open again in the middle.
    pub fn first(view: &View) -> Step {
        let settings = &view.settings;
        let is_done = |step: &Step| match step {
            Step::Agent => settings.model.is_some(),
            Step::Sharing => settings.agreed.is_some() && !view.asks,
            Step::Permissions => view.lacks.is_empty(),
            Step::Voice => settings.speech.is_some() || !settings.language.is_empty(),
            Step::Try => false,
        };
        Step::ALL.into_iter().find(|step| !is_done(step)).unwrap_or(Step::Try)
    }

    fn place(self) -> usize {
        Step::ALL.iter().position(|step| *step == self).unwrap_or_default()
    }

    fn after(self) -> Option<Step> {
        Step::ALL.get(self.place() + 1).copied()
    }

    fn before(self) -> Option<Step> {
        self.place().checked_sub(1).map(|place| Step::ALL[place])
    }
}

pub fn page(view: &View, own: &Own) -> Page {
    let (question, rows) = match own.step {
        Step::Agent => ("Choose an agent", agents(view, own)),
        Step::Sharing => ("What is sent", who_gets_it(view, own)),
        Step::Permissions => ("What macOS must allow", permissions::rows(view)),
        Step::Voice => ("How it hears you", speech::rows(view, own)),
        Step::Try => ("Try it", try_it(view, own)),
    };
    Page([bare(dart()), title(question)].into_iter().chain(rows).collect())
}

fn agents(view: &View, own: &Own) -> Vec<Row> {
    if view.providers.is_empty() {
        return vec![label("Looking for models")];
    }
    let chosen = whose(view, own);
    let mut rows = vec![];
    for provider in providers::in_order(view) {
        let vendor = provider.vendor.clone();
        let is_chosen = vendor == chosen;
        let trouble = providers::trouble(provider, view).unwrap_or("works");
        rows.push(
            line(&provider.name)
                .marked(Mark::Chosen(is_chosen))
                .noted(capital(trouble))
                .opens(move |own| own.whose = Some(vendor.clone())),
        );
        if is_chosen {
            rows.extend(providers::advice(provider, view));
            rows.extend(providers::key(provider, view, own));
        }
    }
    rows
}

/// The vendor they want. Until they say so it is the one that thinks now.
fn whose(view: &View, own: &Own) -> String {
    let now = || split_spec(view.settings.model.as_ref().unwrap_or(&view.model)).0;
    own.whose.clone().unwrap_or_else(now)
}

fn who_gets_it(view: &View, own: &Own) -> Vec<Row> {
    match is_known(view) {
        true => sight::rows(view, own),
        false => vec![label("Finding out who gets it")],
    }
}

/// Of the model they chose, and not of the one before.
fn is_known(view: &View) -> bool {
    let chosen = view.settings.model.as_ref();
    view.sharing.is_some() && chosen.is_none_or(|model| *model == view.model)
}

fn try_it(view: &View, own: &Own) -> Vec<Row> {
    let show = button("Show me", |own| own.wish(Wish::Rehearse(TRY.into())));
    let mut rows = vec![line("See how it finds a button on your screen").with(show)];
    match &view.rehearsal {
        None => {}
        Some(Rehearsal::Runs) => rows.push(label("Looking")),
        Some(Rehearsal::Done) => rows.extend(view.tasks.iter().take(1).flat_map(|task| &task.steps).map(step)),
        Some(Rehearsal::Failed(why)) => rows.push(sentence(why)),
    }
    match talk_keys(view, own) {
        Ok(talk) => rows.push(label(format!("Hold {talk} to talk from any app"))),
        Err(trouble) => rows.extend(trouble),
    }
    rows.push(label("Press Esc twice to stop everything"));
    rows
}

/// How far they are, and the way on.
pub fn foot(view: &View, own: &Own) -> Page {
    let now = own.step;
    let is_asked = view.asks || view.settings.agreed.is_none();
    if own.is_alone && !is_asked {
        return Page::from([bare(primary("Done", |own| own.todo.push(Todo::CloseSteps)))]);
    }
    if own.is_alone {
        let answer = |yes| {
            move |own: &mut Own| {
                own.wish(Wish::Agree(yes));
                own.todo.push(Todo::CloseSteps);
            }
        };
        let agree = is_known(view).then(|| primary("I understand", answer(true)));
        return Page::from([bare(button("Not now", answer(false))).with_all(agree)]);
    }
    let dots = (0..Step::ALL.len()).map(|place| {
        let paint = if place <= now.place() { Paint::Ink } else { Paint::Faint };
        (paint, "\u{25CF}  ".into())
    });
    let far = format!("Step {} of {}", now.place() + 1, Step::ALL.len());
    let back = now.before().map(|before| button("Back", move |own| own.step = before));
    let on = match now {
        Step::Agent => {
            let model = model(view, own);
            Some(primary("Continue", move |own| {
                if let Some(model) = model.clone() {
                    own.change(move |settings| settings.model = Some(model));
                }
                go_on(own);
            }))
        }
        Step::Sharing if !is_known(view) => None,
        Step::Sharing if is_asked => Some(primary("I understand", |own| {
            own.wish(Wish::Agree(true));
            go_on(own);
        })),
        Step::Sharing | Step::Permissions | Step::Voice => Some(primary("Continue", go_on)),
        Step::Try => Some(primary("Done", |own| {
            own.change(|settings| settings.welcomed = true);
            own.todo.push(Todo::CloseSteps);
        })),
    };
    let dots = painted(dots.collect()).named(far);
    Page::from([bare(dots).with_all(back).with_all(on)])
}

fn go_on(own: &mut Own) {
    own.step = own.step.after().unwrap_or(own.step);
}

/// `None`: nobody knows one of theirs, or who there is.
fn model(view: &View, own: &Own) -> Option<String> {
    let Some(vendor) = &own.whose else {
        return Some(view.model.clone()).filter(|model| !model.is_empty());
    };
    let provider = view.providers.iter().find(|one| one.vendor == *vendor)?;
    Some(format!("{vendor}:{}", provider.models.first()?))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_app::{Provider, Settings};

    use super::*;
    use crate::page::Kind;
    use crate::testing::samples::{NOW, claude, installed as new, step, task};

    fn at(step: Step) -> Own {
        Own { step, ..Own::default() }
    }

    fn with(settings: Settings) -> View {
        View {
            settings: Arc::new(settings),
            ..new()
        }
    }

    fn agreed(model: Option<&str>) -> Settings {
        Settings {
            model: model.map(str::to_owned),
            agreed: Some(["Anthropic".into()].into()),
            ..Settings::default()
        }
    }

    #[test]
    fn every_page_leads_to_the_next_and_back() {
        let mut own = at(Step::Agent);
        let view = View {
            asks: false,
            ..with(agreed(None))
        };
        assert!(!foot(&view, &own).has("Back"));
        for next in &Step::ALL[1..] {
            foot(&view, &own).press("Continue", &mut own);
            assert_eq!(own.step, *next);
        }
        assert!(!foot(&view, &own).has("Continue"));
        for before in Step::ALL[..4].iter().rev() {
            foot(&view, &own).press("Back", &mut own);
            assert_eq!(own.step, *before);
        }
    }

    #[test]
    fn dots_say_how_far_they_are() {
        let page = foot(&new(), &at(Step::Permissions));
        let dots = &page.0[0].controls[0];
        assert_eq!(dots.name, "Step 3 of 5");
        let Kind::Painted(dots) = &dots.kind else {
            panic!("no dots");
        };
        let inked: Vec<_> = dots.iter().map(|(paint, _)| *paint == Paint::Ink).collect();
        assert_eq!(inked, [true, true, true, false, false]);
    }

    #[test]
    fn it_begins_with_what_is_not_done_yet() {
        let first = |change: &dyn Fn(&mut View)| {
            let mut view = new();
            change(&mut view);
            Step::first(&view)
        };
        let agrees = |view: &mut View| {
            view.settings = Arc::new(agreed(Some("claude-code:claude-opus-5-6")));
            view.asks = false;
        };
        assert_eq!(first(&|_| {}), Step::Agent);
        assert_eq!(
            first(&|view| view.settings = Arc::new(Settings {
                model: Some("claude-code:claude-opus-5-6".into()),
                ..Settings::default()
            })),
            Step::Sharing
        );
        assert_eq!(first(&agrees), Step::Permissions);
        assert_eq!(
            first(&|view| {
                agrees(view);
                view.lacks.clear();
            }),
            Step::Voice
        );
        assert_eq!(
            first(&|view| {
                agrees(view);
                view.lacks.clear();
                Arc::make_mut(&mut view.settings).language = "es".into();
            }),
            Step::Try
        );
        // Somebody new gets it since then.
        assert_eq!(
            first(&|view| {
                agrees(view);
                view.asks = true;
            }),
            Step::Sharing
        );
    }

    #[test]
    fn whoever_works_comes_first_and_is_kept() {
        let mut own = at(Step::Agent);
        let page = page(&new(), &own);
        let rows: Vec<_> = page.0.iter().filter(|row| row.press.is_some()).collect();
        let rows: Vec<_> = rows.iter().map(|row| (&*row.words, &*row.note, row.mark)).collect();
        assert_eq!(
            rows,
            [
                ("Claude", "Works", Some(Mark::Chosen(true))),
                ("OpenAI", "Needs a key", Some(Mark::Chosen(false))),
            ]
        );
        foot(&new(), &own).press("Continue", &mut own);
        let settings = own.changed(&Settings::default());
        assert_eq!(settings.model.as_deref(), Some("claude-code:claude-opus-5-6"));
    }

    #[test]
    fn somebody_who_needs_a_key_gets_it_right_there() {
        let mut own = at(Step::Agent);
        page(&new(), &own).open("OpenAI", &mut own);
        assert!(own.todo.is_empty(), "until they go on");
        let page = page(&new(), &own);
        page.write("Key of OpenAI", "sk-test", &mut own);
        page.press("Save", &mut own);
        assert!(matches!(own.wishes()[..], [Wish::Key(..)]));
        foot(&new(), &own).press("Continue", &mut own);
        assert_eq!(
            own.changed(&Settings::default()).model.as_deref(),
            Some("openai:gpt-6-luna")
        );
    }

    #[test]
    fn whoever_does_not_work_says_what_to_do() {
        let mut view = new();
        view.providers[1].problem = Some("Claude Code is not signed in.".into());
        let words = page(&view, &at(Step::Agent)).words().join("\n");
        assert!(
            words.contains("Claude\nNot ready\nClaude Code is not signed in."),
            "{words}"
        );
    }

    #[test]
    fn it_goes_on_when_nobody_can_say_who_there_is() {
        let mut own = at(Step::Agent);
        let view = View {
            providers: vec![],
            model: String::new(),
            ..new()
        };
        assert!(page(&view, &own).words().contains(&"Looking for models"));
        foot(&view, &own).press("Continue", &mut own);
        assert!(own.todo.is_empty() && own.step == Step::Sharing);
    }

    #[test]
    fn nothing_passes_before_they_agree() {
        let mut own = at(Step::Sharing);
        let page = page(&new(), &own);
        assert!(page.words().join("\n").contains("to Anthropic"));
        assert!(page.has("What it sees"));
        assert!(!foot(&new(), &own).has("Continue"));
        foot(&new(), &own).press("I understand", &mut own);
        assert!(matches!(own.wishes()[..], [Wish::Agree(true)]));
        assert_eq!(own.step, Step::Permissions);
    }

    #[test]
    fn they_agree_only_to_what_they_can_read() {
        let unknown = View {
            sharing: None,
            asks: false,
            ..new()
        };
        // They want another model, and it still says who gets it with the last one.
        let changing = with(Settings {
            model: Some("openai:gpt-6-luna".into()),
            ..Settings::default()
        });
        for view in [unknown, changing] {
            let own = at(Step::Sharing);
            assert!(page(&view, &own).words().contains(&"Finding out who gets it"));
            let foot = foot(&view, &own);
            assert!(!foot.has("I understand") && !foot.has("Continue"));
        }
    }

    #[test]
    fn somebody_new_is_asked_about_alone() {
        let mut own = Own {
            is_alone: true,
            ..at(Step::Sharing)
        };
        let view = new();
        assert!(!foot(&view, &own).has("Back"));
        foot(&view, &own).press("Not now", &mut own);
        assert!(matches!(
            own.todo[..],
            [Todo::Wish(Wish::Agree(false)), Todo::CloseSteps]
        ));
        own.todo.clear();
        foot(&view, &own).press("I understand", &mut own);
        assert!(matches!(
            own.todo[..],
            [Todo::Wish(Wish::Agree(true)), Todo::CloseSteps]
        ));
    }

    #[test]
    fn what_they_agreed_to_is_only_there_to_read() {
        let mut own = Own {
            is_alone: true,
            ..at(Step::Sharing)
        };
        let view = View {
            asks: false,
            ..with(agreed(None))
        };
        let foot = foot(&view, &own);
        assert!(!foot.has("Not now") && !foot.has("I understand"));
        foot.press("Done", &mut own);
        assert!(matches!(own.todo[..], [Todo::CloseSteps]));
    }

    #[test]
    fn it_goes_on_without_a_permission() {
        let mut own = at(Step::Permissions);
        let view = with(agreed(None));
        assert!(page(&view, &own).has("Allow Screen Recording"));
        foot(&view, &own).press("Continue", &mut own);
        assert_eq!(own.step, Step::Voice);
    }

    #[test]
    fn they_can_choose_how_it_hears_them() {
        let page = page(&new(), &at(Step::Voice));
        assert!(page.has("Download Parakeet Ultra") && page.has("The language you speak"));
    }

    #[test]
    fn it_shows_what_it_would_do() {
        let mut own = at(Step::Try);
        page(&new(), &own).press("Show me", &mut own);
        assert!(matches!(&own.wishes()[..], [Wish::Rehearse(text)] if text == TRY));
        let words = |rehearsal: Rehearsal| {
            let steps = vec![step("Pointed at \"Send\"", true)];
            let view = View {
                rehearsal: Some(rehearsal),
                tasks: Arc::new(vec![task(TRY, "done", NOW, steps)]),
                ..new()
            };
            page(&view, &at(Step::Try)).words().join("\n")
        };
        assert!(words(Rehearsal::Runs).contains("Looking"));
        assert!(words(Rehearsal::Done).contains("Pointed at \"Send\""));
        assert!(words(Rehearsal::Failed("Nobody answers.".into())).contains("Nobody answers."));
        let all = page(&new(), &own).words().join("\n");
        assert!(all.contains("Hold ⌃Space to talk") && all.contains("Press Esc twice to stop everything"));
    }

    #[test]
    fn the_end_is_kept() {
        let mut own = at(Step::Try);
        foot(&new(), &own).press("Done", &mut own);
        assert!(matches!(own.todo[1], Todo::CloseSteps));
        own.todo.pop();
        assert!(own.changed(&Settings::default()).welcomed);
    }

    #[test]
    fn whoever_has_no_known_model_is_kept_once_it_has_a_name() {
        let ollama = Provider {
            models: vec![],
            ..claude()
        };
        let mut view = new();
        view.providers = vec![ollama];
        view.model = "openai:gpt-6-luna".into();
        let mut own = at(Step::Agent);
        page(&view, &own).open("Claude", &mut own);
        foot(&view, &own).press("Continue", &mut own);
        assert!(own.todo.is_empty(), "nobody knows which model it would be");
    }
}
