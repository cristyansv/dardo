//! `@"Search button"` and `@t1` in a command line become the place they name.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::LazyLock;
use std::time::Duration;

use freefall_kernel::Frame;
use freefall_lines::links::is_link;
use freefall_lines::{Grammar, Point, Verb, verb_of};
use regex::{Captures, Regex};

use crate::finder::{Finder, Found};
use crate::matching::Fit;

/// What an app or a page brings may come late.
const PATIENCE: Duration = Duration::from_millis(1500);
/// A question about what is there now.
const GLANCE: Duration = Duration::from_millis(600);

/// Pixels this close to something that was found mean it, to each side.
const CLOSE: u64 = 16;

/// The words after these are for an app or for the user: an @ there is an @.
const TEXT_VERBS: [&str; 8] = ["type", "say", "done", "note", "task", "open", "tab", "answer"];

/// Text in quotes, which stays as it is, or a target.
static QUOTES_AND_TARGETS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#""(?:\\.|[^"\\])*"|'[^']*'|@(?:"([^"]+)"|'([^']+)'|t(\d+)\b)"#).expect("the pattern is valid")
});

pub struct Targets {
    finder: Finder,
    /// `t1` is the first one.
    found: RefCell<Vec<Found>>,
    /// The last line opened a page. Until it is there, the browser shows only
    /// its own "Search Tabs" and "Address and search bar".
    page_comes: Cell<bool>,
    /// The screenshot that whoever writes the lines has in front of them.
    shown: RefCell<Option<Rc<Frame>>>,
    by_name: bool,
}

impl Targets {
    pub fn new(finder: Finder) -> Targets {
        Targets {
            finder,
            found: RefCell::default(),
            page_comes: Cell::default(),
            shown: RefCell::default(),
            by_name: false,
        }
    }

    /// The next lines are written with this screenshot in front of them.
    pub fn looks_at(&self, shown: Option<&Rc<Frame>>) {
        self.shown.replace(shown.cloned());
    }

    /// For a model that cannot tell where in a screenshot something is: its
    /// pixels are refused, unless something was found there.
    pub fn by_name(finder: Finder) -> Targets {
        Targets {
            by_name: true,
            ..Targets::new(finder)
        }
    }

    /// Look for something now, and give it a name (`t1`).
    pub async fn find(&self, target: &str) -> Option<(String, Found)> {
        let found = self.finder.find(target, GLANCE, Fit::More, None).await?;
        Some((self.remember(found.clone()), found))
    }

    fn remember(&self, found: Found) -> String {
        self.found.borrow_mut().push(found);
        format!("t{}", self.found.borrow().len())
    }

    /// The line with a place for every target.
    pub async fn put_in(&self, line: &str) -> Result<String, String> {
        let page_comes = self.page_comes.replace(opens_a_page(line));
        let enough = if page_comes { Fit::Exact } else { Fit::More };
        let (mut placed, mut rest) = (String::new(), 0);
        for target in targets_of(line) {
            let whole = target.get(0).expect("a match has its text");
            if is_where_to_go(line, &target) {
                continue;
            }
            let (x, y) = self.place(&target, enough).await?;
            placed += &line[rest..whole.start()];
            placed += &format!("{x} {y}");
            rest = whole.end();
        }
        let line = placed + &line[rest..];
        if self.by_name && self.guesses(&line) {
            return Err(format!(
                "{line:?}: use @\"description\" or a find ref, not raw coordinates"
            ));
        }
        Ok(line)
    }

    /// The line sends the pointer where nothing was found.
    fn guesses(&self, line: &str) -> bool {
        let found = self.found.borrow();
        let is_known = |(x, y): &Point| {
            let is_close = |found: &Found| found.at.0.abs_diff(*x) <= CLOSE && found.at.1.abs_diff(*y) <= CLOSE;
            found.iter().any(is_close)
        };
        !ends(line).iter().all(is_known)
    }

    async fn place(&self, target: &Captures<'_>, enough: Fit) -> Result<Point, String> {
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
        let shown = self.shown.borrow().clone();
        let found = self.finder.find(words, PATIENCE, enough, shown.as_ref()).await;
        let found = found.ok_or_else(|| format!("could not find {words:?} on screen"))?;
        let at = found.at;
        self.remember(found);
        Ok(at)
    }
}

/// The targets that a line has in place of pixels.
fn targets_of(line: &str) -> Vec<Captures<'_>> {
    if verb_of(line).is_none_or(|verb| TEXT_VERBS.contains(&&*verb)) {
        return vec![];
    }
    let parts = QUOTES_AND_TARGETS.captures_iter(line);
    parts.filter(|part| part[0].starts_with('@')).collect()
}

