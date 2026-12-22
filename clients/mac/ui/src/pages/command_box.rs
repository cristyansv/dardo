//! The box that opens from the menu bar. A row is there only when it has
//! something to say.

use freefall_app::{Card, Fix, State, Status, Talk, Task, View, Wish};
use freefall_data::Lack;
use freefall_protocol::Mode;

use super::permissions::permission;
use super::settings::Pane;
use super::{MODES, how_to_talk, list, mode_name, step};
use crate::own::{Own, Todo, Window};
use crate::page::{
    Look, Mark, Page, Row, Tone, bare, button, entry, field, hold, label, line, link, primary, reading, segments,
    sentence, switch, symbol,
};
use crate::report;

/// Of the steps of a task, and of the tasks that are over.
const SHOWN: usize = 5;

pub fn page(view: &View, own: &Own) -> Page {
    let parts = [
        vec![status(view)],
        what_is_missing(view),
        vec![ask(view, own)],
        how_to_talk(view, own),
        vec![live(&view.talk), mode(view, own)],
        about_drive(own),
        view.card
            .as_ref()
            .map(|card| answer(card, view, own))
            .unwrap_or_default(),
        now(&view.tasks),
        recent(&view.tasks, own),
        vec![who_gets_it(view)],
    ];
    Page(parts.into_iter().flatten().collect())
}

fn status(view: &View) -> Row {
    let status = view.status();
    let tone = match status {
        Status::Ready => Tone::Good,
        Status::Listening | Status::Thinking | Status::Working => Tone::Busy,
        Status::NeedsYou | Status::Asking => Tone::Waits,
        Status::Starting | Status::Paused => Tone::Off,
    };
    line(status.words())
        .marked(Mark::Dot(tone))
        .with(symbol("History", "clock.arrow.circlepath", |own| {
            own.open(Window::History)
        }))
        .with(symbol("Settings", "gearshape", |own| {
            own.open(Window::Settings(Pane::General));
        }))
}

fn what_is_missing(view: &View) -> Vec<Row> {
    let Some(problem) = &view.problem else {
        let read = primary("Read what is sent", |own| own.open(Window::Sharing));
        let asks = [sentence("Freefall sends nothing before you agree."), bare(read)];
        return asks.into_iter().filter(|_| view.asks).collect();
    };
    let fix = match problem.fix {
        Fix::Allow(lack) => button(format!("Allow {}", lack.name()), move |own| {
            own.wish(Wish::Allow(permission(lack)));
        }),
        Fix::Models => button("Pick a model", |own| own.open(Window::Settings(Pane::Models))),
        Fix::Again => button("Try again", |own| own.wish(Wish::Again)),
    };
    let offer = view.offer.as_ref().and_then(|offer| {
        let model = format!("{}:{}", offer.vendor, offer.models.first()?);
        Some(primary(format!("Use {}", offer.name), move |own| {
            let model = Some(model.clone());
            own.change(move |settings| settings.model = model);
        }))
    });
    let buttons = match offer {
        Some(offer) => bare(fix).with(offer),
        None => bare(fix.looks(Look::Primary)),
    };
    vec![sentence(&problem.notice.full), buttons]
}

fn ask(view: &View, own: &Own) -> Row {
    const HINT: &str = "Ask Freefall to do something";
    let asks = view.asks;
    // Nobody has to hear them to read what they wrote.
    let is_deaf = Fix::Allow(Lack::Microphone);
    let is_stopped = view.problem.as_ref().is_some_and(|problem| problem.fix != is_deaf);
    let send = move |own: &mut Own| {
        let text = own.ask.trim().to_owned();
        // It stays there until it can be sent.
        if text.is_empty() || is_stopped {
            return;
        }
        if asks {
            return own.open(Window::Sharing);
        }
        own.ask.clear();
        own.wish(Wish::Ask(text));
    };
    let field = field(&own.ask, HINT, |text, own| own.ask = text, send).named(HINT);
    let talk = hold("Talk", "mic.fill", view.talk == Talk::Held, |is_down, own| {
        own.talk(is_down)
    });
    bare(field).with(talk)
}

