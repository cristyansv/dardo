//! What it did: the tasks by day, and all there is to know of one.

use freefall_app::{STAGES, State, Step, Task, View, Wish, list};

use super::{capital, mode_name, step};
use crate::clock::{Clock, Day, took};
use crate::own::Own;
use crate::page::{
    Control, Mark, Page, Paint, Row, Tone, bare, button, entry, field, label, painted, parts, sentence, title,
};

/// The stage that a question to the user is a part of.
const ACT: usize = 3;

pub fn search(own: &Own) -> Page {
    let search = field(&own.search, "Search", |text, own| own.search = text, |_| {});
    Page::from([bare(search.named("Search"))])
}

/// The place of the chosen one is there too.
pub fn tasks(view: &View, own: &Own) -> (Page, Option<usize>) {
    let mut rows: Vec<Row> = vec![];
    let mut place = None;
    let mut last = None;
    let chosen = chosen(view, own).map(|task| task.started);
    for task in found(view, own) {
        let day = own.clock.day(task.started);
        if last != Some(day) {
            rows.push(label(name(day)));
            last = Some(day);
        }
        if chosen == Some(task.started) {
            place = Some(rows.len());
        }
        rows.push(entry_of(task, day, &own.clock));
    }
    if rows.is_empty() {
        let none = if own.search.trim().is_empty() {
            "No tasks yet"
        } else {
            "No task has these words"
        };
        rows.push(label(none));
    }
    (Page(rows), place)
}

fn name(day: Day) -> &'static str {
    match day {
        Day::Today => "Today",
        Day::Yesterday => "Yesterday",
        Day::Earlier => "Earlier",
    }
}

fn entry_of(task: &Task, day: Day, clock: &Clock) -> Row {
    let mark = match task.state {
        State::Queued | State::Active => Mark::Dot(Tone::Busy),
        State::Done => Mark::Done,
        State::Stopped => Mark::Failed,
    };
    let when = match day {
        Day::Earlier => clock.day_name(task.started),
        _ => clock.time(task.started),
    };
    let began = task.started;
    entry(&task.title)
        .marked(mark)
        .noted(when)
        .opens(move |own| own.task = Some(began))
}

fn found<'a>(view: &'a View, own: &Own) -> impl Iterator<Item = &'a Task> {
    let search = own.search.trim().to_lowercase();
    view.tasks
        .iter()
        .filter(move |task| task.title.to_lowercase().contains(&search))
}

/// Until they choose one it is the last one that is over.
fn chosen<'a>(view: &'a View, own: &Own) -> Option<&'a Task> {
    let is_chosen = |task: &&Task| Some(task.started) == own.task;
    found(view, own)
        .find(is_chosen)
        .or_else(|| found(view, own).find(|task| task.state.is_over()))
        .or_else(|| found(view, own).next())
}

pub fn task(view: &View, own: &Own) -> Page {
    let Some(task) = chosen(view, own) else {
        return Page::default();
    };
    let mut rows = vec![title(&task.title), label(about(task, &own.clock)).wrapped()];
    rows.extend(task.notes.iter().map(sentence));
    let again = {
        let title = task.title.clone();
        button("Show what it would do", move |own| {
            own.wish(Wish::Rehearse(title.clone()))
        })
    };
    if task.steps.is_empty() {
        rows.push(bare(again));
        return Page(rows);
    }
    let copy = {
        let lines = task
            .steps
            .iter()
            .map(|step| format!("{}\t{:.2} s", step.line, seconds(step)));
        let log = lines.collect::<Vec<_>>().join("\n");
        button("Copy", move |own| own.copy(log.clone()))
    };
    rows.push(bare(copy).with(again));
    rows.push(bare(legend()).apart());
    let longest = task.steps.iter().map(seconds).fold(0.0, f64::max);
    rows.extend(task.steps.iter().map(|one| step(one).with(bar(one, longest))));
    Page(rows)
}

fn seconds(step: &Step) -> f64 {
    step.took.iter().sum::<f64>() / 1000.0
}

