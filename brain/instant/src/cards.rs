//! What the agent itself shows, its cards, bubbles and drawings, by the names
//! that people give it.

use crate::pattern::fits;

/// Nothing else on a screen is called so. A "card" alone is also one of
/// Trello, and an "aviso" one of the system.
const BY_NAME: &[&str] = &[
    "cierra|quita|esconde|oculta|borra [todas] las tarjetas [de freefall]",
    "cierra|quita|esconde|oculta|borra la tarjeta de freefall",
    "cierra|quita|esconde|oculta|borra [todos] los tooltips|globos|bocadillos [de freefall]",
    "cierra|quita|esconde|oculta|borra el tooltip|globo|bocadillo [de freefall]",
    "cierra|quita|esconde|oculta|borra [todos] los avisos|mensajes de freefall",
    "cierra|quita|esconde|oculta|borra el aviso|mensaje de freefall",
    "close|dismiss|hide|clear|remove [all] [the|your|freefall's] cards|tooltips|bubbles",
    "close|dismiss|hide|clear|remove all of the|your cards|tooltips|bubbles",
    "close|dismiss|hide|clear|remove the|this|that|your tooltip|bubble",
    "close|dismiss|hide|clear|remove your card",
];

/// Right after one came up, so little says enough.
const JUST_SHOWN: &[&str] = &[
    "cierralo|cierrala|quitalo|quitala",
    "cierralas|quitalas [todas]",
    "cierralos|quitalos [todos]",
    "cierra|quita|esconde|oculta eso|esto|esa|ese|esta|este",
    "cierra|quita|esconde|oculta la|esa|esta tarjeta",
    "cierra|quita|esconde|oculta el|ese|este aviso|mensaje",
    "cierra|quita|esconde|oculta [todos] los|esos|estos avisos|mensajes",
    "cierra|quita|esconde|oculta [todas] esas|estas tarjetas",
    "close|dismiss|hide|remove it|that|this|them|these|those",
    "close|dismiss|hide|remove them|these|those all",
    "close|dismiss|hide|remove all of them|these|those",
    "close|dismiss|hide|remove the|that|this card|message|notice",
    "dismiss",
];

/// Whether the words are for them to go. `just_shown`: one of them is the last
/// thing that happened.
pub fn are_to_go(words: &[&str], just_shown: bool) -> bool {
    let says = |ways: &[&str]| ways.iter().any(|pattern| fits(pattern, words));
    says(BY_NAME) || just_shown && says(JUST_SHOWN)
}

#[cfg(test)]
mod tests {
    use freefall_text::text::split;

    use super::*;
    use crate::pattern::testing::ways;
    use crate::words::as_order;

    #[test]
    fn every_way_can_be_said() {
        for way in [BY_NAME, JUST_SHOWN].concat().iter().flat_map(|pattern| ways(pattern)) {
            let words = split(&way);
            assert!(are_to_go(&words, true), "{way}");
            // Else nobody could say it: the verb is an order by then.
            assert_eq!(as_order(&words), (words[0], 1), "{way}");
        }
    }
}
