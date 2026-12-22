//! How far a `scroll` goes.

use std::fmt::{self, Display, Formatter};
use std::sync::LazyLock;

use freefall_text::pattern::{Flags, Pattern, group};
use freefall_text::text::{float, round};

use crate::number::{NUMBER, number};

/// How far a `scroll` goes.
#[derive(Debug, Clone, PartialEq)]
pub enum Reach {
    /// To the right and down, in pixels of the picture.
    Pixels(i64, i64),
    /// So many times as much as can be seen of what scrolls there. Below 0 it goes up.
    Pages(f64),
}

/// What a line has to say, for a model that said something else.
pub(crate) const NEEDED: &str = "scroll needs X Y and how far: down, up, down 2 (pages) or DX DY (pixels)";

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
static PAGES: LazyLock<Pattern> = LazyLock::new(|| {
    let flags = Flags {
        ignore_case: true,
        ..Flags::default()
    };
    Pattern::new(r"(down|up)(?:[\s,]+(\d+(?:\.\d+)?)(?:\s+pages?)?)?", flags)
});

impl Reach {
    /// What a line says after the place. `None`: that is no distance.
    pub(crate) fn read(said: &str) -> Option<Reach> {
        if let Some(found) = PIXELS.whole(said) {
            let far = |i| Some(far(number(group(&found, i))?));
            return Some(Reach::Pixels(far(1)?, far(2)?));
        }
        let found = PAGES.whole(said)?;
        let pages = match group(&found, 2) {
            "" => 1.0,
            pages => (float(pages)? * 100.0).round() / 100.0,
        };
        let is_down = group(&found, 1).eq_ignore_ascii_case("down");
        let is_sane = pages > 0.0 && pages <= MAX_PAGES;
        is_sane.then_some(Reach::Pages(if is_down { pages } else { -pages }))
    }

    /// To the right and down in pixels, for who cannot see what scrolls there. `height`: that of the picture.
    pub fn pixels(&self, height: u32) -> (i64, i64) {
        match *self {
            Reach::Pixels(right, down) => (right, down),
            Reach::Pages(pages) => {
                let far = round(pages.abs() * PAGE * f64::from(height)).clamp(STEP, FARTHEST);
                (0, if pages < 0.0 { -far } else { far })
            }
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
}
