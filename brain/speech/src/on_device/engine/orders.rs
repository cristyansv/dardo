//! What people say to the agent alone, in a word or two.
//!
//! A model learned from whole sentences. A word alone it takes for one that
//! begins many of them, or for letters: "envíalo" comes out as "MBL" or
//! "Yeah". And the name of an app sounds English, so that the rest becomes
//! English, too: "every website" for "abre WhatsApp". So these are expected.
//!
//! Only those that it hears badly are here: "sí", "no" and "stop" it knows, and
//! one that is expected is also heard where nobody said it.

use std::collections::BTreeMap;

use crate::on_device::spelling::letters;

pub(super) struct Order {
    pub words: String,
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Kind {
    /// People say it alone, and much else is like it: "espero" is not "espera".
    Alone,
    /// Nothing else that people say is like it: nobody says "con música" alone.
    Unique,
    /// Nor "tierra WhatsApp". But there are hundreds of apps, and some are called
    /// like something else that people open and close: "Notes".
    App,
    /// It begins one, and what follows can be anything: "cierra la ventana".
    Begins,
    /// So does this. But a model learned from what people tell each other, and that
    /// begins with what sounds like it: "con" for "pon", and "has" for "haz".
    Unexpected,
}

impl Kind {
    /// What follows can be anything.
    pub fn only_begins(self) -> bool {
        matches!(self, Kind::Begins | Kind::Unexpected)
    }
}

impl Order {
    pub fn new(words: impl Into<String>, kind: Kind) -> Order {
        let words = words.into();
        Order { words, kind }
    }
}

/// Most people have some of these, and some are in a browser. Whoever opens or
/// closes one that is not here could be heard as if they had said one that is.
/// So those that it knows are here, too.
#[rustfmt::skip]
const APPS: [&str; 34] = [
    "Ajustes", "Calendario", "ChatGPT", "Chrome", "Claude", "Claude Code", "Cursor", "Discord", "Drive", "Excel",
    "Figma", "Finder", "Fotos", "GitHub", "Gmail", "Google Chrome", "Instagram", "Linear", "Mail", "Mensajes", "Notas",
    "Notion", "Outlook", "Safari", "Slack", "Spotify", "Teams", "Telegram", "Terminal", "WhatsApp", "Word", "Xcode",
    "YouTube", "Zoom",
];

#[rustfmt::skip]
const IN_SPANISH: [&str; 12] = [
    "envíalo", "envía", "enviar", "mándalo", "dale a enviar", "pulsa enter", "pulsa intro", "intro", "borra eso",
    "cancela", "para", "espera",
];

/// In the language with this code. `apps`: the names of those that are on this
/// computer.
pub(super) fn orders(language: &str, apps: &[String]) -> Vec<Order> {
    let (alone, one_of_a_kind, unexpected, verbs): (&[&str], &[&str], &[&str], _) = match language {
        "es" => (&IN_SPANISH, &["pon música"], &["pon", "haz"], ["abre", "cierra"]),
        "en" => (&["send it"], &[], &[], ["open", "close"]),
        _ => return vec![],
    };
    // Each once, however it is written.
    let apps = APPS.into_iter().chain(apps.iter().map(|app| &**app));
    let mut apps: BTreeMap<String, &str> = apps.map(|app| (letters(app), app)).collect();
    apps.remove("");
    let mut orders: Vec<Order> = vec![];
    orders.extend(alone.iter().map(|words| Order::new(*words, Kind::Alone)));
    orders.extend(one_of_a_kind.iter().map(|words| Order::new(*words, Kind::Unique)));
    orders.extend(unexpected.iter().map(|verb| Order::new(*verb, Kind::Unexpected)));
    orders.extend(verbs.map(|verb| Order::new(verb, Kind::Begins)));
    for app in apps.values() {
        orders.extend(verbs.map(|verb| Order::new(format!("{verb} {app}"), Kind::App)));
    }
    orders
}

#[cfg(test)]
mod tests {
    use super::*;

    fn expected(language: &str, apps: &[&str]) -> Vec<String> {
        let apps: Vec<String> = apps.iter().map(|app| (*app).into()).collect();
        orders(language, &apps).into_iter().map(|order| order.words).collect()
    }

    #[test]
    fn every_app_of_this_computer_can_be_opened_and_closed() {
        for (language, open, close) in [("es", "abre", "cierra"), ("en", "open", "close")] {
            let orders = orders(language, &["Kiosk".into()]);
            for app in ["Kiosk", "WhatsApp"] {
                for verb in [open, close] {
                    let order = format!("{verb} {app}");
                    let is_expected = |other: &Order| other.words == order && other.kind == Kind::App;
                    assert!(orders.iter().any(is_expected), "{order}");
                }
            }
        }
        assert!(expected("fr", &["Kiosk"]).is_empty(), "nobody knows what they say");
    }

    #[test]
    fn an_app_is_expected_once_however_it_is_written() {
        let known = expected("es", &[]).len();
        assert_eq!(expected("es", &["Whats App", "SLACK", "—"]).len(), known);
        assert_eq!(expected("es", &["Kiosk", "kiosk"]).len(), known + 2);
    }
}
