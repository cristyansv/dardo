//! What it did: the tasks by day, and all there is to know of one.

use freefall_app::{STAGES, State, Step, Task, View, Wish, list};

use super::{capital, mode_name, step};
use crate::clock::{Clock, Day, took};
use crate::own::Own;
use crate::page::{Control, Mark, Page, Row, bare, button, entry, field, label, sentence, time, title};

/// The stage that a question to the user is a part of.
const ACT: usize = 3;

pub fn search(own: &Own) -> Page {
    let search = field(&own.search, "Search", |text, own| own.search = text, |_| {});
    Page::from([bare(search.named("Search")).loose()])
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
        State::Queued | State::Active => Some(Mark::Runs),
        State::Done => None,
        State::Stopped => Some(Mark::Failed),
    };
    let when = match day {
        Day::Earlier => clock.day_name(task.started),
        _ => clock.time(task.started),
    };
    let began = task.started;
    let row = entry(&task.title).noted(when).opens(move |own| own.task = Some(began));
    Row { mark, ..row }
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

/// Under the tasks, while anything is kept. It asks once, in its own place.
pub fn forget(view: &View, own: &Own) -> Page {
    if !view.keeps_anything() {
        return Page::default();
    }
    if !own.forgets {
        return Page::from([label("Delete all").opens(|own| own.forgets = true)]);
    }
    let cancel = button("Cancel", |own| own.forgets = false);
    let delete = button("Delete", |own| {
        own.forgets = false;
        own.wish(Wish::Forget);
    });
    Page::from([label("Delete all?").with(cancel).with(delete)])
}

pub fn task(view: &View, own: &Own) -> Page {
    let Some(task) = chosen(view, own) else {
        return Page::default();
    };
    let about = label(about(task, &own.clock)).loose().close();
    let mut rows = vec![title(&task.title), about];
    let again = {
        let title = task.title.clone();
        button("Show what it would do", move |own| {
            own.wish(Wish::Rehearse(title.clone()))
        })
    };
    let notes = task.notes.iter().map(sentence);
    if task.steps.is_empty() {
        rows.push(bare(again).loose());
        rows.extend(notes);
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
    rows.push(bare(copy).with(again).loose());
    rows.extend(notes);
    let longest = task.steps.iter().map(seconds).fold(0.0, f64::max);
    let steps = rows.len();
    rows.extend(task.steps.iter().map(|one| timed(one, longest)));
    rows[steps] = rows[steps].clone().apart();
    Page(rows)
}

fn seconds(step: &Step) -> f64 {
    step.took.iter().sum::<f64>() / 1000.0
}

fn about(task: &Task, clock: &Clock) -> String {
    let mut about = vec![
        format!("{} {}", clock.day_name(task.started), clock.time(task.started)),
        mode_name(task.mode).to_owned(),
    ];
    match task.state {
        State::Queued | State::Active => about.push("Goes on".into()),
        State::Stopped => about.push("Stopped".into()),
        State::Done => {}
    }
    if let Some(ended) = task.ended {
        about.push(took(ended - task.started));
    }
    about.join(" · ")
}

/// With how long it was, next to the longest one.
fn timed(one: &Step, longest: f64) -> Row {
    let row = step(one);
    if longest == 0.0 {
        return row;
    }
    row.noted(took(seconds(one))).with(line_of(one, longest))
}

fn line_of(step: &Step, longest: f64) -> Control {
    let waited = step.asked.min(step.took[ACT]);
    let its_own = |place: usize| step.took[place] - if place == ACT { waited } else { 0.0 };
    let stages = STAGES.iter().enumerate();
    let mut times: Vec<(String, f64)> = stages
        .map(|(place, name)| (name.to_lowercase(), its_own(place)))
        .collect();
    times.insert(ACT + 1, ("waited for you".into(), waited));
    let spoken = times.iter().filter(|(_, milliseconds)| *milliseconds > 0.0);
    let spoken = spoken.map(|(name, milliseconds)| format!("{name} {}", took(milliseconds / 1000.0)));
    let spoken = capital(&list(&spoken.collect::<Vec<_>>()));
    let waited = waited / 1000.0;
    time([seconds(step) - waited, waited].map(|seconds| seconds / longest)).named(spoken)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_app::Settings;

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
        assert_eq!(
            marks,
            [Mark::Runs, Mark::Failed],
            "nothing is to be said of what is done"
        );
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

    #[test]
    fn all_of_it_is_deleted_after_one_question() {
        let mut own = own();
        let nothing = view(vec![samples::task("Read the mail", "active", NOW, vec![])]);
        assert!(forget(&nothing, &own).0.is_empty(), "it still goes on");
        let settings = Settings {
            record: true,
            ..Settings::default()
        };
        let recorded = View {
            settings: Arc::new(settings),
            ..nothing
        };
        assert_eq!(forget(&recorded, &own).words(), ["Delete all"], "what they asked for");
        let view = view(vec![done("Shopping", NOW - 60.0)]);
        forget(&view, &own).open("Delete all", &mut own);
        assert_eq!(forget(&view, &own).words(), ["Delete all?"]);
        forget(&view, &own).press("Cancel", &mut own);
        assert_eq!(forget(&view, &own).words(), ["Delete all"]);
        assert!(own.todo.is_empty());
        own.forgets = true;
        forget(&view, &own).press("Delete", &mut own);
        assert!(matches!(own.wishes()[..], [Wish::Forget]));
        assert!(!own.forgets);
        own.forgets = true;
        own.turn_away();
        assert_eq!(forget(&view, &own).words(), ["Delete all"], "they closed it");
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
    fn a_task_says_when_and_how_long() {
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
                 Today 15:03 · Background · 12 s\n\
                 The total is 420 euros."
            ),
            "{said}"
        );
        let one = samples::task("Find a train", "stopped", NOW - 60.0, vec![step("Looked", true)]);
        assert!(words(one).contains("Today 15:03 · Background · Stopped · 12 s\n"));
        let one = samples::task("Find a train", "active", NOW - 60.0, vec![]);
        assert!(words(one).ends_with("Today 15:03 · Background · Goes on"));
    }

    #[test]
    fn a_step_shows_how_long_it_was_and_how_much_of_that_was_the_user() {
        let one = samples::task("Send the invoice", "done", NOW, vec![asked(), step("Looked", true)]);
        let page = task(&view(vec![one]), &own());
        let bar = |step: &str| {
            let row = page
                .0
                .iter()
                .find(|row| row.words == step)
                .expect("a row for each step");
            match row.controls[0].kind {
                Kind::Time(shares) => (&*row.note, &*row.controls[0].name, shares),
                _ => panic!("{step:?} has no line"),
            }
        };
        let (note, spoken, shares) = bar("Clicked \"Send\"");
        assert_eq!((note, shares), ("4.0 s", [0.25, 0.75]));
        assert_eq!(spoken, "Think 0.5 s, act 0.1 s, waited for you 3.0 s and check 0.4 s");
        // The other one is as long as it is next to the longest.
        let [its_own, waited] = bar("Looked").2;
        assert!((its_own - 0.235).abs() < 1e-9 && waited == 0.0, "{its_own}");
    }

    #[test]
    fn steps_of_which_nobody_knows_how_long_they_took_have_no_line() {
        let quick = Step {
            took: [0.0; 6],
            ..step("Looked", true)
        };
        let one = samples::task("Send the invoice", "done", NOW, vec![quick]);
        let page = task(&view(vec![one]), &own());
        let row = page.0.last().expect("the step");
        assert_eq!((&*row.words, &*row.note, row.controls.len()), ("Looked", "", 0));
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
