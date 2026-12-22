//! What some keys do, and the ways to ask for it.

use freefall_kernel::Platform;
use freefall_text::text::{lower, split, strip};

use crate::Intent;
use crate::pattern::fits;

/// One press of a key for the sound is a sixteenth of it. Who asks for more
/// means more than that, unless they say "a bit".
const STEPS: usize = 2;

pub struct Order {
    /// The keys on a Mac.
    mac: &'static str,
    /// On Windows and Linux, when they do it in every app there.
    other: Option<&'static str>,
    /// Elsewhere the keys do something else: cmd+r runs the code in Xcode and
    /// replies in Mail.
    only_in_a_browser: bool,
    /// Each press is a step.
    by_step: bool,
    /// These ways and no others: "go back to the inbox" is a task, and "la
    /// pestaña anterior" the end of one that began before a pause. In small
    /// letters, without accents, and with a Spanish verb as an order says it.
    said: &'static [&'static str],
}

const fn anywhere(mac: &'static str, other: &'static str, said: &'static [&'static str]) -> Order {
    Order {
        mac,
        other: Some(other),
        only_in_a_browser: false,
        by_step: false,
        said,
    }
}

const fn in_a_browser(mac: &'static str, other: &'static str, said: &'static [&'static str]) -> Order {
    Order {
        only_in_a_browser: true,
        ..anywhere(mac, other, said)
    }
}

