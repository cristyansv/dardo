//! The parts of a page: the heading that comes next, and what has some words.

use freefall_lines::Reach;
use freefall_system::{Attribute, Facts, Handle, Rect};
use freefall_text::text::{lower, squash};
use freefall_text::unicode::without_marks;

use crate::view::{DEEP, PAGE, View, is_in_view};

const HEADING: &str = "AXHeading";
const TEXT: &str = "AXStaticText";

/// The most that a browser finds in a page.
const MOST: usize = 1000;

/// The most elements to look at one by one, in an app that has no search.
const WALKED: usize = 1000;

/// These say where else to go or what else there is, also in headings, and
/// many stay where they are while the page moves.
const ASIDE: [&str; 4] = [
    "AXLandmarkNavigation",
    "AXLandmarkComplementary",
    "AXApplicationDialog",
    "AXApplicationAlertDialog",
];

/// The foot of a page is none of its sections. Somebody may still ask for what
/// it says.
const FOOT: &str = "AXLandmarkContentInfo";

/// A heading this close to the top is where the reader is: they came to it, or
/// it stands right under the one they came to.
const HERE: f64 = 64.0;

/// Something as narrow is for screen readers only.
const NARROW: f64 = 2.0;

/// What is to come to the height `top`. `None`: there is no such part.
pub fn find(view: &View, reach: &Reach, top: f64) -> Option<Handle> {
    let is_further = |heading: &Handle, way: f64| {
        let is_it = |area: Rect| {
            let least = if is_in_view(area) { HERE } else { 0.0 };
            area.w > NARROW && (area.y - top) * way > least
        };
        let area = heading.facts().and_then(|facts| facts.area);
        area.is_some_and(is_it) && !is_in(heading, &ASIDE) && !is_in(heading, &[FOOT])
    };
    let mut headings = headings(view).into_iter();
    match reach {
        Reach::NextSection => headings.find(|heading| is_further(heading, 1.0)),
        Reach::PreviousSection => headings.rfind(|heading| is_further(heading, -1.0)),
        Reach::Words(words) => best(headings, words).or_else(|| text(view, words)),
        _ => None,
    }
}

fn headings(view: &View) -> Vec<Handle> {
    match view.what.headings(MOST) {
        Ok(Some(found)) => found,
        _ => walk(view, |_, facts| facts.role == HEADING),
    }
}

/// The first of those that the words fit best.
fn best(headings: impl DoubleEndedIterator<Item = Handle>, words: &str) -> Option<Handle> {
    let wanted: Vec<String> = words.split('|').map(plain).collect();
    let fit = |name: &String, words: &String| match name.find(words.as_str())? {
        _ if name == words => Some(3),
        0 => Some(2),
        _ => Some(1),
    };
    let fits = |heading: Handle| {
        let facts = heading.facts()?;
        let names = [plain(&facts.title), plain(&facts.label)];
        let fits = names
            .iter()
            .flat_map(|name| wanted.iter().map(move |words| fit(name, words)));
        Some((fits.flatten().max()?, heading))
    };
    let fitting = headings.rev().filter_map(fits);
    let of_the_page = fitting.filter(|(_, heading)| !is_in(heading, &ASIDE));
    of_the_page.max_by_key(|(fit, _)| *fit).map(|(_, heading)| heading)
}

/// Something else with the words in it.
fn text(view: &View, words: &str) -> Option<Handle> {
    let find = |words: &str| match view.what.search("AXAnyTypeSearchKey", Some(words), MOST) {
        Ok(Some(found)) => found,
        _ => walk(view, |element, facts| {
            let has = |text: &str| plain(text).contains(&plain(words));
            has(&facts.title) || facts.role == TEXT && element.value().is_some_and(|text| has(&text))
        }),
    };
    let mut found = words.split('|').flat_map(|words| find(words.trim()));
    found.find(|element| !is_in(element, &ASIDE))
}

/// In small letters and without accents: a page and a model write as they
/// like.
fn plain(text: &str) -> String {
    without_marks(&lower(&squash(text)))
}

/// Whether it is in one of these parts of its page.
fn is_in(element: &Handle, landmarks: &[&str]) -> bool {
    let around = element.clone().outwards().take(DEEP).map(|(_, facts)| facts);
    let mut inside = around.take_while(|facts| facts.role != PAGE);
    inside.any(|facts| landmarks.contains(&&*facts.subrole))
}

