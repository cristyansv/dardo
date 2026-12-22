//! The language they talk to it in. What they can say to stop something is of
//! no use to them in another one.

/// Each word is common, and nobody says it in the other language.
const SPANISH: &[&str] = &[
    "abre", "al", "aquí", "cierra", "con", "cuando", "de", "del", "el", "en", "envía", "es", "esa", "ese", "eso",
    "esta", "este", "esto", "está", "gracias", "la", "las", "le", "lo", "los", "manda", "mi", "mis", "para", "pero",
    "pon", "por", "que", "qué", "se", "su", "sí", "te", "tu", "un", "una", "vale", "y", "ya",
];
const ENGLISH: &[&str] = &[
    "and", "are", "at", "can", "close", "do", "for", "from", "in", "is", "it", "my", "of", "on", "open", "please",
    "send", "that", "the", "then", "this", "to", "what", "with", "yes", "you", "your",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tongue {
    #[default]
    English,
    Spanish,
}

impl Tongue {
    /// They said or wrote this. It stays the same where that does not tell.
    pub fn hears(&mut self, words: &str) {
        let words = words.to_lowercase();
        let count = |common: &[&str]| {
            let words = words.split(|c: char| !c.is_alphabetic());
            words.filter(|word| common.contains(word)).count()
        };
        // No English word has these, and "envíalo" is common to nobody.
        let marks = words.chars().filter(|c| "áéíóúñ¿¡".contains(*c)).count();
        match (count(SPANISH) + marks).cmp(&count(ENGLISH)) {
            std::cmp::Ordering::Greater => *self = Tongue::Spanish,
            std::cmp::Ordering::Less => *self = Tongue::English,
            std::cmp::Ordering::Equal => {}
        }
    }

    /// How to stop what is about to happen. `is_heard`: they can say it.
    pub fn stops(self, is_heard: bool) -> &'static str {
        match (self, is_heard) {
            (Tongue::English, true) => "Say “cancel” to stop",
            (Tongue::English, false) => "Press Esc to stop",
            (Tongue::Spanish, true) => "Di “cancela” para cancelar",
            (Tongue::Spanish, false) => "Pulsa Esc para cancelar",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_the_one_of_what_they_said_last() {
        let mut tongue = Tongue::default();
        for (words, is) in [
            ("Send it to Ana.", Tongue::English),
            ("Envíalo.", Tongue::Spanish),
            ("Slack.", Tongue::Spanish),
            ("Open the pull request.", Tongue::English),
            ("OK.", Tongue::English),
            ("Abre el pull request de STAGE y dale a merge.", Tongue::Spanish),
            ("Cierra esto.", Tongue::Spanish),
            ("Close this tab.", Tongue::English),
            ("¿Me lo mandas?", Tongue::Spanish),
            ("Yes.", Tongue::English),
            ("Sí.", Tongue::Spanish),
        ] {
            tongue.hears(words);
            assert_eq!(tongue, is, "{words}");
        }
    }

    #[test]
    fn who_is_not_heard_has_a_key() {
        assert_eq!(Tongue::Spanish.stops(true), "Di “cancela” para cancelar");
        assert_eq!(Tongue::Spanish.stops(false), "Pulsa Esc para cancelar");
        assert_eq!(Tongue::English.stops(true), "Say “cancel” to stop");
        assert_eq!(Tongue::English.stops(false), "Press Esc to stop");
    }
}
