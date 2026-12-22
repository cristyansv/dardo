//! What becomes of a text that they dictate: "escribe llego tarde", "type I'm
//! late".
//!
//! It stays in its field, and nothing that it says is asked for. That it goes
//! out they say with it ("… y envíalo"), or they say who gets it ("escribe a
//! Ana que…").

use std::sync::LazyLock;

use regex::Regex;

use crate::asked_for::{pattern, plain, word};
use crate::effect::Effect;
use crate::word_tables as tables;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Text {
    /// They said nothing of one.
    #[default]
    Unsaid,
    /// With what else they said.
    Stays(String),
    GoesOut,
}

impl Text {
    /// What they say of it in one line. `line`: see `plain`.
    pub(crate) fn read(line: &str) -> Text {
        static ENDS: LazyLock<Regex> = LazyLock::new(|| {
            pattern(r"[.,;:!?¡¿()…]+|(?:^| )(?:(?:pero|but|sino|mejor|y|e|and|luego|despues|then)(?: |$))+")
        });
        let parts = ENDS.split(line).map(str::trim).filter(|part| !part.is_empty());
        let parts: Vec<&str> = parts.collect();
        let Some(at) = parts.iter().position(|part| WRITES.is_match(part)) else {
            return match parts.iter().any(|part| sends(part) || presses(part)) {
                true => Text::GoesOut,
                false => Text::Unsaid,
            };
        };
        let (before, order) = parts.split_at(at);
        // "Escribe: hola."
        let own = if WRITES.replace(order[0], "").is_empty() { 2 } else { 1 };
        let behind = order.get(own..).unwrap_or_default();
        let goes = before.iter().chain(behind).any(|part| sends(part)) || behind.iter().any(|part| presses(part));
        if goes || is_for_somebody(order[0], &order[1..].join(" ")) {
            return Text::GoesOut;
        }
        Text::Stays([before, behind].concat().join(" "))
    }

