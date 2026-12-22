//! How far a `scroll` goes.

use std::fmt::{self, Display, Formatter};
use std::sync::LazyLock;

use freefall_text::pattern::{Flags, Pattern, group};
use freefall_text::text::{float, lower, round, squash};

use crate::number::{NUMBER, number};
use crate::quotes::{is_quoted, quote, unquote};

/// How far a `scroll` goes.
#[derive(Debug, Clone, PartialEq)]
pub enum Reach {
    /// To the right and down, in pixels of the picture.
    Pixels(i64, i64),
    /// So many times as much as can be seen of what scrolls there. Below 0 it goes up.
    Pages(f64),
    /// To where it begins, or ends.
    Top,
    Bottom,
    /// What comes to the top of what can be seen: the heading after the one that is there, or before it.
    NextSection,
    PreviousSection,
    /// Or what has these words, however far it is.
    Words(String),
}

/// What a line has to say, for a model that said something else.
pub(crate) const NEEDED: &str = "scroll needs X Y and how far: down, up, down 2 (pages), top, bottom, next section, \
                                 \"words to go to\" or DX DY (pixels)";

const MAX_PAGES: f64 = 50.0;
/// The least that means pixels. A model that asks for less means steps of a wheel.
pub const MIN_SCROLLED: i64 = 31;
/// Pixels of a step.
const STEP: i64 = 120;
/// A page as a share of the height of the picture, for who cannot see what scrolls. A window under its bars shows
/// more than that, so no text is left out.
const PAGE: f64 = 0.7;
/// The most pixels that every app takes in one line: more do not fit into a wheel of Windows.
const FARTHEST: i64 = 30_000;

static PIXELS: LazyLock<Pattern> = LazyLock::new(|| Pattern::plain(&format!(r"({NUMBER})[\s,]+({NUMBER})(?:\s.*)?")));
static PAGES: LazyLock<Pattern> = LazyLock::new(|| in_any_case(r"(down|up)(?:[\s,]+(\d+(?:\.\d+)?)(?:\s+pages?)?)?"));
static TO: LazyLock<Pattern> = LazyLock::new(|| in_any_case(r"(?:(?:down|up)\s+)?to\s+(.+)"));
static PLACES: LazyLock<Pattern> =
    LazyLock::new(|| in_any_case(r"(?:the\s+)?(top|start|bottom|end|next|previous)(?:\s+(?:section|heading|part))?"));

fn in_any_case(pattern: &str) -> Pattern {
    let flags = Flags {
        ignore_case: true,
        ..Flags::default()
    };
    Pattern::new(pattern, flags)
}

impl Reach {
    /// What a line says after the place. `None`: that is no distance.
    pub(crate) fn read(said: &str) -> Option<Reach> {
        if let Some(found) = PIXELS.whole(said) {
            let far = |i| Some(far(number(group(&found, i))?));
            return Some(Reach::Pixels(far(1)?, far(2)?));
        }
        if let Some(found) = PAGES.whole(said) {
            let pages = match group(&found, 2) {
                "" => 1.0,
                pages => (float(pages)? * 100.0).round() / 100.0,
            };
            let is_down = group(&found, 1).eq_ignore_ascii_case("down");
            let is_sane = pages > 0.0 && pages <= MAX_PAGES;
            return is_sane.then_some(Reach::Pages(if is_down { pages } else { -pages }));
        }
        let place = TO.whole(said);
        let place = place.as_ref().map_or(said, |found| group(found, 1));
        if let Some(found) = PLACES.whole(place) {
            return Some(match lower(group(&found, 1)).as_str() {
                "top" | "start" => Reach::Top,
                "bottom" | "end" => Reach::Bottom,
                "next" => Reach::NextSection,
                _ => Reach::PreviousSection,
            });
        }
        // `@"Installation"`, as in the lines that point at something.
        let words = place.strip_prefix('@').unwrap_or(place);
        let words = is_quoted(words).then(|| squash(&unquote(words)))?;
        (!words.is_empty()).then_some(Reach::Words(words))
    }

    /// To the right and down in pixels, for who cannot see what scrolls there. `height`: that of the picture.
    pub fn pixels(&self, height: u32) -> (i64, i64) {
        let pages = |pages: f64| {
            let far = round(pages.abs() * PAGE * f64::from(height)).clamp(STEP, FARTHEST);
            (0, if pages < 0.0 { -far } else { far })
        };
        match *self {
            Reach::Pixels(right, down) => (right, down),
            Reach::Pages(count) => pages(count),
            Reach::Top => (0, -FARTHEST),
            Reach::Bottom => (0, FARTHEST),
            Reach::PreviousSection => pages(-1.0),
            Reach::NextSection | Reach::Words(_) => pages(1.0),
        }
    }
}

fn far(number: i64) -> i64 {
    match number.abs() {
        0..MIN_SCROLLED => number * STEP,
        _ => number,
    }
}

impl Display for Reach {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Reach::Pixels(right, down) => write!(f, "{right} {down}"),
            Reach::Pages(pages) => {
                f.write_str(if *pages < 0.0 { "up" } else { "down" })?;
                match pages.abs() {
                    1.0 => Ok(()),
                    pages => write!(f, " {pages}"),
                }
            }
            Reach::Top => f.write_str("top"),
            Reach::Bottom => f.write_str("bottom"),
            Reach::NextSection => f.write_str("next section"),
            Reach::PreviousSection => f.write_str("previous section"),
            Reach::Words(words) => f.write_str(&quote(words)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_less_than_the_picture_shows() {
        for (pages, height, pixels) in [
            (1.0, 800, 560),
            (-2.0, 800, -1120),
            (0.33, 800, 185),
            (0.33, 80, 120),
            (-0.33, 80, -120),
            (-50.0, 1600, -30_000),
        ] {
            assert_eq!(Reach::Pages(pages).pixels(height), (0, pixels), "{pages} of {height}");
        }
        assert_eq!(Reach::Pixels(-40, 7).pixels(800), (-40, 7));
    }

    #[test]
    fn who_cannot_look_for_a_place_goes_its_way_by_a_page() {
        let page = Reach::Pages(1.0).pixels(800);
        assert_eq!(Reach::NextSection.pixels(800), page);
        assert_eq!(Reach::Words("Usage".into()).pixels(800), page);
        assert_eq!(Reach::PreviousSection.pixels(800), (0, -page.1));
        assert_eq!(
            (Reach::Top.pixels(800), Reach::Bottom.pixels(800)),
            ((0, -30_000), (0, 30_000))
        );
    }
}