fn live(talk: &Talk) -> Row {
    let (is_on, note) = match talk {
        Talk::Off | Talk::Held => (false, String::new()),
        Talk::LiveStarts => (true, "Starting".into()),
        Talk::Live { with, fps } => (true, format!("with {with}{}", fps.map(pictures).unwrap_or_default())),
    };
    let turn = switch(is_on, |on, own| own.wish(Wish::Live(on)));
    line("Live").noted(note).with(turn)
}

fn pictures(fps: f64) -> String {
    if fps < 1.0 {
        format!(", a picture every {:.0} s", 1.0 / fps)
    } else {
        let s = if fps == 1.0 { "" } else { "s" };
        format!(", {fps:.0} picture{s} a second")
    }
}

fn mode(view: &View, own: &Own) -> Row {
    let settings = &view.settings;
    let now = if own.wants_drive { Mode::Drive } else { settings.mode };
    let is_allowed = settings.drive;
    let modes = MODES.map(|mode| (mode, mode_name(mode).into())).into();
    let choose = segments(modes, &now, move |mode, own| {
        let mode = *mode;
        own.wants_drive = mode == Mode::Drive && !is_allowed;
        if !own.wants_drive {
            own.change(move |settings| settings.mode = mode);
        }
    });
    bare(choose.named("Mode"))
}

fn about_drive(own: &Own) -> Vec<Row> {
    let allow = primary("Allow Drive", |own| {
        own.change(|settings| {
            settings.drive = true;
            settings.mode = Mode::Drive;
        });
    });
    let question = [
        sentence("Drive uses your mouse and keyboard. Press Esc twice to stop it."),
        line("")
            .with(button("Not now", |own| own.wants_drive = false))
            .with(allow),
    ];
    question.into_iter().filter(|_| own.wants_drive).collect()
}

fn answer(card: &Card, view: &View, own: &Own) -> Vec<Row> {
    let copy = |title: &str, text: String| button(title, move |own| own.copy(text.clone()));
    let report = report::text(view, &own.machine);
    let is_copied = own.copied == card.text || (card.is_problem && own.copied == report);
    let note = if is_copied { "Copied" } else { card.note.unwrap_or("") };
    let other = match card.is_problem {
        true => copy("Copy a report", report),
        false => button("Insert", |own| {
            own.copied.clear();
            own.todo.push(Todo::Insert);
        }),
    };
    vec![
        bare(reading(&card.text).named("Answer")).apart(),
        label(note)
            .with(copy("Copy", card.text.clone()))
            .with(other)
            .with(symbol("Close", "xmark", |own| own.wish(Wish::CloseCard))),
    ]
}

fn now(tasks: &[Task]) -> Vec<Row> {
    let Some(task) = tasks.iter().find(|task| task.state == State::Active) else {
        return vec![];
    };
    let title = line(&task.title).with(button("Stop", |own| own.wish(Wish::Stop)));
    let last = task.steps.len().saturating_sub(SHOWN);
    let steps = task.steps[last..].iter().map(step);
    [label("Now").apart(), title].into_iter().chain(steps).collect()
}

fn recent(tasks: &[Task], own: &Own) -> Vec<Row> {
    let over = tasks.iter().filter(|task| task.state.is_over()).take(SHOWN);
    let mut rows: Vec<Row> = over
        .map(|task| {
            let began = task.started;
            let mark = if task.state == State::Done {
                Mark::Done
            } else {
                Mark::Failed
            };
            let opens = move |own: &mut Own| {
                own.task = Some(began);
                own.open(Window::History);
            };
            entry(&task.title).marked(mark).noted(own.clock.ago(began)).opens(opens)
        })
        .collect();
    if !rows.is_empty() {
        let all = link("See all", |own| own.open(Window::History));
        rows.insert(0, label("Recent").apart().with(all));
    }
    rows
}