/// `scroll @"Installation"`: that may be far below what can be seen, and the app
/// finds it there.
fn is_where_to_go(line: &str, target: &Captures<'_>) -> bool {
    let whole = target.get(0).expect("a match has its text");
    let is_last = line[whole.end()..].trim().is_empty();
    is_last && target.get(3).is_none() && verb_of(line).is_some_and(|verb| verb == "scroll")
}

/// The line names something by its words, which has to be looked for on the
/// screen.
pub fn has_to_look(line: &str) -> bool {
    targets_of(line).iter().any(|target| target.get(3).is_none())
}

fn opens_a_page(line: &str) -> bool {
    let line = Grammar::default().read(line).and_then(Result::ok);
    line.is_some_and(|line| matches!(line.verb, Verb::Open(name) if is_link(&name)))
}

/// Where a line sends the pointer, when it says so in pixels: once, or the two ends of a drag.
pub fn ends(line: &str) -> Vec<Point> {
    let Some(Ok(line)) = Grammar::default().read(line) else {
        return vec![];
    };
    match line.verb {
        Verb::Click { at, .. } | Verb::Double(at) | Verb::Move(at) | Verb::Scroll { at, .. } => vec![at],
        Verb::Drag { from, to } => vec![from, to],
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use tokio::time::{Instant, sleep};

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
            ("scroll @'search field' down", "scroll 1036 568 down"),
            ("drag @\"search field\" @\"Go\"", "drag 1036 568 1200 568"),
            ("- circle @t1 30", "- circle 1200 568 30"),
            ("press enter", "press enter"),
            ("scroll @\"Usage\"", "scroll @\"Usage\""),
            ("scroll @'Go' @'Usage'", "scroll 1200 568 @'Usage'"),
        ] {
            assert_eq!(targets.put_in(line).await.as_deref(), Ok(placed), "{line}");
        }
        // What was named in a line can be used again.
        assert_eq!(targets.put_in("click @t2").await.as_deref(), Ok("click 1036 568"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_page_that_opens_is_worth_the_wait() {
        let world = World::new();
        let targets = Targets::new(world.finder());
        let bar = || button("Address and search button", 100, 0);
        let link = "open \"https://example.com\"";
        for (before, named, line, waited) in [
            (link, "Search", "click 120 90", 100),
            // The page may still bring one without other words.
            (link, "Search mail", "click 120 90", 600),
            ("press escape", "Search", "click 120 10", 0),
        ] {
            world.desk.shows([bar()]);
            world.push_screen(world.clock.now(), None);
            targets.put_in(before).await.unwrap();
            let start = Instant::now();
            let loads = async {
                sleep(Duration::from_millis(100)).await;
                world.desk.shows([bar(), button(named, 100, 80)]);
                world.push_screen(world.clock.now(), Some((0, 0)));
            };
            let clicks = async {
                assert_eq!(
                    targets.put_in("click @\"Search\"").await.as_deref(),
                    Ok(line),
                    "{before}"
                );
                assert_eq!(start.elapsed().as_millis(), waited, "{before}");
            };
            futures_util::future::join(loads, clicks).await;
        }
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
            "tab \"Ana (@t1) / X\"",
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

    #[test]
    fn knows_what_has_to_be_looked_for() {
        for (line, has_to) in [
            ("click @\"Go\"", true),
            ("drag 1 2 @'Trash'", true),
            ("scroll @\"Usage\"", true),
            ("click @t1", false),
            ("click 1 2", false),
            ("type 'ask @\"Go\"'", false),
        ] {
            assert_eq!(has_to_look(line), has_to, "{line}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_model_that_guesses_pixels_points_only_at_what_was_found() {
        let Targets { finder, .. } = targets();
        let targets = Targets::by_name(finder);
        let guess = |line: &str| {
            Err(format!(
                "{line:?}: use @\"description\" or a find ref, not raw coordinates"
            ))
        };
        assert_eq!(targets.put_in("click 1036 568").await, guess("click 1036 568"));
        targets.find("search field").await.unwrap();
        for line in [
            "click 1036 568",
            "click 1052 552",
            "scroll 1036 568 down",
            "scroll @\"Usage\"",
        ] {
            assert_eq!(targets.put_in(line).await.as_deref(), Ok(line));
        }
        for line in [
            "double 1053 568",
            "move 1036 551",
            "drag 1036 568 1200 568",
            "drag 1 2 1036 568",
        ] {
            assert_eq!(targets.put_in(line).await, guess(line));
        }
        // Both ends count, however each of them is written.
        assert_eq!(targets.put_in("drag @t1 300 300").await, guess("drag 1036 568 300 300"));
        assert_eq!(
            targets.put_in("drag @t1 @\"Go\"").await.as_deref(),
            Ok("drag 1036 568 1200 568")
        );
        // What points at nothing, or only shows, is no guess that can go wrong.
        for line in ["press enter", "wait 300", "type \"click 1 2\"", "circle 300 300 30"] {
            assert_eq!(targets.put_in(line).await.as_deref(), Ok(line));
        }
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