fn about(task: &Task, clock: &Clock) -> String {
    let steps = task.steps.len();
    let mut about = vec![
        format!("{} {}", clock.day_name(task.started), clock.time(task.started)),
        mode_name(task.mode).to_owned(),
    ];
    match task.state {
        State::Queued | State::Active => about.push("Goes on".into()),
        State::Stopped => about.push("Stopped".into()),
        State::Done => {}
    }
    if steps > 0 {
        about.push(format!("{steps} step{}", if steps == 1 { "" } else { "s" }));
    }
    if let Some(ended) = task.ended {
        let waited: f64 = task.steps.iter().map(|step| step.asked / 1000.0).sum();
        let of_it = match waited > 0.0 {
            true => format!(", {} of it waiting for you", took(waited)),
            false => String::new(),
        };
        about.push(format!("{}{of_it}", took(ended - task.started)));
    }
    about.join(" · ")
}

fn legend() -> Control {
    let stages = STAGES
        .iter()
        .enumerate()
        .map(|(place, name)| (Paint::Stage(place), *name));
    let all = stages.chain([(Paint::Waited, "Waited for you")]);
    let words = all.flat_map(|(paint, name)| [(paint, "\u{25A0} ".into()), (Paint::Ink, format!("{name}    "))]);
    painted(words.collect()).named("What the colours mean")
}

