//! Scrolling, by as much as was said.

use freefall_text::text::int;

use crate::Intent;
use crate::pattern::fits;

/// As far as the last time, or a page. Not "next page": that is also a button.
pub const ANOTHER_PAGE: &[&str] = &["another [full] page|screen", "one more [full] page|screen"];
/// Three lines of a page, in pixels of a frame.
const NOTCH: i64 = 120;
const MAX_NOTCHES: i64 = 30;
const MAX_PAGES: i64 = 10;

/// "scroll down two pages", "haz scroll hacia arriba", "baja" and a bit.
pub fn scroll(words: &[&str], little: bool) -> Option<Intent> {
    if !little && ANOTHER_PAGE.iter().any(|pattern| fits(pattern, words)) {
        return Some(Intent::ScrollPages(1.0));
    }
    let (verb, way, amount): (_, _, &[&str]) = match words {
        ["haz", "scroll"] | ["sigue", "bajando"] => ("scroll", "down", &[]),
        ["sigue", "subiendo"] => ("scroll", "up", &[]),
        ["haz", "scroll", "hacia" | "para", way, amount @ ..] | ["haz", "scroll", way, amount @ ..] => {
            ("scroll", *way, amount)
        }
        ["baja", amount @ ..] => ("baja", "down", amount),
        ["sube", amount @ ..] => ("sube", "up", amount),
        [verb, way, amount @ ..] => (*verb, *way, amount),
        _ => return None,
    };
    let down = match way {
        "down" | "abajo" => 1,
        "up" | "arriba" => -1,
        _ => return None,
    };
    let by_pages = || Some(Intent::ScrollPages(pages(amount)? * down as f64));
    let by_notches = || {
        let dy = notches(amount, little)? * NOTCH * down;
        Some(Intent::Scroll { dx: 0, dy })
    };
    match verb {
        "scroll" if little => by_notches(),
        "scroll" => by_pages().or_else(by_notches),
        // Alone, somebody else may be told to go up or down.
        "baja" | "sube" if little || amount == ["mas"] => by_notches(),
        "go" | "move" | "baja" | "sube" if !little => by_pages(),
        "page" | "pagina" if amount.is_empty() && !little => Some(Intent::ScrollPages(down as f64)),
        _ => None,
    }
}

/// "half a page", "by 2 full screens", "dos páginas".
fn pages(amount: &[&str]) -> Option<f64> {
    let [amount @ .., last] = amount else {
        return None;
    };
    let is_page = matches!(
        *last,
        "page" | "pages" | "screen" | "screens" | "pagina" | "paginas" | "pantalla" | "pantallas"
    );
    if !is_page {
        return None;
    }
    let count = match amount.strip_prefix(&["by"]).unwrap_or(amount) {
        ["half" | "media"] | ["half", "a"] | ["half", "of", "a"] => return Some(0.5),
        [count] | [count, "full" | "whole" | "entire"] => match *count {
            "a" | "one" | "una" | "otra" => 1,
            "two" | "dos" => 2,
            "three" | "tres" => 3,
            "four" | "cuatro" => 4,
            "five" | "cinco" => 5,
            digits => int(digits)?,
        },
        _ => return None,
    };
    (1..=MAX_PAGES).contains(&count).then_some(count as f64)
}

/// "5", "by 3 steps", "a lot", or nothing at all.
fn notches(amount: &[&str], little: bool) -> Option<i64> {
    match amount {
        [] | ["more" | "mas"] => Some(if little { 1 } else { 3 }),
        _ if little => None,
        ["a", "lot"] | ["mucho"] => Some(8),
        [count]
        | ["by", count]
        | [count, "times" | "notches" | "steps" | "lines"]
        | ["by", count, "times" | "notches" | "steps" | "lines"] => {
            int(count).filter(|count| (1..=MAX_NOTCHES).contains(count))
        }
        _ => None,
    }
}
