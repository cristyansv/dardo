//! One thing that the user asked for: its line in a list, all there is to know
//! of it, and that as a text.

use freefall_app::Wish;
use freefall_app::words::{self, Came};
use freefall_protocol::brain::{By, End, Order, OrderLine};

use super::{capital, with_a_note};
use crate::clock::{Clock, took};
use crate::page::{Mark, Page, Row, button, entry, line, sentence, title};

/// So many letters are a title. More of them are there to be read.
const TITLE: usize = 100;

/// Its line in a list. `when`: what the list does not say of that yet.
pub fn line_of(order: &Order, when: String) -> Row {
    // Nothing is to be said of what is done.
    let mark = sign(order).filter(|sign| *sign == Mark::Failed);
    let row = entry(words::asked(order)).noted(when);
    Row { mark, ..row }
}

/// `None`: it is not done, and nothing went wrong.
fn sign(order: &Order) -> Option<Mark> {
    match order.ended {
        End::Done => Some(Mark::Done),
        End::Failed => Some(Mark::Failed),
        ended if ended.is_stop() => Some(Mark::Failed),
        _ => None,
    }
}

pub fn page_of(order: &Order, clock: &Clock) -> Page {
    let asked = words::asked(order);
    let asked = match asked.chars().count() {
        ..=TITLE => title(asked),
        _ => sentence(asked),
    };
    let text = text(order, clock);
    let copy = button("Copy", move |own| own.copy(text.clone()));
    let again = words::to_say_again(order).map(|said| {
        let said = said.to_owned();
        button("Show what it would do", move |own| {
            own.wish(Wish::Rehearse(said.clone()));
        })
    });
    let buttons = Row {
        controls: [Some(copy), again].into_iter().flatten().collect(),
        ..line("").loose()
    };
    let ended = Row {
        mark: sign(order),
        ..line(words::ended(order)).apart()
    };
    let when = format!("{} {}{}", clock.day_name(order.at), clock.time(order.at), app(order));
    let all = [
        vec![asked, buttons],
        with_a_note(ended, words::why(order).as_deref().map(capital)),
        vec![
            line(began(order)).noted(when),
            line("Took").noted(took(seconds(order.took_ms))),
        ],
        lines(order),
    ];
    Page(all.into_iter().flatten().collect())
}

fn began(order: &Order) -> &'static str {
    match order.by {
        By::Voice => "Said",
        By::Typed => "Typed",
        By::Again => "Started again",
    }
}

/// The one that they had in front of them.
fn app(order: &Order) -> String {
    order.app.iter().map(|app| format!(", in {app}")).collect()
}

/// Each with how long it was after the one before it.
fn lines(order: &Order) -> Vec<Row> {
    let before = [0].into_iter().chain(order.did.iter().map(|line| line.after_ms));
    let lines = order.did.iter().zip(before);
    let mut rows: Vec<Row> = lines
        .flat_map(|(line, before)| one_of_them(line, took(seconds(line.after_ms - before))))
        .collect();
    if let Some(first) = rows.first_mut() {
        *first = first.clone().apart();
    }
    rows
}

fn one_of_them(did: &OrderLine, took: String) -> Vec<Row> {
    let row = line(words::did(did)).noted(took);
    match words::came(did) {
        Came::Done => vec![row.marked(Mark::Done)],
        Came::NothingChanged => with_a_note(row, Some("Nothing changed on the screen".into())),
        Came::NotDone(why) => with_a_note(row.marked(Mark::Failed), Some(capital(&why))),
    }
}

/// For whoever has to find out what went wrong: with every line as it was
/// written, and when it was over.
fn text(order: &Order, clock: &Clock) -> String {
    let why = words::why(order).map(|why| format!(": {why}"));
    let [date, time] = [clock.date_name(order.at), clock.time(order.at)];
    let mut text = vec![
        words::asked(order),
        words::ended(order).to_owned() + &why.unwrap_or_default(),
        format!("{} on {date} at {time}{}", began(order), app(order)),
        format!("Took {}", took(seconds(order.took_ms))),
    ];
    text.extend(order.did.iter().map(|did| {
        let on = did.on.as_ref().map(|on| format!(" on {on}")).unwrap_or_default();
        let OrderLine { line, how, .. } = did;
        format!("{:.2} s  {line}{on} ({how})", seconds(did.after_ms))
    }));
    text.join("\n")
}

