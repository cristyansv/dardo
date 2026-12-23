//! Scrolling, by as much as was said.

use freefall_lines::Reach;
use freefall_lines::apps::is_browser;
use freefall_text::text::{int, lower, split, strip};

use crate::pattern::fits;
use crate::tab::is_a_terminal;

/// "A bit", in pages.
pub const A_BIT: f64 = 0.33;
const HALF: f64 = 0.5;
const A_LOT: f64 = 3.0;
const MAX_PAGES: i64 = 10;
/// A page more. Not "next page": that is also a button.
pub const ANOTHER_PAGE: &[&str] = &["another [full] page|screen", "one more [full] page|screen"];
/// Places of a page, and the ways to ask for them. Not "siguiente" alone,
/// which is also a song, nor "capítulo", which is also an episode, nor "al
/// final", which begins a sentence.
const PLACES: &[(Reach, &[&str])] = &[
    (
        Reach::NextSection,
        &[
            "[the] next section|heading",
            "scroll|go|move|jump|skip [down] to the next section|heading|part",
            "[scroll|baja|ve|pasa|salta] [hasta|a] [la] siguiente|proxima seccion|parte",
            "[scroll|baja|ve|pasa|salta] [hasta|a] [la] seccion|parte siguiente",
            "[scroll|baja|ve|pasa|salta] [hasta|al] [el] siguiente|proximo apartado|titulo",
        ],
    ),
    (
        Reach::PreviousSection,
        &[
            "[the] previous section|heading",
            "scroll|go|move|jump [back|up] to the previous section|heading|part",
            "[scroll|sube|ve|vuelve|pasa|salta] [hasta|a] [la] seccion|parte anterior",
            "[scroll|sube|ve|vuelve|pasa|salta] [hasta|a] [la] anterior seccion|parte",
            "[scroll|sube|ve|vuelve|pasa|salta] [hasta|al] [el] apartado|titulo anterior",
        ],
    ),
    (
        Reach::Bottom,
        &[
            "baja [abajo] del todo",
            "[scroll|baja|ve] hasta abajo",
            "scroll|baja|ve al final|fondo [de la pagina]",
            "[scroll|baja|ve] hasta el final|fondo [de la pagina]",
            "scroll|go|jump [down] to the bottom|end [of the page]",
            "scroll|go to bottom",
            "scroll|go all the way down",
        ],
    ),
    (
        Reach::Top,
        &[
            "sube [arriba] del todo",
            "[scroll|sube|ve|vuelve] hasta arriba",
            "ve|vuelve arriba [del todo]",
            "scroll|sube|ve|vuelve al principio|inicio|comienzo [de la pagina]",
            "[scroll|sube|ve|vuelve] hasta el principio|inicio|comienzo [de la pagina]",
            "scroll|go|jump [back] [up] to the top [of the page]",
            "back to the top [of the page]",
            "scroll|go|back to top",
            "scroll|go all the way up",
        ],
    ),
];
/// Three lines of a page, in pixels of a frame.
const NOTCH: i64 = 120;
const MAX_NOTCHES: i64 = 30;

/// "scroll down two pages", "haz scroll hacia arriba", "baja un poco", "la
/// siguiente sección". How much is a page when nobody says. `is_read`: there
/// is something to read, so what does not name the page is about it too.
pub fn scroll(words: &[&str], little: bool, is_read: bool) -> Option<Reach> {
    if !little && ANOTHER_PAGE.iter().any(|pattern| fits(pattern, words)) {
        return Some(Reach::Pages(1.0));
    }
    let order = match words {
        ["haz", "scroll", ..] => &words[1..],
        _ => words,
    };
    let is_said = |(_, ways): &&(_, &[&str])| ways.iter().any(|pattern| fits(pattern, order));
    if let Some((place, _)) = PLACES.iter().find(is_said).filter(|_| !little) {
        return Some(place.clone()).filter(|_| is_read || order.first() == Some(&"scroll"));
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
        ["ve" | "baja" | "sube", "para" | "hacia", way] => ("go", *way, &[]),
        ["mas", "para" | "hacia", way] | ["para" | "hacia", way] => ("read", *way, &[]),
        // Alone these may begin more: "más abajo pone", "arriba a la derecha".
        ["mas" | "further", way] | [way @ ("abajo" | "arriba" | "down" | "up")] if little => ("read", *way, &[]),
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
        ("read", _) if !is_read => None,
        ("scroll" | "go" | "read", [] | ["more" | "mas"]) if little => pages(A_BIT),
        _ if little => None,
        ("scroll", []) | ("scroll" | "go", ["more" | "mas"]) => pages(1.0),
        ("go" | "read", []) if is_read => pages(1.0),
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

/// Whether the app shows something to read, as a terminal what an agent wrote.
/// Then whoever says "baja" to the open microphone means the page. Elsewhere it
/// may be for somebody on the stairs.
pub fn is_to_read(app: &str) -> bool {
    let name = lower(strip(app));
    is_browser(app)
        || is_a_terminal(app)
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
