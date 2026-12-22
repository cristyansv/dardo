//! What `open` calls a page of the system's settings: "Bluetooth settings",
//! "Ajustes de Bluetooth".

use freefall_text::text::lower;
use freefall_text::unicode::without_marks;

use crate::links::is_link;

/// The word for them in English, Spanish, French, German, Italian and
/// Portuguese. Everything here is in small letters without accents.
const SETTINGS: [&str; 10] = [
    "settings",
    "preferences",
    "ajustes",
    "configuracion",
    "preferencias",
    "reglages",
    "einstellungen",
    "impostazioni",
    "configuracoes",
    "definicoes",
];
/// Beside it or beside the name, and no part of either.
const AROUND: [&str; 24] = [
    "the", "of", "for", "in", "system", "page", "de", "del", "el", "la", "los", "las", "en", "sistema", "pagina", "du",
    "des", "les", "fur", "di", "do", "da", "dos", "das",
];

/// What that page is about: "bluetooth", in small letters without accents.
/// `None`: it is the name of something else, or of the settings themselves.
pub fn page_of(name: &str) -> Option<String> {
    if is_link(name) {
        return None;
    }
    let name = without_marks(&lower(name));
    let words = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty());
    let words: Vec<&str> = words.collect();
    let is_name = |word: &&str| !SETTINGS.contains(word) && !AROUND.contains(word);
    let first = words.iter().position(is_name)?;
    let last = words.iter().rposition(is_name)?;
    let mut around = words[..first].iter().chain(&words[last + 1..]);
    let is_page = around.any(|word| SETTINGS.contains(word));
    is_page.then(|| words[first..=last].join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_named_with_the_word_for_settings() {
        for (name, page) in [
            ("Bluetooth settings", "bluetooth"),
            ("the Wi-Fi page in System Settings", "wi fi"),
            ("System Preferences: Sound", "sound"),
            ("System Settings > Privacy & Security", "privacy security"),
            ("Date and Time settings", "date and time"),
            ("Ajustes de Bluetooth", "bluetooth"),
            ("los ajustes de la pantalla", "pantalla"),
            ("Configuración del Ratón", "raton"),
            ("Red en Ajustes del Sistema", "red"),
            ("Réglages du clavier", "clavier"),
            ("Bluetooth-Einstellungen", "bluetooth"),
            ("Impostazioni di Rete", "rete"),
            ("Definições de Som", "som"),
        ] {
            assert_eq!(page_of(name).as_deref(), Some(page), "{name}");
        }
    }

    #[test]
    fn the_settings_themselves_and_everything_else_are_no_page() {
        for name in [
            "",
            "Settings",
            "System Settings",
            "Ajustes del Sistema",
            "Bluetooth",
            "The Page",
            "Audio Settings Pro",
            "https://example.org/settings",
            "mailto:settings@example.org",
            "x-apple.systempreferences:com.apple.Sound-Settings.extension",
        ] {
            assert_eq!(page_of(name), None, "{name}");
        }
    }
}