/// On the others, control+c in a terminal stops the program that runs, and the
/// keys for the sound go to nobody in Background, which is all they offer.
const fn on_a_mac(mac: &'static str, said: &'static [&'static str]) -> Order {
    Order {
        other: None,
        ..anywhere(mac, "", said)
    }
}

const fn by_step(key: &'static str, said: &'static [&'static str]) -> Order {
    Order {
        by_step: true,
        ..on_a_mac(key, said)
    }
}

const ORDERS: &[Order] = &[
    in_a_browser(
        "cmd+f",
        "control+f",
        &[
            "find",
            "find on|in [this|the] page",
            "open|show [the] find [bar]",
            "search [on] this|the page",
            "abre [la] barra de busqueda",
            "busca en la|esta pagina",
        ],
    ),
    in_a_browser(
        "cmd+[",
        "alt+left",
        &[
            "[go] back",
            "go back a page",
            "atras",
            "ve|vuelve [para|hacia] atras",
            "vuelve a la pagina anterior",
        ],
    ),
    // Not "adelante" or "forward" alone: that is also a yes, or about a mail.
    in_a_browser("cmd+]", "alt+right", &["go forward", "ve [hacia] adelante"]),
    in_a_browser(
        "cmd+r",
        "control+r",
        &[
            "reload|refresh",
            "reload|refresh the|this page",
            // Not "actualiza" alone: that may be a file.
            "recarga|refresca",
            "recarga|refresca|actualiza la|esta pagina",
        ],
    ),
    in_a_browser(
        "cmd+t",
        "control+t",
        &[
            "[a] new tab",
            "open [a|another] new tab",
            "open a|another tab",
            "[una] nueva pestana",
            "pestana nueva",
            "abre una|otra pestana",
            "abre [una|otra] nueva pestana",
            "abre [una|otra] pestana nueva",
            "abre un|otro tab [nuevo]",
            "abre un nuevo tab",
        ],
    ),
    in_a_browser(
        "cmd+w",
        "control+w",
        &[
            "close [the|this] [current] tab",
            "cierra [la|esta] pestana [actual]",
            "cierra [el|este] tab",
        ],
    ),
    anywhere(
        "control+tab",
        "control+tab",
        &[
            "[the] next tab",
            "go|switch to [the] next tab",
            "siguiente pestana|tab",
            "pestana siguiente",
            "ve|pasa|cambia a la siguiente pestana",
            "ve|pasa|cambia a la pestana siguiente",
        ],
    ),
    anywhere(
        "control+shift+tab",
        "control+shift+tab",
        &[
            "[the] previous|prev tab",
            "go|switch to [the] previous|prev tab",
            "pestana|tab anterior",
            "ve|vuelve|pasa|cambia a la pestana anterior",
        ],
    ),
    anywhere(
        "cmd+z",
        "control+z",
        &["undo [that|it|this]", "deshaz [eso|esto]", "deshazlo"],
    ),
    // Not "copy that": it also says "I heard you".
    on_a_mac("cmd+c", &["copy [this|it]", "copia [esto]", "copialo"]),
    on_a_mac("cmd+v", &["paste [this|it]", "pega [esto]", "pegalo"]),
    on_a_mac(
        "cmd+a",
        &["select all|everything", "selecciona todo", "seleccionalo todo"],
    ),
    anywhere("cmd+=", "control+=", &["zoom in"]),
    anywhere("cmd+-", "control+-", &["zoom out"]),
    // Not "intro" or "return" alone: people say those to each other. The last
    // words of each are what the speech model makes of "enter" within Spanish,
    // and "pool center" of "pulsa enter".
    anywhere(
        "return",
        "return",
        &[
            "enter",
            "press|hit [the] enter|return [key]",
            "pulsa|presiona|aprieta [el|la] [tecla] enter|intro|entero|entrer|entrero",
            "haz [un] enter|intro",
            "pulsa|dale a|al [la] [tecla] enter|intro|entero|entrer",
            "dale enter|intro",
            "pool center",
        ],
    ),
    // Of the whole screen. The keys for a part of it wait for the user's hand,
    // so "de esta ventana" is for the model.
    on_a_mac(
        "cmd+shift+3",
        &[
            "screenshot",
            "take|make|grab|get [a|another] screenshot",
            "take|make|grab|get a|another screenshot of this|it",
            "take|make|grab|get a|another screenshot of the|my|this [whole|entire] screen",
            "take a screen shot|capture",
            "screenshot|capture the|my|this [whole|entire] screen",
            "screenshot this|it",
            "take a picture|photo of the|my|this screen",
            "pantallazo",
            "haz|saca|toma [un|otro] pantallazo|screenshot [de esto]",
            "haz|saca|toma [un|otro] pantallazo|screenshot de [toda] la|mi pantalla",
            "haz|saca|toma [una|otra] captura [de esto]",
            "haz|saca|toma [una|otra] captura de [toda] [la|mi|esta] pantalla [completa|entera]",
            "captura [toda] [la|mi|esta] pantalla [completa|entera]",
            "captura de pantalla [completa]",
            "captura esto",
            "haz|saca|toma una foto de|a la|mi|esta pantalla",
        ],
    ),
    on_a_mac(
        "playpause",
        &[
            "pause|pausa",
            "pause|stop|resume [the|this] music|song|video|podcast",
            "pausa|reanuda la musica|cancion",
            "pausa|reanuda el video|podcast",
            "para la musica|cancion",
            "para el video|podcast",
            "pon la musica en pausa",
            "vuelve a poner la musica",
            "quita la pausa",
            "apaga la musica",
        ],
    ),
    on_a_mac(
        "nexttrack",
        &[
            "next song|track",
            "play the next song|track",
            "go|skip to the next song|track",
            "skip [this|the] song|track",
            "siguiente cancion",
            "pon la siguiente cancion",
            "pon otra cancion",
            "ve|pasa|salta|cambia a la siguiente cancion",
            "pasa|cambia de cancion",
            "salta [esta|la] cancion",
        ],
    ),
    on_a_mac(
        "previoustrack",
        &[
            "previous song|track",
            "play the previous song|track",
            "go [back] to the previous song|track",
            "cancion anterior",
            "pon la cancion anterior",
            "ve|vuelve a la cancion anterior",
        ],
    ),
    on_a_mac(
        "mute",
        &[
            "mute",
            "mute [the] sound|audio|volume|mac|computer",
            "silencia el sonido|volumen|audio|mac|ordenador",
            "quita el sonido|volumen",
            "apaga el sonido",
            "pon el mac|ordenador en silencio",
        ],
    ),
    // The key for mute would bring the silence when there is none. Louder
    // ends it, and softer makes it as loud as before.
    on_a_mac(
        "volumeup+volumedown",
        &[
            "unmute",
            "unmute [the] sound|audio|volume|mac|computer",
            "turn the sound [back] on",
            "turn on the sound",
            "activa|pon el sonido",
            "vuelve a poner el sonido",
        ],
    ),
    by_step(
        "volumeup",
        &[
            "volume up",
            "more volume",
            "louder",
            "turn it up",
            "turn up the volume|sound|music",
            "turn the volume|sound|music up",
            "raise|increase the volume",
            "mas [de] volumen",
            "sube [mas] el volumen|sonido",
            "sube el volumen|sonido mas",
            "sube [mas] la musica",
            "pon el volumen mas alto",
            "pon la musica mas alta",
        ],
    ),
    by_step(
        "volumedown",
        &[
            "volume down",
            "less volume",
            "quieter",
            "turn it down",
            "turn down the volume|sound|music",
            "turn the volume|sound|music down",
            "lower|decrease|reduce the volume",
            "menos [de] volumen",
            "baja [mas] el volumen|sonido",
            "baja el volumen|sonido mas",
            "baja [mas] la musica",
            "pon el volumen mas bajo",
            "pon la musica mas baja",
        ],
    ),
    // Not "brighter" or "darker" alone: that is also about a colour.
    by_step(
        "brightnessup",
        &[
            "brightness up",
            "more brightness",
            "turn up the brightness",
            "turn the brightness up",
            "raise|increase the brightness",
            "make the screen brighter",
            "mas [de] brillo",
            "sube [mas] el brillo [de la pantalla]",
        ],
    ),
    by_step(
        "brightnessdown",
        &[
            "brightness down",
            "less brightness",
            "turn down the brightness",
            "turn the brightness down",
            "lower|decrease|reduce the brightness",
            "make the screen darker",
            "dim the screen",
            "menos [de] brillo",
            "baja [mas] el brillo [de la pantalla]",
        ],
    ),
];

/// `little`: they also said "a bit". That is an answer only to how much.
pub fn named(words: &[&str], little: bool) -> Option<&'static Order> {
    let is_named = |order: &&Order| order.said.iter().any(|pattern| fits(pattern, words));
    ORDERS.iter().find(is_named).filter(|order| order.by_step || !little)
}

impl Order {
    /// `None`: in this app the keys do not do it.
    pub fn press(&self, platform: Platform, app: Option<&str>, little: bool) -> Option<Intent> {
        if self.only_in_a_browser && !app.is_some_and(is_browser) {
            return None;
        }
        let keys = if platform == Platform::Macos {
            self.mac
        } else {
            self.other?
        };
        Some(match self.by_step {
            true => by_steps(keys, little),
            false => Intent::Press(keys.into()),
        })
    }
}

/// `little`: by the smallest one.
pub fn by_steps(key: &str, little: bool) -> Intent {
    let presses = if little { 1 } else { STEPS };
    Intent::Press(vec![key; presses].join("+"))
}

/// By the name that the system gives the app.
pub fn is_browser(app: &str) -> bool {
    let app = lower(strip(app));
    let app = app.strip_suffix(".exe").unwrap_or(&app);
    matches!(
        split(app).as_slice(),
        // With a channel or an edition: "Firefox Developer Edition".
        ["google", "chrome", ..]
            | ["microsoft", "edge", ..]
            | ["mozilla", "firefox", ..]
            | ["brave" | "chromium" | "firefox" | "opera" | "safari", ..]
            | ["arc" | "chrome" | "comet" | "dia" | "duckduckgo" | "edge" | "epiphany" | "floorp" | "konqueror"]
            | ["librewolf" | "msedge" | "orion" | "sigmaos" | "thorium" | "vivaldi" | "waterfox" | "whale"]
            | ["yandex" | "zen"]
            | ["mullvad" | "tor" | "zen", "browser"]
            | ["gnome", "web"]
            | ["naver", "whale"]
    )
}

#[cfg(test)]
mod tests {
    use freefall_lines::keys::combo;

    use super::*;
    use crate::pattern::testing::ways;
    use crate::words::as_order;

    #[test]
    fn every_way_to_say_it_is_plain_and_means_one_thing() {
        let mut said = vec![];
        for order in ORDERS {
            for way in order.said.iter().flat_map(|pattern| ways(pattern)) {
                let is_plain = |c: char| c.is_ascii_lowercase() || c == ' ';
                assert!(!way.is_empty() && way.chars().all(is_plain), "{way:?}");
                let words = split(&way);
                let found = named(&words, false).unwrap();
                assert_eq!(found.mac, order.mac, "{way}");
                // Else nobody could say it: the verb is an order by then.
                assert_eq!(as_order(&words), (words[0], 1), "{way}");
                said.push(way);
            }
        }
        said.sort();
        let twice: Vec<_> = said.windows(2).filter(|pair| pair[0] == pair[1]).collect();
        assert!(twice.is_empty(), "{twice:?}");
    }

    #[test]
    fn its_keys_are_keys_of_a_line() {
        for order in ORDERS {
            for keys in [Some(order.mac), order.other].into_iter().flatten() {
                assert!(combo(keys, false).is_some(), "{keys}");
            }
        }
    }
}