/// As long as the step was, next to the longest one.
fn bar(step: &Step, longest: f64) -> Control {
    let waited = step.asked.min(step.took[ACT]);
    let mut times: Vec<(Paint, String, f64)> = vec![];
    for (place, name) in STAGES.iter().enumerate() {
        let is_act = place == ACT;
        let its_own = step.took[place] - if is_act { waited } else { 0.0 };
        times.push((Paint::Stage(place), name.to_lowercase(), its_own));
        if is_act {
            times.push((Paint::Waited, "waited for you".into(), waited));
        }
    }
    times.retain(|(_, _, milliseconds)| *milliseconds > 0.0);
    let spoken = times
        .iter()
        .map(|(_, name, time)| format!("{name} {}", took(time / 1000.0)));
    let spoken = capital(&list(&spoken.collect::<Vec<_>>()));
    let shares = times.iter().map(|(paint, _, time)| (*paint, time / 1000.0 / longest));
    parts(shares.collect()).named(spoken)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::own::Todo;
    use crate::page::Kind;
    use crate::testing::samples::{self, NOW, step};

    const DAY: f64 = 86_400.0;

    fn view(tasks: Vec<Task>) -> View {
        View {
            tasks: Arc::new(tasks),
            ..View::default()
        }
    }

    fn done(title: &str, started: f64) -> Task {
        samples::task(title, "done", started, vec![])
    }

    fn own() -> Own {
        let mut own = Own::default();
        own.clock.now = NOW;
        own
    }

    fn looking_for(search: &str, task: Option<f64>) -> Own {
        Own {
            search: search.into(),
            task,
            ..own()
        }
    }

    fn title(view: &View, own: &Own) -> String {
        task(view, own).words()[0].to_owned()
    }

    #[test]
    fn they_are_there_by_day() {
        let view = view(vec![
            samples::task("Book the dentist", "active", NOW - 5.0, vec![]),
            samples::task("Rename the photos", "stopped", NOW - 60.0, vec![]),
            done("Mute the notifications", NOW - DAY),
            done("Find a train", NOW - 8.0 * DAY),
        ]);
        let (page, _) = tasks(&view, &own());
        assert_eq!(
            page.words(),
            [
                "Today",
                "Book the dentist",
                "15:03",
                "Rename the photos",
                "15:03",
                "Yesterday",
                "Mute the notifications",
                "15:04",
                "Earlier",
                "Find a train",
                "14 Dec",
            ]
        );
        let marks: Vec<_> = page.0.iter().filter_map(|row| row.mark).collect();
        assert_eq!(marks, [Mark::Dot(Tone::Busy), Mark::Failed, Mark::Done, Mark::Done]);
    }

    #[test]
    fn one_opens_when_it_is_chosen() {
        let mut own = own();
        let view = view(vec![
            done("Book the dentist", NOW - 60.0),
            done("Find a train", NOW - 120.0),
        ]);
        // The last one, until they choose another.
        assert_eq!(
            (title(&view, &own), tasks(&view, &own).1),
            ("Book the dentist".into(), Some(1))
        );
        tasks(&view, &own).0.open("Find a train", &mut own);
        assert_eq!(
            (title(&view, &own), tasks(&view, &own).1),
            ("Find a train".into(), Some(2))
        );
        // What goes on now is no history yet.
        let active = samples::task("Read the mail", "active", NOW, vec![]);
        let view = super::tests::view(vec![active.clone(), done("Book the dentist", NOW - 60.0)]);
        assert_eq!(title(&view, &super::tests::own()), "Book the dentist");
        assert_eq!(title(&super::tests::view(vec![active]), &own), "Read the mail");
    }

    #[test]
    fn a_search_leaves_the_titles_that_have_it() {
        let view = view(vec![done("Shopping", NOW - 60.0), done("Draft notes", NOW - 120.0)]);
        let chosen = Some(NOW - 60.0);
        let found = |search: &str| tasks(&view, &looking_for(search, chosen)).0.words().len();
        assert_eq!((found("  draft NOTES\n"), found("\t \n")), (3, 5));
        assert_eq!(title(&view, &looking_for("notes", chosen)), "Draft notes");
        assert_eq!(title(&view, &looking_for("", chosen)), "Shopping");
        for (view, search, says) in [
            (&view, "draft  notes", "No task has these words"),
            (&View::default(), "", "No tasks yet"),
        ] {
            assert_eq!(tasks(view, &looking_for(search, chosen)).0.words(), [says]);
            assert!(task(view, &looking_for(search, chosen)).0.is_empty());
        }
        let mut own = own();
        super::search(&own).write("Search", "notes", &mut own);
        assert_eq!(own.search, "notes");
    }

    fn asked() -> Step {
        Step {
            line: "click \"Send\"".into(),
            took: [0.0, 0.0, 500.0, 3100.0, 0.0, 400.0],
            asked: 3000.0,
            ..step("Clicked \"Send\"", true)
        }
    }

    #[test]
    fn a_task_says_when_and_how_long_and_how_much_of_it_was_the_user() {
        let mut one = samples::task(
            "Send the invoice",
            "done",
            NOW - 60.0,
            vec![asked(), step("Looked", true)],
        );
        one.notes = vec!["The total is 420 euros.".into()];
        let words = |task: Task| self::task(&view(vec![task]), &own()).words().join("\n");
        let said = words(one);
        assert!(
            said.starts_with(
                "Send the invoice\n\
                 Today 15:03 · Background · 2 steps · 12 s, 3.0 s of it waiting for you\n\
                 The total is 420 euros."
            ),
            "{said}"
        );
        let one = samples::task("Find a train", "stopped", NOW - 60.0, vec![step("Looked", true)]);
        assert!(words(one).contains("Today 15:03 · Background · Stopped · 1 step · 12 s\n"));
        let one = samples::task("Find a train", "active", NOW - 60.0, vec![]);
        assert!(words(one).ends_with("Today 15:03 · Background · Goes on"));
    }

    #[test]
    fn a_step_shows_where_its_time_went() {
        let one = samples::task("Send the invoice", "done", NOW, vec![asked(), step("Looked", true)]);
        let page = task(&view(vec![one]), &own());
        let bar = |step: &str| {
            let row = page
                .0
                .iter()
                .find(|row| row.words == step)
                .expect("a row for each step");
            match &row.controls[0].kind {
                Kind::Parts(parts) => (&*row.note, &*row.controls[0].name, parts),
                _ => panic!("{step:?} has no bar"),
            }
        };
        let (note, spoken, parts) = bar("Clicked \"Send\"");
        let expected = [
            (Paint::Stage(2), 0.125),
            (Paint::Stage(3), 0.025),
            (Paint::Waited, 0.75),
            (Paint::Stage(5), 0.1),
        ];
        assert_eq!((note, &parts[..]), ("4.0 s", &expected[..]));
        assert_eq!(spoken, "Think 0.5 s, act 0.1 s, waited for you 3.0 s and check 0.4 s");
        // The other one is as long as it is next to the longest.
        let all: f64 = bar("Looked").2.iter().map(|(_, share)| share).sum();
        assert!((all - 0.235).abs() < 1e-9, "{all}");
    }

    #[test]
    fn it_can_be_shown_again_and_copied() {
        let mut own = own();
        let one = samples::task("Send the invoice", "done", NOW, vec![asked()]);
        let page = task(&view(vec![one]), &own);
        page.press("Show what it would do", &mut own);
        assert!(matches!(&own.wishes()[..], [Wish::Rehearse(title)] if title == "Send the invoice"));
        page.press("Copy", &mut own);
        assert!(matches!(&own.todo[..], [Todo::Copy(text)] if text == "click \"Send\"\t4.00 s"));
        let none = task(&view(vec![done("Find a train", NOW)]), &own);
        assert!(!none.has("Copy"), "it has no steps");
    }
}
