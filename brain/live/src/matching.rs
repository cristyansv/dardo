//! Which element on the screen a description means: "the search field",
//! "second result", "el botón Guardar". No model, a few microseconds.

use std::cmp::Reverse;
use std::collections::HashSet;

use freefall_lines::Element;
use freefall_text::unicode::without_marks;

/// Below this share of its words a name is not what the user means.
const ENOUGH: f64 = 0.5;
/// Names this close to the best one are the rows of the same list.
const SAME_LIST: f64 = 0.15;

const TEXT: &[&str] = &["AXTextField", "AXTextArea", "AXSearchField", "AXComboBox"];
const BUTTON: &[&str] = &[
    "AXButton",
    "AXMenuButton",
    "AXPopUpButton",
    "AXLink",
    "AXCheckBox",
    "AXRadioButton",
    "AXTab",
    "AXMenuItem",
];
const LINK: &[&str] = &["AXLink"];
const CHECKBOX: &[&str] = &["AXCheckBox"];
const TAB: &[&str] = &["AXTab", "AXRadioButton"];
const MENU: &[&str] = &["AXMenuItem", "AXMenuButton", "AXPopUpButton", "AXMenuBarItem"];
const ICON: &[&str] = &["AXMenuBarItem", "AXImage", "AXButton"];
/// Named like a control, and worth a click too.
const OTHER: &[&str] = &["AXCell", "AXRow", "AXMenuBarItem", "AXDisclosureTriangle", "AXImage"];
const PLAIN_TEXT: &str = "AXStaticText";

/// Words that name a kind of element, in English and Spanish.
const KINDS: &[(&[&str], &[&str])] = &[
    (
        &[
            "field",
            "box",
            "input",
            "textbox",
            "searchbox",
            "bar",
            "campo",
            "cuadro",
            "barra",
            "buscador",
        ],
        TEXT,
    ),
    (&["button", "boton"], BUTTON),
    (&["link", "enlace"], LINK),
    (&["checkbox", "casilla"], CHECKBOX),
    (&["tab", "pestana"], TAB),
    (&["menu"], MENU),
    (&["icon", "icono"], ICON),
];

const ORDINALS: &[(usize, &[&str])] = &[
    (1, &["first", "1st", "primer", "primero", "primera"]),
    (2, &["second", "2nd", "segundo", "segunda"]),
    (3, &["third", "3rd", "tercer", "tercero", "tercera"]),
    (4, &["fourth", "4th", "cuarto", "cuarta"]),
    (5, &["fifth", "5th", "quinto", "quinta"]),
    (6, &["sixth", "6th", "sexto", "sexta"]),
    (7, &["seventh", "septimo", "septima"]),
    (8, &["eighth", "octavo", "octava"]),
    (9, &["ninth", "noveno", "novena"]),
    (10, &["tenth", "decimo", "decima"]),
];
const LAST: &[&str] = &["last", "ultimo", "ultima"];

/// Words around a name that are not part of it.
#[rustfmt::skip]
const FILLERS: &[&str] = &[
    "the", "a", "an", "on", "in", "of", "to", "at", "for", "please", "that", "this", "it", "one", "item", "element",
    "named", "called", "labeled", "with", "list", "page", "screen", "window", "click", "open", "press", "tap",
    "el", "la", "lo", "los", "las", "un", "una", "de", "del", "en", "al", "que", "pone", "dice", "llamado", "llamada",
    "lista", "pagina", "pantalla", "ventana", "elemento",
];

#[derive(Clone, Copy)]
enum Place {
    Nth(usize),
    Last,
}

struct Wanted {
    words: Vec<String>,
    /// The roles its kind can have. Empty: the description names none.
    roles: Vec<&'static str>,
    place: Option<Place>,
}

