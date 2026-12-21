//! `@"Search button"` and `@t1` in a command line become the place they name.

use std::cell::RefCell;
use std::sync::LazyLock;
use std::time::Duration;

use freefall_lines::verb_of;
use regex::{Captures, Regex};

use crate::finder::{Finder, Found};

/// An action may come right after the one that brings its target.
const PATIENCE: Duration = Duration::from_millis(1500);
/// A question about what is there now.
const GLANCE: Duration = Duration::from_millis(600);

/// The words after these are for an app or for the user: an @ there is an @.
const TEXT_VERBS: [&str; 7] = ["type", "say", "done", "note", "task", "open", "answer"];

/// Text in quotes, which stays as it is, or a target.
static QUOTES_AND_TARGETS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#""(?:\\.|[^"\\])*"|'[^']*'|@(?:"([^"]+)"|'([^']+)'|t(\d+)\b)"#).expect("the pattern is valid")
});

pub struct Targets {
    finder: Finder,
    /// `t1` is the first one.
    found: RefCell<Vec<Found>>,
}

impl Targets {
    pub fn new(finder: Finder) -> Targets {
        Targets {
            finder,
            found: RefCell::default(),
        }
    }

    /// Look for something now, and give it a name (`t1`).
    pub async fn find(&self, target: &str) -> Option<(String, Found)> {
        let found = self.finder.find(target, GLANCE).await?;
        Some((self.remember(found.clone()), found))
    }

    fn remember(&self, found: Found) -> String {
        self.found.borrow_mut().push(found);
        format!("t{}", self.found.borrow().len())
    }

    /// The line with a place for every target.
    pub async fn put_in(&self, line: &str) -> Result<String, String> {
        if verb_of(line).is_none_or(|verb| TEXT_VERBS.contains(&&*verb)) {
            return Ok(line.to_owned());
        }
        let (mut placed, mut rest) = (String::new(), 0);
        for target in QUOTES_AND_TARGETS.captures_iter(line) {
            let whole = target.get(0).expect("a match has its text");
            if whole.as_str().starts_with('@') {
                let (x, y) = self.place(&target).await?;
                placed += &line[rest..whole.start()];
                placed += &format!("{x} {y}");
                rest = whole.end();
            }
        }
        Ok(placed + &line[rest..])
    }

    async fn place(&self, target: &Captures<'_>) -> Result<(i64, i64), String> {
        if let Some(number) = target.get(3) {
            let found = self.found.borrow();
            let known = number
                .as_str()
                .parse::<usize>()
                .ok()
                .and_then(|n| found.get(n.checked_sub(1)?));
            return known
                .map(|found| found.at)
                .ok_or_else(|| format!("unknown ref t{}", number.as_str()));
        }
        let words = target
            .get(1)
            .or(target.get(2))
            .expect("one of the three matched")
            .as_str();
        let found = self.finder.find(words, PATIENCE).await;
        let found = found.ok_or_else(|| format!("could not find {words:?} on screen"))?;
        let at = found.at;
        self.remember(found);
        Ok(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{World, button};

    /// A screen with a search field at 1036,568 and a button at 1200,568.
    fn targets() -> Targets {
        let world = World::new();
        world
            .desk
            .shows([button("Search field", 1016, 558), button("Go", 1180, 558)]);
        Targets::new(world.finder())
    }

    #[tokio::test(start_paused = true)]
    async fn every_target_of_a_line_becomes_a_place() {
        let targets = targets();
        assert_eq!(targets.find("Go").await.unwrap().0, "t1");
        for (line, placed) in [
            ("click @t1", "click 1200 568"),
            ("click @\"search field\"", "click 1036 568"),
            ("scroll @'search field' 0 5", "scroll 1036 568 0 5"),
            ("drag @\"search field\" @\"Go\"", "drag 1036 568 1200 568"),
            ("- circle @t1 30", "- circle 1200 568 30"),
            ("press enter", "press enter"),
        ] {
            assert_eq!(targets.put_in(line).await.as_deref(), Ok(placed), "{line}");
        }
        // What was named in a line can be used again.
        assert_eq!(targets.put_in("click @t2").await.as_deref(), Ok("click 1036 568"));
    }

    #[tokio::test(start_paused = true)]
    async fn text_keeps_its_signs() {
        let targets = targets();
        targets.find("Go").await.unwrap();
        for line in [
            "type \"alice@t1\"",
            "type \"bob@t99, hi\"",
            "type \"ping @t1\"",
            "type 'ask @\"Go\"'",
            "type mail @t1",
            "write mail @t1",
            "1. say \"Look at @t1\"",
            "open https://example.com/@t1",
            "point \"see @t1\"",
            "label 1 2 \"a \\\" @t1\"",
        ] {
            assert_eq!(targets.put_in(line).await.as_deref(), Ok(line));
        }
        assert_eq!(
            targets.put_in("point @t1 \"Press here, not @t2\"").await.as_deref(),
            Ok("point 1200 568 \"Press here, not @t2\"")
        );
    }

    #[tokio::test(start_paused = true)]
    async fn says_which_target_is_not_there() {
        let targets = targets();
        for (line, why) in [
            ("click @t9", "unknown ref t9"),
            ("click @t0", "unknown ref t0"),
            ("drag @\"Go\" @\"Trash\"", "could not find \"Trash\" on screen"),
        ] {
            assert_eq!(targets.put_in(line).await, Err(why.into()), "{line}");
        }
    }
}