fn seconds(milliseconds: i64) -> f64 {
    milliseconds as f64 / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::own::Todo;
    use crate::page::Style;
    use crate::testing::samples::{NOW, did, order, own};

    const AGAIN: &str = "Show what it would do";

    /// The words of every row, with its note and its sign.
    fn read(page: &Page) -> Vec<String> {
        let read = |row: &Row| {
            let sign = match row.mark {
                Some(Mark::Done) => "+",
                Some(Mark::Failed) => "x",
                _ => "",
            };
            let mut read = vec![&*row.words, &*row.note, sign];
            read.retain(|part| !part.is_empty());
            read.join(" ")
        };
        page.0.iter().map(read).collect()
    }

    fn dentist() -> Order {
        Order {
            app: Some("Calendar".into()),
            did: vec![
                did("open \"Calendar\"", None, "ok", 910),
                did("click 712 116", Some("\"New Event\""), "nothing changed", 1550),
                did("type (19 letters)", None, "error: no_echo", 3050),
            ],
            why: Some("no network".into()),
            took_ms: 12_400,
            ..order("Book the dentist", NOW - 60.0, End::Failed)
        }
    }

    #[test]
    fn a_line_says_what_they_asked_for_and_when_and_whether_it_did_not_work() {
        let line = |ended| line_of(&order("Open Notes\nand write", NOW, ended), "15:04".into());
        for (ended, mark) in [
            (End::Done, None),
            (End::Asked, None),
            (End::WentOn, None),
            (End::Failed, Some(Mark::Failed)),
            (End::ByEsc, Some(Mark::Failed)),
            (End::Stopped, Some(Mark::Failed)),
        ] {
            let row = line(ended);
            assert_eq!(
                (&*row.words, &*row.note, row.mark),
                ("Open Notes and write", "15:04", mark),
                "{ended:?}"
            );
            assert!(!row.wraps, "it is one line");
        }
    }

    #[test]
    fn all_there_is_to_know_of_one() {
        let page = page_of(&dentist(), &own().clock);
        assert_eq!(
            read(&page),
            [
                "Book the dentist",
                "",
                "It did not work x",
                "No network",
                "Said Today 15:03, in Calendar",
                "Took 12 s",
                "Opened Calendar 0.9 s +",
                "Clicked \"New Event\" 0.6 s",
                "Nothing changed on the screen",
                "Typed 19 hidden letters 1.5 s x",
                "The terminal does not show the text",
            ]
        );
    }

    #[test]
    fn what_was_only_answered_has_no_lines() {
        let answered = Order {
            by: By::Typed,
            ..order("What time is it?", NOW - 90_000.0, End::Done)
        };
        assert_eq!(
            read(&page_of(&answered, &own().clock)),
            [
                "What time is it?",
                "",
                "It answered you +",
                "Typed Yesterday 14:04",
                "Took 2.4 s"
            ]
        );
    }

    #[test]
    fn it_says_how_it_began() {
        for (by, began) in [
            (By::Voice, "Said"),
            (By::Typed, "Typed"),
            // It had to wait for something else, and went on by itself.
            (By::Again, "Started again"),
        ] {
            let order = Order {
                by,
                ..order("check the box", NOW, End::Done)
            };
            let own = own();
            assert!(read(&page_of(&order, &own.clock)).contains(&format!("{began} Today 15:04")));
            assert!(text(&order, &own.clock).contains(&format!("\n{began} on 22 Dec at 15:04\n")));
        }
    }

    #[test]
    fn a_long_one_is_there_to_be_read() {
        let head = |letters: usize| {
            page_of(&order(&"a".repeat(letters), NOW, End::Done), &own().clock)
                .0
                .remove(0)
        };
        assert_eq!(head(100).style, Style::Title);
        let long = head(101);
        assert_eq!((long.style, long.wraps), (Style::Body, true));
    }

    #[test]
    fn it_can_be_copied_into_a_report() {
        let mut own = own();
        page_of(&dentist(), &own.clock).press("Copy", &mut own);
        let [Todo::Copy(text)] = &own.todo[..] else {
            panic!("it is copied")
        };
        assert_eq!(
            text.lines().collect::<Vec<_>>(),
            [
                "Book the dentist",
                "It did not work: no network",
                "Said on 22 Dec at 15:03, in Calendar",
                "Took 12 s",
                "0.91 s  open \"Calendar\" (ok)",
                "1.55 s  click 712 116 on \"New Event\" (nothing changed)",
                "3.05 s  type (19 letters) (error: no_echo)",
            ]
        );
    }

    #[test]
    fn it_can_be_shown_again_when_its_words_are_there() {
        let mut own = own();
        let page = |said: &str| page_of(&order(said, NOW, End::Done), &own.clock);
        assert!(!page("(22 letters)").has(AGAIN), "nobody knows what they said");
        let page = page("Send the invoice");
        page.press(AGAIN, &mut own);
        assert!(matches!(&own.wishes()[..], [Wish::Rehearse(said)] if said == "Send the invoice"));
    }
}
