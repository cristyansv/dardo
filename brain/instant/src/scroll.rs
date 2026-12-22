//! Scrolling, by as much as was said.

use freefall_lines::Reach;
use freefall_text::text::{int, lower, split, strip};

use crate::orders::is_browser;
use crate::pattern::fits;

/// "A bit", in pages.
pub const A_BIT: f64 = 0.33;
const HALF: f64 = 0.5;
const A_LOT: f64 = 3.0;
const MAX_PAGES: i64 = 10;
/// A page more. Not "next page": that is also a button.
pub const ANOTHER_PAGE: &[&str] = &["another [full] page|screen", "one more [full] page|screen"];
/// Three lines of a page, in pixels of a frame.
const NOTCH: i64 = 120;
const MAX_NOTCHES: i64 = 30;

/// "scroll down two pages", "haz scroll hacia arriba", "baja un poco". How
/// much is a page when nobody says. `alone`: "baja" and nothing else is about
/// the page too.
pub fn scroll(words: &[&str], little: bool, alone: bool) -> Option<Reach> {
    if !little && ANOTHER_PAGE.iter().any(|pattern| fits(pattern, words)) {
        return Some(Reach::Pages(1.0));
    }
    let (verb, way, amount): (_, _, &[&str]) = match words {
        ["haz", "scroll"] | ["sigue", "bajando"] | ["keep", "scrolling"] | ["scroll", "more"] => {
            ("scroll", "down", &[])
        }
        ["sigue", "subiendo"] => ("scroll", "up", &[]),
        ["haz", "scroll", "hacia" | "para", way, amount @ ..] | ["haz", "scroll", way, amount @ ..] => {
            ("scroll", *way, amount)
        }
        ["keep", "scrolling" | "going", way] => ("scroll", *way, &[]),
        ["baja", amount @ ..] => ("go", "down", amount),
        ["sube", amount @ ..] => ("go", "up", amount),
        [verb, way, amount @ ..] => (*verb, *way, amount),
        _ => return None,
    };
    let down = match way {
        "down" | "abajo" => 1,
        "up" | "arriba" => -1,
        _ => return None,
    };
    let pages = |pages: f64| Some(Reach::Pages(pages * down as f64));
    let by_notches = || Some(Reach::Pixels(0, notches(amount)? * NOTCH * down));
    match (verb, amount) {
        ("scroll" | "go", [] | ["more" | "mas"]) if little => pages(A_BIT),
        _ if little => None,
        ("scroll", []) | ("scroll" | "go", ["more" | "mas"]) => pages(1.0),
        ("go", []) if alone => pages(1.0),
        ("page" | "pagina", []) => pages(1.0),
        ("scroll", ["a", "lot"] | ["mucho"]) => pages(A_LOT),
        ("scroll", _) => said_pages(amount).and_then(pages).or_else(by_notches),
        ("go" | "move", _) => pages(said_pages(amount)?),
        _ => None,
    }
}

/// "half a page", "by 2 full screens", "dos páginas", "tres veces".
fn said_pages(amount: &[&str]) -> Option<f64> {
    let [amount @ .., last] = amount else {
        return None;
    };
    let is_page = matches!(
        *last,
        "page" | "pages" | "screen" | "screens" | "pagina" | "paginas" | "pantalla" | "pantallas"
    );
    let is_times = matches!(*last, "times" | "veces");
    let count = match amount.strip_prefix(&["by"]).unwrap_or(amount) {
        ["half" | "media"] | ["half", "a"] | ["half", "of", "a"] if is_page => return Some(HALF),
        [count, "full" | "whole" | "entire"] if is_page => *count,
        [count] if is_page || is_times => *count,
        _ => return None,
    };
    let count = match count {
        "a" | "one" | "una" | "otra" => 1,
        "two" | "dos" => 2,
        "three" | "tres" => 3,
        "four" | "cuatro" => 4,
        "five" | "cinco" => 5,
        digits => int(digits)?,
    };
    (1..=MAX_PAGES).contains(&count).then_some(count as f64)
}

/// "5", "by 3 steps".
fn notches(amount: &[&str]) -> Option<i64> {
    match amount.strip_prefix(&["by"]).unwrap_or(amount) {
        [count] | [count, "notches" | "steps" | "lines"] => {
            int(count).filter(|count| (1..=MAX_NOTCHES).contains(count))
        }
        _ => None,
    }
}

/// Whether the app shows something to read. Then whoever says "baja" to the
/// open microphone means the page. Elsewhere it may be for somebody on the
/// stairs.
pub fn is_to_read(app: &str) -> bool {
    let name = lower(strip(app));
    is_browser(app)
        || matches!(
            split(&name).as_slice(),
            ["preview"
                | "pages"
                | "textedit"
                | "notes"
                | "notas"
                | "books"
                | "libros"
                | "skim"
                | "notion"
                | "obsidian"]
                | ["vista", "previa"]
                | ["pdf", "expert"]
                | ["microsoft", "word"]
                | ["adobe", "acrobat", ..]
        )
}