impl Wanted {
    fn read(target: &str) -> Wanted {
        let mut wanted = Wanted {
            words: vec![],
            roles: vec![],
            place: None,
        };
        for word in words(target) {
            if let Some((_, roles)) = KINDS.iter().find(|(names, _)| names.contains(&&*word)) {
                wanted.roles.extend_from_slice(roles);
            } else if let Some((n, _)) = ORDINALS.iter().find(|(_, names)| names.contains(&&*word)) {
                wanted.place.get_or_insert(Place::Nth(*n));
            } else if LAST.contains(&&*word) {
                wanted.place.get_or_insert(Place::Last);
            } else if !FILLERS.contains(&&*word) {
                wanted.words.push(word);
            }
        }
        wanted
    }

    /// How well an element fits, 0 to 1.
    fn score(&self, element: &Element) -> f64 {
        let is_nameless_icon = is_icon(element) && self.words.is_empty();
        if element.area.w <= 0 || element.area.h <= 0 || is_nameless_icon {
            return 0.0;
        }
        let role = element.role.as_str();
        let mut score = self.share_named_by(element);
        if !self.roles.is_empty() {
            score = if self.roles.contains(&role) {
                score + 0.3
            } else {
                score * 0.5
            };
        }
        if is_icon(element) {
            // What the windows have of that name is meant first.
            score *= 0.75;
        } else if role == PLAIN_TEXT {
            score *= 0.8;
        } else if !is_control(role) {
            score *= 0.6;
        }
        score.min(1.0)
    }

    /// The one that fits best, and how well.
    fn best_of<'a>(&self, elements: &'a [Element]) -> Option<(f64, &'a Element)> {
        let scored = || elements.iter().map(|e| (self.score(e), e));
        let top = scored().map(|(score, _)| score).fold(0.0, f64::max);
        if top < ENOUGH {
            return None;
        }
        let element = match self.place {
            // Of equal names the one in an open menu or dialog, which is on
            // top, and then the higher one.
            None => scored()
                .filter(|(score, _)| *score == top)
                .map(|(_, e)| e)
                .min_by_key(|e| (e.layer.is_empty(), e.area.y)),
            Some(place) => nth(
                place,
                scored().filter(|(score, _)| *score >= top - SAME_LIST).map(|(_, e)| e),
            ),
        };
        Some((top, element?))
    }

    /// The share of the words that the element's names have.
    fn share_named_by(&self, element: &Element) -> f64 {
        if self.words.is_empty() {
            return if self.roles.is_empty() { 0.0 } else { 0.6 };
        }
        let names: HashSet<String> = names(element).flat_map(words).collect();
        let named = |word: &&String| {
            names.contains(*word)
                || names
                    .iter()
                    .any(|name| name.chars().count() > 2 && (name.starts_with(*word) || word.starts_with(name)))
        };
        self.words.iter().filter(named).count() as f64 / self.words.len() as f64
    }
}

/// The element `target` means. It can have several names, as in
/// `Appearance|Apariencia`: whoever wrote it did not know the language of the
/// screen. `None`: no name comes close enough.
pub fn best<'a>(target: &str, elements: &'a [Element]) -> Option<&'a Element> {
    let found = target
        .split('|')
        .filter_map(|name| Wanted::read(name).best_of(elements));
    let (_, element) = found.reduce(|first, next| if next.0 > first.0 { next } else { first })?;
    Some(element)
}

/// One of the rows of a list, in reading order. The heading above it may have
/// the same words, so only the most common role counts.
fn nth<'a>(place: Place, rows: impl Iterator<Item = &'a Element>) -> Option<&'a Element> {
    let mut rows: Vec<&Element> = rows.collect();
    let count = |role: &str| rows.iter().filter(|e| e.role == role).count();
    let role = rows
        .iter()
        .min_by_key(|e| (Reverse(count(&e.role)), !is_control(&e.role)))
        .map(|e| e.role.clone())?;
    rows.retain(|e| e.role == role);
    rows.sort_by_key(|e| reading_order(e));
    match place {
        Place::Nth(n) => rows.get(n - 1).copied(),
        Place::Last => rows.last().copied(),
    }
}

