//! Which orders look as if they had not worked, and why.

mod words;

use std::sync::LazyLock;

use freefall_gate::is_an_answer;
use freefall_text::pattern::Pattern;
use freefall_text::text::lower;
use serde::Serialize;

use self::words::{plain, says_it_failed, wanted, wants_it_again, wants_more};
use crate::{By, Did, End, Entry};

/// In milliseconds after an order was over. What they say later than that is
/// about something else.
const SOON: i64 = 60_000;
/// To the first action, without the time that they were asked whether it may.
const SLOW: i64 = 3_000;

/// Of a line that did not run. The user said so, something else came in between
/// or there was nothing to do, and nothing was wrong with it.
const NO_REFUSAL: [&str; 7] = [
    "skipped:",
    "not run:",
    "interrupted",
    "nothing_to_cancel",
    "(not confirmed)",
    "(stopped by the user)",
    "(the user said something else)",
];

/// Lines that may leave the screen as it is, and have worked.
const UNSEEN: &[&str] = &[
    "(?:copy|move|hold|release|tab) .*",
    r"press (?:tab|shift\+tab|escape|(?:cmd|control)\+[cs])",
];

/// Lines that are done several times in a row.
const REPEATED: &[&str] = &[
    "scroll .*",
    r"press (?:volume|brightness)(?:up|down)",
    r"press (?:next|previous)track",
    r"press (?:\w+\+)*(?:left|right|up|down|pageup|pagedown|tab|space|return|escape|backspace)",
    r"press (?:cmd|control)\+(?:shift\+)?(?:[ntwz=\-\[\]]|plus)",
];

/// Why it looks as if the order had not worked, if it does. The orders after it
/// come along, the next one first.
type Rule = fn(&Entry, &[Entry]) -> Option<String>;

const RULES: [Rule; 7] = [
    failed,
    refused,
    changed_nothing,
    stopped,
    said_again,
    they_said_so,
    slow,
];

/// An order that looks as if it had not worked.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Tried {
    #[serde(flatten)]
    pub order: Entry,
    /// What speaks for that.
    pub because: Vec<String>,
}

/// The newest one first. `orders`: as they are in the record, where a long one
/// comes after those that were over before it.
pub fn tried(mut orders: Vec<Entry>) -> Vec<Tried> {
    orders.sort_by(|one, other| one.at.since(&other.at).cmp(&0));
    let because = |n: usize| {
        let (order, later) = (&orders[n], &orders[n + 1..]);
        RULES.iter().filter_map(|rule| rule(order, later)).collect()
    };
    let because: Vec<Vec<String>> = (0..orders.len()).map(because).collect();
    let all = orders.into_iter().zip(because).rev();
    all.filter(|(_, because)| !because.is_empty())
        .map(|(order, because)| Tried { order, because })
        .collect()
}

fn failed(order: &Entry, _: &[Entry]) -> Option<String> {
    // "Thanks", to somebody at work: it was no order.
    let is_order = order.ended == End::Failed && !is_an_answer(&order.said);
    is_order.then(|| match order.why.as_deref() {
        None | Some("") => "failed".into(),
        Some(why) => format!("failed: {why}"),
    })
}

fn refused(order: &Entry, _: &[Entry]) -> Option<String> {
    let is_refused = |did: &Did| !did.worked() && !did.left_all_as_it_was() && !has_any(did.how(), &NO_REFUSAL);
    let line = left_so(order, is_refused)?.line();
    Some(format!("refused: {line}"))
}

fn changed_nothing(order: &Entry, _: &[Entry]) -> Option<String> {
    static MAY: LazyLock<Pattern> = LazyLock::new(|| any(UNSEEN));
    let is_there = |line: &str| {
        // It was in front already.
        let app = order.app.as_ref().map(|app| format!("open \"{app}\""));
        app.is_some_and(|open| lower(&open) == lower(line))
    };
    let should = |did: &Did| did.left_all_as_it_was() && !MAY.is_whole(did.line()) && !is_there(did.line());
    let line = left_so(order, should)?.line();
    Some(format!("nothing changed after: {line}"))
}

fn stopped(order: &Entry, _: &[Entry]) -> Option<String> {
    let how = match order.ended {
        End::ByEsc => "stopped by Esc",
        End::ByVoice => "stopped by voice",
        End::ByHand => "stopped by hand",
        _ => return None,
    };
    Some(how.into())
}

fn said_again(order: &Entry, later: &[Entry]) -> Option<String> {
    let wants = wanted(&order.said);
    if wants.is_empty() || makes_sense_twice(order) || is_an_answer(&order.said) {
        return None;
    }
    // What made room for another one is taken up again by itself.
    let by_itself = |next: &Entry| next.by == By::Again && order.ended == End::WentOn;
    let again = soon(order, later).find(|next| wanted(&next.said) == wants && !by_itself(next))?;
    Some(format!("said again {} s later", again.at.since(&order.at) / 1000))
}

fn they_said_so(order: &Entry, later: &[Entry]) -> Option<String> {
    // It was for somebody else, or they were asked something and answer it.
    if matches!(order.ended, End::Silent | End::Asked) {
        return None;
    }
    let said = &soon(order, later).find(|next| next.by != By::Again)?.said;
    let says_so = says_it_failed(said) || wants_it_again(said) && !makes_sense_twice(order);
    says_so.then(|| format!("then they said: {said}"))
}

fn slow(order: &Entry, _: &[Entry]) -> Option<String> {
    let took = order.ms.action? - order.ms.waited.unwrap_or(0);
    (took > SLOW).then(|| format!("{:.1} s to the first action", took as f64 / 1000.0))
}

/// The last line that is so, unless a later one did something instead.
fn left_so(order: &Entry, is_so: impl Fn(&Did) -> bool) -> Option<&Did> {
    let last = order.did.iter().rposition(is_so)?;
    let made_good = order.did[last..].iter().any(|did| did.acts() && did.worked());
    (!made_good).then(|| &order.did[last])
}

/// It did something, and that is done several times in a row. What did nothing
/// has no such excuse.
fn makes_sense_twice(order: &Entry) -> bool {
    static LINES: LazyLock<Pattern> = LazyLock::new(|| any(REPEATED));
    let did = || order.did.iter().filter(|did| did.acts());
    let worked = did().next_back().is_some_and(Did::worked);
    worked && (wants_more(&order.said) || did().all(|did| LINES.is_whole(did.line())))
}

/// What they said while they could still have this one in mind.
fn soon<'a>(order: &'a Entry, later: &'a [Entry]) -> impl Iterator<Item = &'a Entry> {
    let is_soon = move |next: &&Entry| next.at.since(&order.at) - order.ms.end <= SOON;
    let soon = later.iter().take_while(is_soon);
    soon.filter(|next| !plain(&next.said).is_empty())
}

/// The whole line is one of these.
fn any(lines: &[&str]) -> Pattern {
    Pattern::plain(&lines.join("|"))
}

fn has_any(text: &str, some: &[&str]) -> bool {
    some.iter().any(|one| text.contains(one))
}

#[cfg(test)]
mod tests;
