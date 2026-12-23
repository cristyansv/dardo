//! What people say to the agent alone, in a word or two.
//!
//! A model learned from whole sentences. A word alone it takes for one that
//! begins many of them, or for letters: "envíalo" comes out as "MBL" or
//! "Yeah". And the name of an app sounds English, so that the rest becomes
//! English, too: "every website" for "abre WhatsApp". So these are expected.
//!
//! Only those that it hears badly are here: "sí", "no" and "stop" it knows, and
//! one that is expected is also heard where nobody said it.

pub(super) struct Order {
    pub words: String,
    /// Nothing else that people say is like it: "espero" is not "espera", but
    /// nobody says "tierra WhatsApp".
    pub is_one_of_a_kind: bool,
}

/// Whoever opens or closes one that is not here could be heard as if they had
/// said one that is. So those that it knows are here, too.
#[rustfmt::skip]
const APPS: [&str; 34] = [
    "Ajustes", "Calendario", "ChatGPT", "Chrome", "Claude", "Claude Code", "Cursor", "Discord", "Drive", "Excel",
    "Figma", "Finder", "Fotos", "GitHub", "Gmail", "Google Chrome", "Instagram", "Linear", "Mail", "Mensajes", "Notas",
    "Notion", "Outlook", "Safari", "Slack", "Spotify", "Teams", "Telegram", "Terminal", "WhatsApp", "Word", "Xcode",
    "YouTube", "Zoom",
];

/// In the language with this code.
pub(super) fn orders(language: &str) -> Vec<Order> {
    match language {
        "es" => {
            let alone = alone(&[
                "envíalo",
                "envía",
                "enviar",
                "mándalo",
                "dale a enviar",
                "pulsa enter",
                "pulsa intro",
                "intro",
                "borra eso",
                "cancela",
                "para",
                "espera",
            ]);
            let apps = APPS
                .iter()
                .flat_map(|app| [format!("abre {app}"), format!("cierra {app}")]);
            let one_of_a_kind = apps.chain(["pon música".into()]).map(|words| Order {
                words,
                is_one_of_a_kind: true,
            });
            alone.chain(one_of_a_kind).collect()
        }
        "en" => alone(&["send it"]).collect(),
        _ => vec![],
    }
}

fn alone(orders: &[&str]) -> impl Iterator<Item = Order> {
    orders.iter().map(|words| Order {
        words: (*words).into(),
        is_one_of_a_kind: false,
    })
}