/// In the order of the page.
fn walk(view: &View, is_wanted: impl Fn(&Handle, &Facts) -> bool) -> Vec<Handle> {
    let (mut found, mut left) = (vec![], vec![view.what.clone()]);
    for _ in 0..WALKED {
        let Some(element) = left.pop() else { break };
        let Some((facts, children)) = element.facts_and("AXChildren") else {
            continue;
        };
        if is_wanted(&element, &facts) {
            found.push(element);
        }
        let children = children.and_then(Attribute::elements).unwrap_or_default();
        left.extend(children.into_iter().rev());
    }
    found
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use freefall_system::testing::FakeElement;

    use super::*;

    const SEEN: Rect = Rect::new(0.0, 100.0, 800.0, 600.0);
    /// What was asked for last is there.
    const TOP: f64 = 160.0;

    fn heading(title: &str, y: f64, h: f64) -> Arc<FakeElement> {
        let heading = FakeElement::new(HEADING).titled(title);
        heading.placed(Rect::new(300.0, y, 400.0, h))
    }

    /// As Chrome tells of it: what is out of view lies as one pixel at the edge.
    fn content() -> Vec<Arc<FakeElement>> {
        let text = FakeElement::new(TEXT).holding("Prices are in euros");
        vec![
            heading("Overview", 100.0, 1.0),
            heading("Setup", 100.0, 1.0),
            heading("Instalación", TOP + 1.0, 30.0),
            heading("On a Mac", TOP + 50.0, 20.0),
            heading("Skip", 400.0, 20.0).placed(Rect::new(300.0, 400.0, 1.0, 20.0)),
            heading("First usage", 450.0, 30.0),
            text.placed(Rect::new(300.0, 600.0, 90.0, 20.0)),
            heading("Usage", 699.0, 1.0),
            heading("Usage, in depth", 699.0, 1.0),
        ]
    }

    /// The menu beside it has headings too, and so has its foot.
    fn page(content: &[Arc<FakeElement>], can_search: bool) -> View {
        let part = |landmark: &str, inside: &[Arc<FakeElement>]| {
            let part = FakeElement::new("AXGroup").with("AXSubrole", Attribute::Text(landmark.into()));
            part.around(inside)
        };
        let menu = [heading("Usage of the menu", 300.0, 20.0)];
        let foot = [heading("Contact", 699.0, 1.0)];
        let all = [&menu[..], content, &foot].concat();
        let parts = [
            part("AXLandmarkNavigation", &menu),
            part("AXLandmarkMain", content),
            part(FOOT, &foot),
        ];
        let page = FakeElement::new(PAGE).placed(SEEN).around(&parts);
        let all = all.into_iter().map(|part| part as Handle).collect();
        let page = match can_search {
            true => page.with("AXUIElementsForSearchPredicate", Attribute::Elements(all)),
            false => page,
        };
        View { what: page, seen: SEEN }
    }

    fn found(view: &View, reach: Reach, top: f64) -> Option<String> {
        let part = find(view, &reach, top)?;
        part.text("AXTitle").or(part.value())
    }

    #[test]
    fn a_section_is_the_next_heading_that_is_really_further() {
        for can_search in [true, false] {
            let last = page(&[heading("Usage", TOP, 30.0)], can_search);
            assert_eq!(found(&last, Reach::NextSection, TOP), None, "the foot is none");
            let view = page(&content(), can_search);
            for (top, next, previous) in [
                (TOP, Some("First usage"), Some("Setup")),
                (TOP - 60.0, Some("On a Mac"), None),
                (450.0, Some("Usage"), Some("On a Mac")),
                (699.0, None, Some("First usage")),
            ] {
                assert_eq!(found(&view, Reach::NextSection, top).as_deref(), next, "{top}");
                assert_eq!(found(&view, Reach::PreviousSection, top).as_deref(), previous, "{top}");
            }
        }
    }

    #[test]
    fn words_are_looked_for_in_the_headings_first() {
        for can_search in [true, false] {
            let view = page(&content(), can_search);
            let found = |words: &str| found(&view, Reach::Words(words.into()), TOP);
            for (words, title) in [
                ("usage", "Usage"),
                ("USAGE, in", "Usage, in depth"),
                ("first", "First usage"),
                ("Installation|instalacion", "Instalación"),
                ("Prices", "Prices are in euros"),
                ("contact", "Contact"),
            ] {
                assert_eq!(found(words).as_deref(), Some(title), "{words}");
            }
            assert_eq!(found("of the menu"), None, "only the menu has it");
            assert_eq!(found("refunds"), None);
        }
    }

    #[test]
    fn a_page_without_headings_has_no_sections() {
        let what = FakeElement::new("AXScrollArea").placed(SEEN);
        let view = View { what, seen: SEEN };
        assert_eq!(found(&view, Reach::NextSection, TOP), None);
        assert_eq!(found(&view, Reach::Words("usage".into()), TOP), None);
    }
}