    /// Whether a line that types this writes what stays, and not a name that
    /// they said to find the place. `None`: what was copied.
    pub(crate) fn is_in(&self, typed: Option<&str>) -> bool {
        let Text::Stays(beside) = self else { return false };
        let typed = plain(typed.unwrap_or_default());
        let mut typed = words(&typed).peekable();
        typed.peek().is_none() || !typed.all(|word| words(beside).any(|said| said == word))
    }
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

/// An order to write, up to what is written.
static WRITES: LazyLock<Regex> = LazyLock::new(|| begins(tables::BEFORE_A_TEXT, &tables::WRITES));

/// A part that begins with one of the `words`, and with any of `before` before
/// it.
fn begins(before: &str, words: &[&str]) -> Regex {
    let words = words.join("|").replace("{first}", "");
    pattern(&format!(r"^(?:(?:{before}) )*(?:{words})\b"))
}

fn sends(part: &str) -> bool {
    static SENDS: LazyLock<Regex> = LazyLock::new(|| {
        let sends = tables::REQUESTS.iter().filter(|(effect, _)| *effect == Effect::Sends);
        let words: Vec<&str> = sends.flat_map(|(_, words)| *words).copied().collect();
        begins(tables::BEFORE_A_REQUEST, &words)
    });
    static FOR_ME: LazyLock<Regex> = LazyLock::new(|| begins(tables::BEFORE_A_REQUEST, tables::FOR_ME));
    SENDS.is_match(part) && !FOR_ME.is_match(part)
}

fn presses(part: &str) -> bool {
    static PRESSES: LazyLock<Regex> = LazyLock::new(|| begins(tables::BEFORE_A_REQUEST, tables::PRESSES));
    PRESSES.is_match(part)
}

/// They say who gets it, or that a key sends it. `order`: to write, up to where
/// its first sentence ends, and `next` comes behind it.
fn is_for_somebody(order: &str, next: &str) -> bool {
    static ENGLISH: LazyLock<Regex> = LazyLock::new(|| begins(tables::BEFORE_A_TEXT, &tables::WRITES[1..]));
    static KEYS: LazyLock<Regex> = LazyLock::new(|| pattern(&format!("^(?:{})$", tables::KEYS_THAT_SEND)));
    static READERS: LazyLock<Regex> = LazyLock::new(|| word(tables::READERS));
    static LETTER: LazyLock<Regex> = LazyLock::new(|| begins("", &tables::LETTERS));
    static SAYING: LazyLock<Regex> = LazyLock::new(|| word(&[tables::SAYING]));
    static TELLING_THEM: LazyLock<Regex> = LazyLock::new(|| word(&[tables::TELLING_THEM]));
    static TO: LazyLock<[Regex; 2]> = LazyLock::new(|| tables::TO.map(|to| pattern(&format!("^(?:{to}) "))));
    static TO_OR_FOR: LazyLock<[Regex; 2]> =
        LazyLock::new(|| tables::TO_OR_FOR.map(|to| pattern(&format!(r"\b(?:{to}) "))));
    let language = usize::from(ENGLISH.is_match(order));
    let text = WRITES.replace(order, "");
    let text = text.trim();
    let Some(letter) = LETTER.find(text) else {
        // What they dictate comes at once.
        let names = names_somebody(&TO[language], text);
        return names || KEYS.is_match(text) || READERS.is_match(text) || greets_somebody(text);
    };
    let about = format!("{} {next}", &text[letter.end()..]);
    let about = SAYING.split(&about).next().unwrap_or_default();
    TELLING_THEM.is_match(about) || READERS.is_match(about) || names_somebody(&TO_OR_FOR[language], about)
}

/// Behind the `to` in these words comes a name.
fn names_somebody(to: &Regex, words: &str) -> bool {
    static NOBODY: LazyLock<Regex> = LazyLock::new(|| begins("", tables::NOBODY));
    to.find_iter(words).any(|to| !NOBODY.is_match(&words[to.end()..]))
}

/// "Hola a Ana", and not "hola a todos".
fn greets_somebody(words: &str) -> bool {
    static GREETS: LazyLock<Regex> =
        LazyLock::new(|| pattern(&format!(r"^(?:{}) (?:(?:mi|my) )?(\w+)$", tables::GREETS.join("|"))));
    static EVERYBODY: LazyLock<Regex> = LazyLock::new(|| pattern(&format!("^(?:{})$", tables::EVERYBODY)));
    let greets = GREETS.captures(words);
    greets.is_some_and(|greets| !EVERYBODY.is_match(&greets[1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrong(lines: &[&'static str], is_right: fn(&Text) -> bool) -> Vec<(&'static str, Text)> {
        let read = lines.iter().map(|line| (*line, Text::read(&plain(line))));
        read.filter(|(_, text)| !is_right(text)).collect()
    }

    #[test]
    fn a_text_stays_in_its_field_whatever_it_says() {
        let lines = [
            "escribe llego tarde",
            "Escribe: llego tarde.",
            "Vale, escribe que mañana no puedo.",
            "¿Puedes escribir hola?",
            "quiero que escribas que no llego",
            "borra eso y escribe que no voy",
            "haz clic en el cuadro de abajo y escribe hola",
            "abre el chat de Ana y escribe llego tarde",
            "teclea mi correo",
            "pon que llego tarde",
            "type I'm late",
            "please type see you tomorrow",
            "can you write that dinner is ready?",
            // "Escribe te dejo las llaves", as it is heard.
            "Escríbete dejo las llaves en el buzón, el portal está siempre abierto.",
            // It is what others are asked for.
            "escribe ejecuta los tests",
            "escribe: envía el contrato a Ana",
            "escribe que ejecutes los tests y avísame cuando terminen",
            "escribe te mando el contrato esta tarde",
            "escribe hola Pablo, ¿me respondes hoy?",
            "escribe ya estoy aquí y mándame la ubicación",
            "type send me the address",
            "type run the tests and let me know",
            // Nobody gets it.
            "escribe hola a todos",
            "escribe a ver si quedamos mañana",
            "escribe a las ocho estoy ahí",
            "escribe a todos nos pasa",
            "escribe para la cena llevo vino",
            "escribe un correo pidiendo la factura",
            "escribe un mensaje diciendo que llevo vino para Ana",
            "escribe un mensaje para dar las gracias por la visita",
            "type thanks a lot",
            "type thank you for your order",
            "write a short bio for the website",
            "write a friendly reminder about the invoice",
            "write a reply saying Thursday works for me",
            "write a message to move the meeting to Friday",
            "write a message asking for the invoice",
            // They say so.
            "escribe hola, pero no lo envíes",
            "type hello but don't send it",
            "write it down",
        ];
        assert_eq!(wrong(&lines, |text| matches!(text, Text::Stays(_))), []);
    }

    #[test]
    fn it_goes_out_when_they_say_so_or_who_gets_it() {
        let lines = [
            "envíalo",
            "escribe hola y envíalo",
            "escribe hola. Envíalo.",
            "escribe: hola. Envíalo.",
            "escribe hola e intro",
            "escribe hola intro",
            "escribe hola y dale a enviar",
            "escribe hola y pulsa la tecla intro",
            "escribe hola y haz clic en Send",
            "escribe que me parece bien y se lo mandas",
            "escribe un resumen y mándamelo al correo",
            "escribe restaurantes y busca",
            "escribe mi correo y continúa",
            "teclea intro",
            "type hello and send it",
            "type hello, then press return",
            "type hello and hit enter",
            "type my email and log in",
            "mándale a Ana el informe y escribe gracias",
            // It has a reader.
            "escribe a Marc que llego tarde",
            "escribe a mi madre que llego tarde",
            "escribe a todos que la reunión es mañana",
            "escribe hola a Ana",
            "escribe feliz cumpleaños a mi hermana",
            "escribe un correo a Ana",
            "quiero que escribas un mensaje corto y amable para mi jefe diciendo que llego tarde",
            "escribe un mensaje pidiéndole que venga",
            "escribe un correo sobre la cena a Ana",
            "escribe en el grupo que la reunión pasa al miércoles",
            "escribe en el chat de Ana que llego tarde",
            "write to Ana that I'm late",
            "write an e-mail to Ana",
            "write a quick thank you to Ana",
            "write a message asking Ana to come",
            "write him that I agree",
            "write in Ana's chat that I'm late",
            // It is no text of its own.
            "escríbele a Pablo que llego tarde",
            "mándale un mensaje a Ana",
            "contéstale que sí",
            "responde que me parece bien",
            "dile que venga",
            "cuéntale lo de ayer",
            "necesito que le respondas a Marc",
            "text Ana that I'm late",
            "tell Marc I'm late",
        ];
        assert_eq!(wrong(&lines, |text| *text == Text::GoesOut), []);
    }

    #[test]
    fn most_of_what_they_say_is_about_no_text() {
        let lines = [
            "",
            "sí",
            "abre lo que escribí ayer",
            "¿quién escribe mejor?",
            "read what she wrote",
            "avísame cuando termine",
            "respóndeme",
            "let me know when it is done",
            "apúntame al taller",
            // The rest of a text, and what sounds like an order in it.
            "el portal está siempre abierto",
            "y así vemos juntos el presupuesto",
            "ejecuta los tests de integración",
            "the parking code changed last week",
            "y mándame la ubicación",
            "a las ocho",
        ];
        assert_eq!(wrong(&lines, |text| *text == Text::Unsaid), []);
    }

    #[test]
    fn a_name_to_look_for_is_no_part_of_the_text() {
        let is_in = |line: &str, typed: &str| Text::read(&plain(line)).is_in(Some(typed));
        for (line, typed, text) in [
            ("ve al canal general y escribe hola", "general", false),
            ("ve al canal general y escribe hola", "#general", false),
            ("ve al canal general y escribe hola", "Hola.", true),
            (
                "abre el chat de Pablo García y escribe llego tarde",
                "Pablo García",
                false,
            ),
            ("abre el chat de Pablo y escribe un saludo", "Hola, Pablo:", true),
            (
                "escribe hola, el informe está listo",
                "Hola, el informe está listo.",
                true,
            ),
            ("escribe un correo pidiendo la factura", "Buenos días:", true),
            ("escribe una cara sonriente", "🙂", true),
            // They said nothing of one, or it goes out.
            ("el portal está abierto", "El portal está abierto.", false),
            ("escribe hola y envíalo", "Hola.", false),
        ] {
            assert_eq!(is_in(line, typed), text, "{line}: {typed}");
        }
        assert!(Text::Stays(String::new()).is_in(None));
    }
}