/// Top to bottom, then left to right: a few pixels up or down are one row.
pub fn reading_order(element: &Element) -> (i64, i64) {
    (element.area.y.saturating_add(4).div_euclid(8), element.area.x)
}

/// One in the menu bar of the Mac, which is there whatever the user works in.
pub fn is_icon(element: &Element) -> bool {
    element.role == "AXMenuBarItem" && element.layer.is_empty()
}

fn is_control(role: &str) -> bool {
    [TEXT, BUTTON, OTHER].iter().any(|roles| roles.contains(&role))
}

fn names(element: &Element) -> impl Iterator<Item = &str> {
    let names = [
        &element.title,
        &element.label,
        &element.placeholder,
        &element.id,
        &element.value,
    ];
    names.into_iter().map(String::as_str)
}

/// Small letters without accents, and without the s of a plural.
fn words(text: &str) -> Vec<String> {
    let text = without_marks(&text.to_lowercase());
    let words = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty());
    words
        .map(|word| match word.strip_suffix('s') {
            Some(one) if one.chars().count() > 2 && !one.ends_with('s') => one.to_owned(),
            _ => word.to_owned(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use freefall_protocol::brain::AxElement;
    use serde_json::{Value, json};

    fn screen(elements: Value) -> Vec<Element> {
        let told: Vec<AxElement> = serde_json::from_value(elements).unwrap();
        told.into_iter().filter_map(Element::read).collect()
    }

    fn results() -> Vec<Element> {
        screen(json!([
            {"role": "AXStaticText", "value": "Fixture", "x": 907, "y": 526, "w": 54, "h": 20},
            {"role": "AXTextField", "placeholder": "Search", "id": "search-field", "x": 907, "y": 558, "w": 259, "h": 20},
            {"role": "AXButton", "label": "Search", "id": "search-button", "x": 1172, "y": 558, "w": 57, "h": 20},
            {"role": "AXStaticText", "id": "result-label", "value": "Results for Jev", "x": 907, "y": 590, "w": 120, "h": 15},
            {"role": "AXButton", "title": "Jev result 1", "id": "result-1", "x": 907, "y": 612, "w": 90, "h": 16},
            {"role": "AXButton", "title": "Jev result 3", "id": "result-3", "x": 907, "y": 652, "w": 90, "h": 16},
            {"role": "AXButton", "title": "Jev result 2", "id": "result-2", "x": 907, "y": 632, "w": 90, "h": 16},
        ]))
    }

    fn found<'a>(target: &str, elements: &'a [Element]) -> Option<&'a str> {
        best(target, elements).map(|e| e.id.as_str())
    }

    #[test]
    fn finds_an_element_by_its_words_and_its_kind() {
        let screen = results();
        for (target, id) in [
            ("search field", Some("search-field")),
            ("the Search button", Some("search-button")),
            ("Jev result 2", Some("result-2")),
            ("send button", None),
            ("", None),
        ] {
            assert_eq!(found(target, &screen), id, "{target}");
        }
    }

    #[test]
    fn counts_the_rows_of_a_list_in_reading_order() {
        let screen = results();
        for (target, id) in [
            ("first result", Some("result-1")),
            ("second result", Some("result-2")),
            ("the second result in the list", Some("result-2")),
            ("last result", Some("result-3")),
            ("fifth result", None),
        ] {
            assert_eq!(found(target, &screen), id, "{target}");
        }
    }

    #[test]
    fn reads_spanish_and_does_not_mind_accents() {
        let screen = screen(json!([
            {"role": "AXButton", "title": "Guardar", "id": "save", "x": 10, "y": 10, "w": 80, "h": 20},
            {"role": "AXTextField", "placeholder": "Buscar", "id": "search", "x": 10, "y": 40, "w": 80, "h": 20},
            {"role": "AXButton", "title": "Página siguiente", "id": "next", "x": 10, "y": 70, "w": 80, "h": 20},
            {"role": "AXRadioButton", "title": "Diseño", "id": "design", "x": 10, "y": 99, "w": 80, "h": 20},
            {"role": "AXLink", "title": "Pedido", "id": "order-1", "x": 10, "y": 130, "w": 80, "h": 20},
            {"role": "AXLink", "title": "Pedido", "id": "order-2", "x": 10, "y": 160, "w": 80, "h": 20},
        ]));
        for (target, id) in [
            ("el botón Guardar", "save"),
            ("campo de buscar", "search"),
            ("pagina siguiente", "next"),
            ("la pestaña de diseño", "design"),
            ("el segundo pedido", "order-2"),
            ("el último pedido", "order-2"),
        ] {
            assert_eq!(found(target, &screen), Some(id), "{target}");
        }
    }

    #[test]
    fn takes_the_name_in_the_language_of_the_screen() {
        let screen = screen(json!([
            {"role": "AXRow", "title": "Appearance", "id": "look", "x": 0, "y": 0, "w": 10, "h": 10},
            {"role": "AXRow", "title": "Accessibility", "id": "access", "x": 0, "y": 20, "w": 10, "h": 10},
        ]));
        for target in ["Appearance|Apariencia", "Apariencia|Appearance", "Aspecto | Appearance"] {
            assert_eq!(found(target, &screen), Some("look"), "{target}");
        }
        assert_eq!(found("Apariencia|Aspecto", &screen), None);
        // The better fit wins, whichever comes first.
        assert_eq!(found("Accessibility settings|Appearance", &screen), Some("look"));
    }

    #[test]
    fn an_icon_in_the_menu_bar_is_meant_when_nothing_else_is_called_so() {
        let mut screen = screen(json!([
            {"role": "AXMenuBarItem", "title": "Wi\u{2011}Fi, connected, 3 bars", "id": "wifi", "x": 900, "y": 0, "w": 20, "h": 12},
            {"role": "AXMenuBarItem", "title": "Control Center", "id": "controlcenter", "x": 930, "y": 0, "w": 20, "h": 12},
            {"role": "AXStaticText", "value": "Wi-Fi", "id": "row", "x": 0, "y": 90, "w": 40, "h": 20},
        ]));
        for (target, id) in [
            ("Wi-Fi", Some("row")),
            ("the Wi-Fi icon", Some("wifi")),
            ("Control Center", Some("controlcenter")),
            ("el icono de Control Center", Some("controlcenter")),
            ("the menu", None),
            ("the first icon", None),
        ] {
            assert_eq!(found(target, &screen), id, "{target}");
        }
        screen[0].layer = "menu".into();
        assert_eq!(found("Wi-Fi", &screen), Some("wifi"), "it is in an open menu");
        screen.truncate(2);
        screen[0].layer.clear();
        assert_eq!(found("Wi-Fi", &screen), Some("wifi"));
    }

    #[test]
    fn what_is_on_top_wins_over_what_it_covers() {
        let mut screen = screen(json!([
            {"role": "AXButton", "title": "Delete", "id": "lower", "x": 0, "y": 90, "w": 40, "h": 20},
            {"role": "AXButton", "title": "Delete", "id": "higher", "x": 0, "y": 10, "w": 40, "h": 20},
            {"role": "AXButton", "title": "Delete", "id": "dialog", "layer": "dialog", "x": 0, "y": 50, "w": 40, "h": 20},
            {"role": "AXButton", "title": "Delete", "id": "gone", "x": 0, "y": 0, "w": 0, "h": 0},
        ]));
        assert_eq!(found("delete button", &screen), Some("dialog"));
        screen.remove(2);
        assert_eq!(found("delete button", &screen), Some("higher"));
    }
}
