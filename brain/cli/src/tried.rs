//! `freefall tried`: what the user asked for lately, where it looks as if that
//! had not worked.

use freefall_data::{By, Entry, Moment, Record, Tried as Order, tried};
use freefall_kernel::config::Env;

use crate::args::Tried;
use crate::{Failure, tell};

pub fn run(args: Tried, env: Env) -> Result<(), Failure> {
    let config = args.settings.load(env)?;
    let record = Record::in_folder(&config.data_dir);
    let orders = record.all()?;
    if orders.is_empty() {
        let file = record.path().display();
        let why = format!("no orders in {file}: the app writes them down once you turn that on in its settings");
        return Err(Failure::Other(why));
    }
    let since = args.since.unwrap_or(i64::MAX);
    for line in lines(orders, since, args.json, &Moment::now()) {
        tell(line);
    }
    Ok(())
}

/// `since`: only of the last so many milliseconds. What came right after them
/// can still say how an older one went.
fn lines(orders: Vec<Entry>, since: i64, json: bool, now: &Moment) -> Vec<String> {
    let is_young = |order: &Entry| now.since(&order.at) <= since;
    let all = orders.iter().filter(|order| is_young(order)).count();
    let mut listed = tried(orders);
    listed.retain(|tried| is_young(&tried.order));
    if json {
        let line = |tried: &Order| serde_json::to_string(tried).expect("it is made of words and numbers");
        return listed.iter().map(line).collect();
    }
    let count = format!("{} of {all} orders look as if they had not worked", listed.len());
    listed.iter().map(told).chain([count]).collect()
}

/// For somebody who reads one after another, with a free line after each.
fn told(Order { order, because }: &Order) -> String {
    let at = order.at.to_string().replace('T', " ");
    let said = match &*order.said {
        "" => "(no words)".into(),
        said => format!("“{}”", shown(said)),
    };
    let by = match order.by {
        By::Voice => "said",
        By::Typed => "typed",
        By::Again => "once more",
    };
    let app = order.app.iter().map(|app| shown(app));
    let app: String = app.map(|app| format!(", in {app}")).collect();
    let mut told = format!("{}  {said}  {by}{app}\n", &at[..23]);
    for did in &order.did {
        let line = shown(&did.to_string());
        told += &format!("  {:>6.2} s  {line}\n", did.ms() as f64 / 1000.0);
    }
    told + &format!("  -> {}\n", shown(&because.join("; ")))
}

/// In one line. A name can come from a page, which steers no terminal.
fn shown(text: &str) -> String {
    let parts = text.split(|c: char| c.is_whitespace() || c.is_control());
    parts.filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use freefall_kernel::config::Env;
    use tempfile::TempDir;

    use super::*;
    use crate::args::{Command, parse};

    const FIRST: &str = concat!(
        r#"{"at":"2026-12-23T09:00:00.120+01:00","said":"Send it.","by":"voice","app":"Mail","#,
        r#""did":[{"line":"press return","on":"textarea \"Message\"","how":"nothing changed","ms":610}],"#,
        r#""ended":"done","ms":{"action":610,"end":2300}}"#
    );
    const SECOND: &str = r#"{"at":"2026-12-23T10:00:00.007+01:00","said":"","by":"voice","did":[],"ended":"failed","why":"No speech heard","ms":{"end":340}}"#;
    const FINE: &str = r#"{"at":"2026-12-23T10:30:00.000+01:00","said":"next tab","by":"typed","did":[],"ended":"done","ms":{"end":9}}"#;

    fn orders() -> Vec<Entry> {
        [FIRST, SECOND, FINE]
            .map(|line| serde_json::from_str(line).unwrap())
            .into()
    }

    fn at(moment: &str) -> Moment {
        moment.parse().unwrap()
    }

    #[test]
    fn a_person_reads_when_it_was_what_was_done_and_why_it_is_there() {
        let now = at("2026-12-23T11:00:00.000+01:00");
        let told = lines(orders(), i64::MAX, false, &now).join("\n");
        let expected = "\
2026-12-23 10:00:00.007  (no words)  said
  -> failed: No speech heard

2026-12-23 09:00:00.120  “Send it.”  said, in Mail
    0.61 s  press return on textarea \"Message\" (nothing changed)
  -> nothing changed after: press return

2 of 3 orders look as if they had not worked";
        assert_eq!(told, expected);
        let lately = lines(orders(), 61 * 60_000, false, &now);
        assert_eq!(
            (lately.len(), &*lately[1]),
            (2, "1 of 2 orders look as if they had not worked")
        );
    }

    #[test]
    fn an_order_of_several_lines_or_with_codes_in_it_is_shown_in_one_line() {
        let mut order = orders().remove(1);
        order.said = "tidy\n up".into();
        order.app = Some("Mail\u{1b}[2J".into());
        let told = lines(vec![order], i64::MAX, false, &Moment::now());
        let first = told[0].lines().next();
        assert_eq!(first, Some("2026-12-23 10:00:00.007  “tidy up”  said, in Mail [2J"));
    }

    #[test]
    fn a_program_reads_a_line_for_each() {
        let told = lines(orders(), i64::MAX, true, &at("2026-12-23T11:00:00.000+01:00"));
        let told: Vec<serde_json::Value> = told.iter().map(|line| serde_json::from_str(line).unwrap()).collect();
        assert_eq!(told.len(), 2);
        assert_eq!(
            (&told[1]["said"], &told[1]["because"][0]),
            (&"Send it.".into(), &"nothing changed after: press return".into())
        );
    }

    #[test]
    fn who_has_no_record_hears_how_to_get_one() {
        let home: TempDir = tempfile::tempdir().unwrap();
        let env: Env = [("HOME".to_owned(), home.path().to_str().unwrap().to_owned())]
            .into_iter()
            .collect();
        let Ok(Command::Tried(args)) = parse(&["tried".into()]) else {
            panic!("not tried")
        };
        let told = run(args, env);
        assert!(
            matches!(&told, Err(Failure::Other(why)) if why.contains("record.jsonl")),
            "{told:?}"
        );
    }
}