fn who_gets_it(view: &View) -> Row {
    let words = match view.sharing.as_ref().map(|sharing| sharing.to()) {
        None => String::new(),
        Some([]) => "Nothing leaves this Mac".into(),
        Some(names) => format!("Shared with {}", list(names)),
    };
    let quit = link("Quit", |own| own.todo.push(Todo::Quit));
    label(words).apart().with(quit)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_app::{Card, Fix, Notice, Problem, Provider, Settings, Sharing, Shortcut, Talk, Wish};
    use freefall_kernel::Config;
    use freefall_protocol::{Label, Mode};
    use freefall_voice::Permission;

    use super::*;
    use crate::testing::samples::{NOW, step, task};

    const ASK: &str = "Ask Freefall to do something";

    fn ready() -> View {
        View {
            doing: Some(Label::Listening),
            ..View::default()
        }
    }

    fn with(settings: Settings) -> View {
        View {
            settings: Arc::new(settings),
            ..ready()
        }
    }

    fn broken(fix: Fix) -> View {
        View {
            problem: Some(Problem {
                notice: Notice::new("It does not work", "It does not work, and this is why."),
                fix,
            }),
            ..ready()
        }
    }

    fn shown(view: &View) -> Page {
        page(view, &Own::default())
    }

    #[test]
    fn nothing_says_nothing() {
        let page = shown(&ready());
        assert_eq!(page.words(), ["Ready", "Hold ⌃Space to talk from any app", "Live"]);
        for name in ["Stop", "See all", "Copy", "Insert", "Allow", "Read what is sent"] {
            assert!(!page.has(name), "{name}");
        }
    }

    #[test]
    fn it_leads_to_the_other_windows() {
        let mut own = Own::default();
        let page = shown(&ready());
        page.press("Settings", &mut own);
        page.press("History", &mut own);
        page.press("Quit", &mut own);
        assert!(matches!(
            own.todo[..],
            [
                Todo::Open(Window::Settings(Pane::General)),
                Todo::Open(Window::History),
                Todo::Quit
            ]
        ));
    }

    #[test]
    fn a_problem_comes_with_what_puts_it_right() {
        let mut own = Own::default();
        let page = shown(&broken(Fix::Allow(Lack::Screen)));
        assert!(page.words().contains(&"It does not work, and this is why."));
        page.press("Allow Screen Recording", &mut own);
        assert!(matches!(own.wishes()[..], [Wish::Allow(Permission::Screen)]));
        shown(&broken(Fix::Again)).press("Try again", &mut own);
        assert!(matches!(own.wishes()[..], [Wish::Again]));
        shown(&broken(Fix::Models)).press("Pick a model", &mut own);
        assert!(matches!(own.todo[..], [Todo::Open(Window::Settings(Pane::Models))]));
    }

    #[test]
    fn a_model_that_works_is_offered_next_to_one_that_does_not() {
        let mut own = Own::default();
        let mut view = broken(Fix::Models);
        view.offer = Some(Provider {
            vendor: "claude-code".into(),
            name: "Claude".into(),
            models: vec!["claude-opus-5-6".into(), "claude-haiku-5".into()],
            key: None,
            problem: None,
        });
        shown(&view).press("Use Claude", &mut own);
        let settings = own.changed(&Settings::default());
        assert_eq!(settings.model.as_deref(), Some("claude-code:claude-opus-5-6"));
    }

    #[test]
    fn who_gets_what_is_there_to_read_before_anything_is_sent() {
        let mut own = Own::default();
        let asks = View { asks: true, ..ready() };
        shown(&asks).press("Read what is sent", &mut own);
        assert!(matches!(own.todo[..], [Todo::Open(Window::Sharing)]));
    }

    #[test]
    fn return_sends_what_they_wrote() {
        let mut own = Own::default();
        let page = shown(&ready());
        page.write(ASK, "  open the mail ", &mut own);
        assert_eq!(own.ask, "  open the mail ");
        page.enter(ASK, &mut own);
        assert!(matches!(&own.wishes()[..], [Wish::Ask(text)] if text == "open the mail"));
        assert_eq!(own.ask, "");
    }

    #[test]
    fn what_cannot_be_sent_stays() {
        let mut own = Own {
            ask: "   ".into(),
            ..Own::default()
        };
        shown(&ready()).enter(ASK, &mut own);
        assert_eq!((own.todo.len(), &*own.ask), (0, "   "));
        own.ask = "open the mail".into();
        shown(&broken(Fix::Models)).enter(ASK, &mut own);
        assert_eq!((own.todo.len(), &*own.ask), (0, "open the mail"));
        shown(&broken(Fix::Allow(Lack::Microphone))).enter(ASK, &mut own);
        assert!(matches!(own.wishes()[..], [Wish::Ask(_)]));
        own.ask = "open the mail".into();
        // They read first who gets it.
        shown(&View { asks: true, ..ready() }).enter(ASK, &mut own);
        assert!(matches!(own.todo[..], [Todo::Open(Window::Sharing)]));
        assert_eq!(own.ask, "open the mail");
    }

    #[test]
    fn it_listens_for_as_long_as_the_button_is_held() {
        let mut own = Own::default();
        let page = shown(&ready());
        page.hold("Talk", true, &mut own);
        page.hold("Talk", false, &mut own);
        assert!(matches!(own.wishes()[..], [Wish::Talk(true), Wish::Talk(false)]));
    }

    #[test]
    fn the_shortcut_to_talk_is_the_one_that_works_here() {
        let mut own = Own::default();
        own.keyboard.changes = vec![Shortcut::talk()];
        let words = |view: &View, own: &Own| page(view, own).words().join("\n");
        assert!(words(&ready(), &own).contains("Hold ⌃⇧Space to talk from any app"));
        // They chose it on purpose.
        let chosen = with(Settings {
            talk: Some(Shortcut::talk()),
            ..Settings::default()
        });
        let said = words(&chosen, &own);
        assert!(
            said.contains("⌃Space also switches the keyboard") && !said.contains("Hold"),
            "{said}"
        );
        page(&chosen, &own).press("Change it", &mut own);
        assert!(matches!(own.todo[..], [Todo::Open(Window::Settings(Pane::Shortcuts))]));
    }

    #[test]
    fn live_says_who_listens_and_watches() {
        let live = |talk| {
            let page = shown(&View { talk, ..ready() });
            (page.is_on("Live"), page.words()[3].to_owned())
        };
        let with = |fps| Talk::Live {
            with: "Gemini".into(),
            fps,
        };
        assert_eq!(live(Talk::LiveStarts), (true, "Starting".into()));
        assert_eq!(live(with(None)), (true, "with Gemini".into()));
        assert_eq!(live(with(Some(1.0))), (true, "with Gemini, 1 picture a second".into()));
        assert_eq!(live(with(Some(0.5))), (true, "with Gemini, a picture every 2 s".into()));
        assert!(!shown(&ready()).is_on("Live"));
        let mut own = Own::default();
        shown(&ready()).turn("Live", true, &mut own);
        assert!(matches!(own.wishes()[..], [Wish::Live(true)]));
    }

    #[test]
    fn a_mode_is_chosen_at_once() {
        let mut own = Own::default();
        shown(&ready()).choose("Mode", "Guide", &mut own);
        assert_eq!(own.changed(&Settings::default()).mode, Mode::Guide);
    }

    #[test]
    fn drive_asks_the_first_time() {
        let mut own = Own::default();
        let view = ready();
        page(&view, &own).choose("Mode", "Drive", &mut own);
        assert!(own.todo.is_empty(), "nothing changes yet");
        let asks = page(&view, &own);
        assert_eq!(asks.options("Mode").1, Some("Drive"));
        assert!(asks.words().join("\n").contains("your mouse and keyboard"));

        asks.press("Not now", &mut own);
        assert_eq!(page(&view, &own).options("Mode").1, Some("Background"));
        assert!(!page(&view, &own).has("Not now"));

        own.wants_drive = true;
        asks.press("Allow Drive", &mut own);
        let settings = own.changed(&view.settings);
        assert_eq!((settings.mode, settings.drive), (Mode::Drive, true));
        own.hear(&with(settings.clone()));
        assert!(!own.wants_drive, "the app knows");

        let allowed = with(Settings {
            mode: Mode::Background,
            ..settings
        });
        page(&allowed, &own).choose("Mode", "Drive", &mut own);
        assert_eq!(own.changed(&allowed.settings).mode, Mode::Drive);
    }

    #[test]
    fn an_answer_can_be_copied_and_written_into_another_app() {
        let mut own = Own::default();
        let answer = View {
            card: Some(Card {
                text: "Seven mails.".into(),
                is_problem: false,
                note: Some("Inserted"),
            }),
            ..ready()
        };
        let page = |own: &Own| super::page(&answer, own);
        assert!(page(&own).words().contains(&"Inserted"));
        page(&own).press("Copy", &mut own);
        page(&own).press("Insert", &mut own);
        page(&own).press("Close", &mut own);
        assert!(matches!(
            &own.todo[..],
            [Todo::Copy(text), Todo::Insert, Todo::Wish(Wish::CloseCard)] if text == "Seven mails."
        ));
        own.copied = "Seven mails.".into();
        assert!(page(&own).words().contains(&"Copied"));
    }

    #[test]
    fn what_went_wrong_is_reported_and_never_written_into_an_app() {
        let mut own = Own::default();
        let problem = View {
            card: Some(Card {
                text: "Claude did not answer.".into(),
                is_problem: true,
                note: None,
            }),
            ..ready()
        };
        let page = shown(&problem);
        assert!(!page.has("Insert"));
        page.press("Copy a report", &mut own);
        assert!(matches!(&own.todo[..], [Todo::Copy(text)] if text.starts_with("Freefall report")));
    }

    #[test]
    fn what_it_does_now_has_its_last_steps_and_can_be_stopped() {
        let mut own = Own::default();
        let steps = (1..=9).map(|n| step(&format!("Step {n}"), n != 8)).collect();
        let working = View {
            tasks: Arc::new(vec![task("Book the dentist", "active", NOW, steps)]),
            ..ready()
        };
        let page = shown(&working);
        let words = page.words();
        let now = words.iter().position(|words| *words == "Now").unwrap();
        assert_eq!(words[now + 1], "Book the dentist");
        assert!(!words.contains(&"Step 4") && words.contains(&"Step 5") && words.contains(&"Step 9"));
        page.press("Stop", &mut own);
        assert!(matches!(own.wishes()[..], [Wish::Stop]));
    }

    #[test]
    fn the_last_five_tasks_open_the_history() {
        let mut own = Own::default();
        own.clock.now = NOW;
        let old = |n: u32| task(&format!("Task {n}"), "done", NOW - f64::from(n) * 600.0, vec![]);
        let view = View {
            tasks: Arc::new((1..=7).map(old).collect()),
            ..ready()
        };
        let page = page(&view, &own);
        let words = page.words().join("\n");
        assert!(words.contains("Task 5\n50 min") && !words.contains("Task 6"), "{words}");
        page.open("Task 2", &mut own);
        assert_eq!(own.task, Some(NOW - 1200.0));
        page.press("See all", &mut own);
        assert!(matches!(
            own.todo[..],
            [Todo::Open(Window::History), Todo::Open(Window::History)]
        ));
    }

    #[test]
    fn it_always_says_who_gets_what() {
        let config = Config {
            provider: "claude-code:claude-opus-5-6".into(),
            decider: "local".into(),
            stt: "openai:whisper-1".into(),
            ..Config::default()
        };
        let with = |sharing| View {
            sharing: Some(sharing),
            ..ready()
        };
        let shared = shown(&with(Sharing::of(&config, false)));
        assert!(shared.words().contains(&"Shared with Anthropic and OpenAI"));
        let alone = shown(&with(Sharing::default()));
        assert!(alone.words().contains(&"Nothing leaves this Mac"));
    }
}
